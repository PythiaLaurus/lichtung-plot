//! Deterministic fixed, explicit-node, and adaptive 1/4–1/2–3/4 shared-node
//! curve sampling engine for univariate lines and 2D parametric curves (`§19`).

use crate::data::RawKey;
use crate::elements::{ElementRef, Geometry2D, Path2D};
use crate::errors::{
    BudgetResource, Diagnostic, DiagnosticKind, ErrorContext, NonConvergenceReason, OperationPhase,
};
use crate::units::Unit;
use crate::{BooleanValues, Error, NumericValues, Result};

use super::{
    CurveDomain, CurveSampling, CurveSamplingRepr, Function, ParametricFunction, SampleResult,
    SampleSegment,
};

#[derive(Debug, Clone, Copy)]
struct EvaluatedPoint {
    t: f64,
    value: Option<[f64; 2]>,
}

struct Evaluator<'a, F> {
    eval: &'a F,
    count: usize,
    limit: Option<usize>,
}

impl<'a, F> Evaluator<'a, F>
where
    F: Fn(f64) -> Result<Option<[f64; 2]>>,
{
    fn new(eval: &'a F, limit: Option<usize>) -> Self {
        Self {
            eval,
            count: 0,
            limit,
        }
    }

    fn call(&mut self, t: f64) -> Result<Option<[f64; 2]>> {
        crate::operation::checkpoint()?;
        let next = self
            .count
            .checked_add(1)
            .ok_or_else(|| Error::Render("function evaluation counter overflowed".into()))?;
        if let Some(limit) = self.limit {
            if next > limit {
                return Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::BudgetExceeded {
                            resource: BudgetResource::FunctionEvaluations,
                            required: next as u128,
                            limit: limit as u128,
                        },
                        format!(
                            "curve sampling exceeded function evaluation budget ({limit}); required at least {next} evaluations"
                        ),
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
                ));
            }
        }
        self.count = next;
        let value = (self.eval)(t)?;
        crate::operation::checkpoint()?;
        Ok(value)
    }
}

#[derive(Debug, Clone, Copy)]
enum Mode {
    Univariate,
    Parametric,
}

impl Mode {
    const fn active_components(self) -> &'static [usize] {
        match self {
            Self::Univariate => &[1],
            Self::Parametric => &[0, 1],
        }
    }

    const fn tol_slot(self, component: usize) -> usize {
        match self {
            Self::Univariate => 0,
            Self::Parametric => component,
        }
    }
}

/// Sample a univariate function `y = f(x)` in source quantity space.
pub(crate) fn sample_univariate(
    function: &Function,
    domain: &CurveDomain,
    sampling: &CurveSampling,
    resolved_interval: Option<(f64, f64)>,
    x_unit: Option<&Unit>,
    y_unit: Option<&Unit>,
    owner: Option<&ElementRef>,
) -> Result<SampleResult> {
    if domain.is_periodic() {
        return Err(Error::Data(
            "line function: periodic closure is only supported for 2D parametric curves (line_path)"
                .into(),
        ));
    }
    let eval = |x: f64| -> Result<Option<[f64; 2]>> { Ok(function.eval(x)?.map(|y| [x, y])) };
    sample_curve(
        Mode::Univariate,
        &eval,
        domain,
        sampling,
        resolved_interval,
        x_unit,
        x_unit,
        y_unit,
        owner,
    )
}

/// Sample a 2D parametric curve `(x(t), y(t))` in source quantity space.
pub(crate) fn sample_parametric(
    function: &ParametricFunction,
    domain: &CurveDomain,
    sampling: &CurveSampling,
    parameter_unit: Option<&Unit>,
    x_unit: Option<&Unit>,
    y_unit: Option<&Unit>,
    owner: Option<&ElementRef>,
) -> Result<SampleResult> {
    if domain.is_host_axis() {
        return Err(Error::Data(
            "line_path function: parametric curves require an explicit parameter interval or nodes, not HostAxis"
                .into(),
        ));
    }
    let eval = |t: f64| function.eval(t);
    sample_curve(
        Mode::Parametric,
        &eval,
        domain,
        sampling,
        None,
        parameter_unit,
        x_unit,
        y_unit,
        owner,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "unified sampling dispatch for explicit nodes, fixed intervals, and adaptive 1/4-1/2-3/4 refinement"
)]
fn sample_curve<F>(
    mode: Mode,
    eval: &F,
    domain: &CurveDomain,
    sampling: &CurveSampling,
    resolved_interval: Option<(f64, f64)>,
    param_unit: Option<&Unit>,
    x_unit: Option<&Unit>,
    y_unit: Option<&Unit>,
    owner: Option<&ElementRef>,
) -> Result<SampleResult>
where
    F: Fn(f64) -> Result<Option<[f64; 2]>>,
{
    let periodic = domain.is_periodic();
    let max_evals = sampling.get_max_evals();
    let mut evaluator = Evaluator::new(eval, max_evals);
    let mut max_depth_reached = 0_usize;

    let points: Vec<EvaluatedPoint> = match domain {
        CurveDomain::Nodes { values, .. } => {
            let nodes = validate_nodes(mode, values)?;
            let mut out = Vec::new();
            crate::data::source::reserve_source(&mut out, nodes.len())?;
            for t in nodes {
                let value = evaluator.call(t)?;
                out.push(EvaluatedPoint { t, value });
            }
            out
        }
        CurveDomain::Interval { start, end, .. } => {
            let (start, end) = validate_interval(mode, *start, *end)?;
            sample_interval(
                mode,
                start,
                end,
                periodic,
                sampling,
                &mut evaluator,
                &mut max_depth_reached,
            )?
        }
        CurveDomain::HostAxis => {
            let Some((start, end)) = resolved_interval else {
                return Err(Error::Data(
                    "line function: no independent host x-axis window is available; supply an explicit domain or evaluation nodes"
                        .into(),
                ));
            };
            let (start, end) = validate_interval(mode, start, end)?;
            sample_interval(
                mode,
                start,
                end,
                false,
                sampling,
                &mut evaluator,
                &mut max_depth_reached,
            )?
        }
    };

    finalize_result(
        mode,
        &points,
        periodic,
        evaluator.count,
        max_depth_reached,
        param_unit,
        x_unit,
        y_unit,
        owner,
    )
}

fn validate_interval(mode: Mode, start: f64, end: f64) -> Result<(f64, f64)> {
    if !start.is_finite() || !end.is_finite() {
        return Err(Error::Data(
            Diagnostic::new(
                DiagnosticKind::InvalidValue {
                    value: Some(RawKey::Float(if start.is_finite() { end } else { start })),
                    constraint: "finite domain interval endpoints".to_owned(),
                },
                format!("curve domain interval endpoints must be finite; got ({start}, {end})"),
            )
            .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
        ));
    }
    match mode {
        Mode::Univariate => {
            if start >= end {
                return Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::InvalidValue {
                            value: Some(RawKey::Float(start)),
                            constraint: "strictly increasing domain interval start < end"
                                .to_owned(),
                        },
                        format!(
                            "line function domain must satisfy start < end; got ({start}, {end})"
                        ),
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
                ));
            }
        }
        Mode::Parametric => {
            if start.total_cmp(&end) == std::cmp::Ordering::Equal {
                return Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::InvalidValue {
                            value: Some(RawKey::Float(start)),
                            constraint: "non-degenerate parameter interval start != end".to_owned(),
                        },
                        format!(
                            "line_path function parameter interval must satisfy start != end; got ({start}, {end})"
                        ),
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
                ));
            }
        }
    }
    Ok((start, end))
}

fn validate_nodes(mode: Mode, values: &NumericValues) -> Result<Vec<f64>> {
    if values.is_empty() {
        return Err(Error::Data(
            "curve evaluation nodes must be non-empty".into(),
        ));
    }
    let mut nodes = Vec::new();
    crate::data::source::reserve_source(&mut nodes, values.len())?;
    for i in 0..values.len() {
        crate::operation::check()?;
        let value = values.get(i).flatten();
        let Some(v) = value.filter(|v| v.is_finite()) else {
            return Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::InvalidValue {
                        value: value.map(RawKey::Float),
                        constraint: "present finite evaluation node".to_owned(),
                    },
                    format!("curve evaluation node at index {i} must be present and finite"),
                )
                .with_context(
                    ErrorContext::new()
                        .with_operation(OperationPhase::Prepare)
                        .with_member(crate::data::MemberAddress::Slot(i)),
                ),
            ));
        };
        nodes.push(v);
    }
    if matches!(mode, Mode::Univariate) && nodes.len() >= 2 {
        let mut dir: Option<std::cmp::Ordering> = None;
        for pair in nodes.windows(2) {
            let ord = pair[0].total_cmp(&pair[1]);
            if ord == std::cmp::Ordering::Equal {
                return Err(Error::Data(
                    format!(
                        "line function evaluation nodes must not contain duplicate x coordinate {}",
                        pair[0]
                    )
                    .into(),
                ));
            }
            match dir {
                None => dir = Some(ord),
                Some(expected) if expected != ord => {
                    return Err(Error::Data(
                        "line function evaluation nodes must be strictly monotonic in x; use line_path for folding or non-monotonic curves"
                            .into(),
                    ));
                }
                Some(_) => {}
            }
        }
    }
    Ok(nodes)
}

#[derive(Clone, Copy)]
struct AdaptiveFrame {
    left: EvaluatedPoint,
    right: EvaluatedPoint,
    known_mid: Option<EvaluatedPoint>,
    depth: usize,
}

#[expect(
    clippy::cast_precision_loss,
    reason = "curve sample index counts stay well below 2^52 and interpolate parameter ratios"
)]
fn index_ratio(index: usize, denom: usize) -> f64 {
    (index as f64) / (denom as f64)
}

#[expect(
    clippy::too_many_lines,
    reason = "fixed and adaptive interval sampling share exact node reuse and budget accounting"
)]
fn sample_interval<F>(
    mode: Mode,
    start: f64,
    end: f64,
    periodic: bool,
    sampling: &CurveSampling,
    evaluator: &mut Evaluator<'_, F>,
    max_depth_reached: &mut usize,
) -> Result<Vec<EvaluatedPoint>>
where
    F: Fn(f64) -> Result<Option<[f64; 2]>>,
{
    match &sampling.0 {
        CurveSamplingRepr::Fixed { samples, .. } => {
            let n = *samples;
            let mut out = Vec::new();
            crate::data::source::reserve_source(&mut out, n)?;
            let span = end - start;
            if periodic {
                for i in 0..n {
                    let t = if i == 0 {
                        start
                    } else {
                        start + span * index_ratio(i, n)
                    };
                    let value = evaluator.call(t)?;
                    out.push(EvaluatedPoint { t, value });
                }
            } else {
                let denom = n - 1;
                for i in 0..n {
                    let t = if i == 0 {
                        start
                    } else if i + 1 == n {
                        end
                    } else {
                        start + span * index_ratio(i, denom)
                    };
                    let value = evaluator.call(t)?;
                    out.push(EvaluatedPoint { t, value });
                }
            }
            Ok(out)
        }
        CurveSamplingRepr::Adaptive {
            atol,
            rtol,
            initial_segments,
            max_depth,
            second_derivative_bound,
            ..
        } => {
            let m = *initial_segments;
            let span = end - start;

            // Evaluate the initial grid nodes once; each shared interior node
            // (and periodic wrap endpoint) is reused across adjacent segments.
            let initial_count = if periodic { m } else { m + 1 };
            let mut initial_nodes = Vec::new();
            crate::data::source::reserve_source(&mut initial_nodes, initial_count)?;
            for i in 0..initial_count {
                let t = if i == 0 {
                    start
                } else if !periodic && i == m {
                    end
                } else {
                    start + span * index_ratio(i, m)
                };
                let value = evaluator.call(t)?;
                initial_nodes.push(EvaluatedPoint { t, value });
            }

            let mut out = Vec::new();
            crate::data::source::reserve_source(&mut out, initial_count)?;
            out.push(initial_nodes[0]);

            // Process each initial segment left-to-right using an explicit stack
            // so left subsegments always emit before right subsegments.
            let mut stack: Vec<AdaptiveFrame> = Vec::new();
            for seg in 0..m {
                let left = initial_nodes[seg];
                let right = if periodic && seg + 1 == m {
                    // Periodic wrap shares f(start) without re-evaluating at `end`.
                    EvaluatedPoint {
                        t: end,
                        value: initial_nodes[0].value,
                    }
                } else {
                    initial_nodes[seg + 1]
                };
                stack.push(AdaptiveFrame {
                    left,
                    right,
                    known_mid: None,
                    depth: 0,
                });

                while let Some(frame) = stack.pop() {
                    crate::operation::checkpoint()?;
                    if frame.depth > *max_depth_reached {
                        *max_depth_reached = frame.depth;
                    }
                    let mid = if let Some(m_pt) = frame.known_mid {
                        m_pt
                    } else {
                        let t_mid = 0.5 * (frame.left.t + frame.right.t);
                        EvaluatedPoint {
                            t: t_mid,
                            value: evaluator.call(t_mid)?,
                        }
                    };
                    let t_q1 = 0.5 * (frame.left.t + mid.t);
                    let q1 = EvaluatedPoint {
                        t: t_q1,
                        value: evaluator.call(t_q1)?,
                    };
                    let t_q3 = 0.5 * (mid.t + frame.right.t);
                    let q3 = EvaluatedPoint {
                        t: t_q3,
                        value: evaluator.call(t_q3)?,
                    };

                    let is_wrap_end = periodic
                        && seg + 1 == m
                        && frame.right.t.total_cmp(&end) == std::cmp::Ordering::Equal;

                    let all_none = frame.left.value.is_none()
                        && q1.value.is_none()
                        && mid.value.is_none()
                        && q3.value.is_none()
                        && frame.right.value.is_none();
                    if all_none {
                        if !is_wrap_end {
                            crate::data::source::reserve_source(&mut out, 1)?;
                            out.push(frame.right);
                        }
                        continue;
                    }

                    let all_some = match (
                        frame.left.value,
                        q1.value,
                        mid.value,
                        q3.value,
                        frame.right.value,
                    ) {
                        (Some(v0), Some(vq1), Some(vmid), Some(vq3), Some(v1)) => {
                            Some((v0, vq1, vmid, vq3, v1))
                        }
                        _ => None,
                    };

                    let can_split = frame.depth < *max_depth
                        && mid.t.total_cmp(&frame.left.t) != std::cmp::Ordering::Equal
                        && mid.t.total_cmp(&frame.right.t) != std::cmp::Ordering::Equal;

                    if let Some((v0, vq1, vmid, vq3, v1)) = all_some {
                        let probes_ok = segment_within_tolerance(
                            mode,
                            frame.left.t,
                            frame.right.t,
                            v0,
                            v1,
                            [(0.25, vq1), (0.5, vmid), (0.75, vq3)],
                            *atol,
                            *rtol,
                            *second_derivative_bound,
                        );
                        if probes_ok {
                            // Emit the accepted right endpoint (skip the duplicate
                            // periodic wrap endpoint `t == end`).
                            if !is_wrap_end {
                                crate::data::source::reserve_source(&mut out, 1)?;
                                out.push(frame.right);
                            }
                        } else if can_split {
                            // Push right first so left is popped and emitted first.
                            // q1 and q3 become the reused midpoints of left and right!
                            crate::data::source::reserve_source(&mut stack, 2)?;
                            stack.push(AdaptiveFrame {
                                left: mid,
                                right: frame.right,
                                known_mid: Some(q3),
                                depth: frame.depth + 1,
                            });
                            stack.push(AdaptiveFrame {
                                left: frame.left,
                                right: mid,
                                known_mid: Some(q1),
                                depth: frame.depth + 1,
                            });
                        } else {
                            return Err(Error::Data(
                                Diagnostic::new(
                                    DiagnosticKind::NonConvergence {
                                        algorithm: "adaptive_curve_sampling",
                                        iterations: frame.depth,
                                        reason: NonConvergenceReason::IterationLimit,
                                    },
                                    format!(
                                        "adaptive curve sampling did not meet tolerance on [{}, {}] within max_depth={max_depth}",
                                        frame.left.t, frame.right.t
                                    ),
                                )
                                .with_context(
                                    ErrorContext::new().with_operation(OperationPhase::Prepare),
                                ),
                            ));
                        }
                    } else if can_split {
                        // Segment straddles an explicit `None` discontinuity boundary:
                        // refine up to max_depth, reusing q1 and q3 as child midpoints.
                        crate::data::source::reserve_source(&mut stack, 2)?;
                        stack.push(AdaptiveFrame {
                            left: mid,
                            right: frame.right,
                            known_mid: Some(q3),
                            depth: frame.depth + 1,
                        });
                        stack.push(AdaptiveFrame {
                            left: frame.left,
                            right: mid,
                            known_mid: Some(q1),
                            depth: frame.depth + 1,
                        });
                    } else {
                        // At max_depth across an explicit `None` boundary, emit the
                        // already-evaluated probe points in order so the gap breaks
                        // cleanly without ever drawing a chord across `None`.
                        crate::data::source::reserve_source(&mut out, 4)?;
                        out.push(q1);
                        out.push(mid);
                        out.push(q3);
                        if !is_wrap_end {
                            out.push(frame.right);
                        }
                    }
                }
            }
            Ok(out)
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "pure local tolerance check over endpoints, three probes, and optional second-derivative bound"
)]
fn segment_within_tolerance(
    mode: Mode,
    t0: f64,
    t1: f64,
    v0: [f64; 2],
    v1: [f64; 2],
    probes: [(f64, [f64; 2]); 3],
    atol: [f64; 2],
    rtol: f64,
    second_derivative_bound: Option<[f64; 2]>,
) -> bool {
    for (frac, actual) in probes {
        for &comp in mode.active_components() {
            let interp = v0[comp] + frac * (v1[comp] - v0[comp]);
            let err = (actual[comp] - interp).abs();
            let scale = actual[comp].abs().max(interp.abs());
            let tol = atol[mode.tol_slot(comp)] + rtol * scale;
            if err > tol || !err.is_finite() {
                return false;
            }
        }
    }
    if let Some(m_bound) = second_derivative_bound {
        let dt = (t1 - t0).abs();
        let dt2_over_8 = dt * dt / 8.0;
        let v_mid = probes[1].1;
        for &comp in mode.active_components() {
            let slot = mode.tol_slot(comp);
            let strict_err = m_bound[slot] * dt2_over_8;
            let scale = v0[comp].abs().max(v1[comp].abs()).max(v_mid[comp].abs());
            let tol = atol[slot] + rtol * scale;
            if strict_err > tol || !strict_err.is_finite() {
                return false;
            }
        }
    }
    true
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "packs finalized sample columns, runs, and Path2D geometry into one owning SampleResult"
)]
fn finalize_result(
    mode: Mode,
    points: &[EvaluatedPoint],
    periodic: bool,
    evaluations: usize,
    max_depth_reached: usize,
    param_unit: Option<&Unit>,
    x_unit: Option<&Unit>,
    y_unit: Option<&Unit>,
    owner: Option<&ElementRef>,
) -> Result<SampleResult> {
    let n = points.len();
    let defined_count = points.iter().filter(|p| p.value.is_some()).count();
    if defined_count == 0 {
        return Err(Error::Data(
            "curve function produced no defined points on the requested domain".into(),
        ));
    }

    let mut params = Vec::new();
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    let mut mask = Vec::new();
    crate::data::source::reserve_source(&mut params, n)?;
    crate::data::source::reserve_source(&mut xs, n)?;
    crate::data::source::reserve_source(&mut ys, n)?;
    crate::data::source::reserve_source(&mut mask, n)?;

    let mut segments = Vec::new();
    let mut run_start: Option<usize> = None;
    for (i, pt) in points.iter().enumerate() {
        params.push(pt.t);
        if let Some([x, y]) = pt.value {
            xs.push(Some(x));
            ys.push(Some(y));
            mask.push(true);
            if run_start.is_none() {
                run_start = Some(i);
            }
        } else {
            xs.push(match mode {
                Mode::Univariate => Some(pt.t),
                Mode::Parametric => None,
            });
            ys.push(None);
            mask.push(false);
            if let Some(start) = run_start.take() {
                crate::data::source::reserve_source(&mut segments, 1)?;
                segments.push(SampleSegment::new(start, i - start));
            }
        }
    }
    if let Some(start) = run_start {
        crate::data::source::reserve_source(&mut segments, 1)?;
        segments.push(SampleSegment::new(start, n - start));
    }

    let closed = periodic
        && defined_count >= 2
        && points.first().is_some_and(|p| p.value.is_some())
        && points.last().is_some_and(|p| p.value.is_some());

    let mut path = Path2D::new();
    if closed && segments.len() == 1 {
        let seg = segments[0];
        let mut iter = points[seg.start()..seg.end()]
            .iter()
            .filter_map(|p| p.value);
        if let Some([x0, y0]) = iter.next() {
            path = path.move_to(x0, y0)?;
            for [x, y] in iter {
                path = path.line_to(x, y)?;
            }
            path = path.close();
        }
    } else if closed && segments.len() >= 2 {
        // Interior middle runs first, then wrap last run seamlessly into first run.
        for seg in &segments[1..segments.len() - 1] {
            path = append_open_run(path, &points[seg.start()..seg.end()])?;
        }
        let last = segments[segments.len() - 1];
        let first = segments[0];
        let mut iter = points[last.start()..last.end()]
            .iter()
            .chain(&points[first.start()..first.end()])
            .filter_map(|p| p.value);
        if let Some([x0, y0]) = iter.next() {
            path = path.move_to(x0, y0)?;
            for [x, y] in iter {
                path = path.line_to(x, y)?;
            }
        }
    } else {
        for seg in &segments {
            path = append_open_run(path, &points[seg.start()..seg.end()])?;
        }
    }

    let param_name = match mode {
        Mode::Univariate => "x",
        Mode::Parametric => "t",
    };
    let mut parameters = NumericValues::new(param_name, params);
    if let Some(u) = param_unit {
        parameters = parameters.unit(u.clone())?;
    }
    let mut x_col = NumericValues::nullable("x", xs);
    if let Some(u) = x_unit {
        x_col = x_col.unit(u.clone())?;
    }
    let mut y_col = NumericValues::nullable("y", ys);
    if let Some(u) = y_unit {
        y_col = y_col.unit(u.clone())?;
    }
    let defined = BooleanValues::new("defined", mask);

    SampleResult::new(
        owner,
        parameters,
        x_col,
        y_col,
        defined,
        Geometry2D::Path(path),
        segments,
        periodic,
        closed,
        evaluations,
        max_depth_reached,
    )
}

fn append_open_run(mut path: Path2D, run: &[EvaluatedPoint]) -> Result<Path2D> {
    let mut iter = run.iter().filter_map(|p| p.value);
    if let Some([x0, y0]) = iter.next() {
        path = path.move_to(x0, y0)?;
        for [x, y] in iter {
            path = path.line_to(x, y)?;
        }
    }
    Ok(path)
}
