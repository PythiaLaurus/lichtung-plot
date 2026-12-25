//! Deterministic fixed, explicit-node, and adaptive 1/4–1/2–3/4 shared-node
//! curve sampling engine for univariate lines and 2D parametric curves (`§19`).

use std::cmp::Ordering;

use num_rational::BigRational;
use num_traits::{Signed, Zero};

use crate::data::RawKey;
use crate::elements::{ElementRef, Geometry2D, Path2D};
use crate::errors::{
    BudgetResource, Diagnostic, DiagnosticKind, ErrorContext, NonConvergenceReason, OperationPhase,
};
use crate::units::Unit;
use crate::{BooleanValues, Error, NumericValues, Result};

use super::{
    CurveDomain, CurveSampling, CurveSamplingRepr, Function, ParametricFunction, SampleResult,
    SampleSegment, MAX_CURVE_SAMPLES,
};

#[derive(Debug, Clone, Copy)]
struct EvaluatedPoint {
    t: f64,
    value: Option<[f64; 2]>,
}

#[derive(Clone, Copy)]
struct SampleUnits<'a> {
    param: Option<&'a Unit>,
    x: Option<&'a Unit>,
    y: Option<&'a Unit>,
}

#[derive(Clone, Copy)]
struct AdaptiveConfig {
    atol: [f64; 2],
    rtol: f64,
    initial_segments: usize,
    max_depth: usize,
    second_derivative_bound: Option<[f64; 2]>,
}

#[derive(Clone, Copy)]
struct AdaptiveFrame {
    left: EvaluatedPoint,
    right: EvaluatedPoint,
    known_mid: Option<EvaluatedPoint>,
    depth: usize,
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

    fn check_minimum_budget(&self, required: u128) -> Result<()> {
        if let Some(limit) = self.limit {
            if required > limit as u128 {
                return Err(budget_exceeded(required, limit as u128));
            }
        }
        Ok(())
    }

    fn call(&mut self, t: f64) -> Result<Option<[f64; 2]>> {
        crate::operation::checkpoint()?;
        let next = self
            .count
            .checked_add(1)
            .ok_or_else(|| Error::Render("function evaluation counter overflowed".into()))?;
        if let Some(limit) = self.limit {
            if next > limit {
                return Err(budget_exceeded(next as u128, limit as u128));
            }
        }
        self.count = next;
        let value = (self.eval)(t)?;
        crate::operation::checkpoint()?;
        Ok(value)
    }
}

fn budget_exceeded(required: u128, limit: u128) -> Error {
    Error::Data(
        Diagnostic::new(
            DiagnosticKind::BudgetExceeded {
                resource: BudgetResource::FunctionEvaluations,
                required,
                limit,
            },
            format!(
                "curve sampling exceeded function evaluation budget ({limit}); required at least {required} evaluations"
            ),
        )
        .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
    )
}

fn non_convergence(depth: usize, message: String) -> Error {
    Error::Data(
        Diagnostic::new(
            DiagnosticKind::NonConvergence {
                algorithm: "adaptive_curve_sampling",
                iterations: depth,
                reason: NonConvergenceReason::IterationLimit,
            },
            message,
        )
        .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
    )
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

fn finite_cmp(a: f64, b: f64) -> Option<Ordering> {
    a.partial_cmp(&b)
}

fn floats_equal(a: f64, b: f64) -> bool {
    finite_cmp(a, b) == Some(Ordering::Equal)
}

fn strictly_between(left: f64, mid: f64, right: f64) -> bool {
    if !mid.is_finite() {
        return false;
    }
    let dir = finite_cmp(left, right);
    matches!(dir, Some(Ordering::Less | Ordering::Greater))
        && finite_cmp(left, mid) == dir
        && finite_cmp(mid, right) == dir
}

fn can_represent_probes(left: f64, right: f64) -> bool {
    let mid = left.midpoint(right);
    if !strictly_between(left, mid, right) {
        return false;
    }
    let q1 = left.midpoint(mid);
    let q3 = mid.midpoint(right);
    strictly_between(left, q1, mid) && strictly_between(mid, q3, right)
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
    let units = SampleUnits {
        param: x_unit,
        x: x_unit,
        y: y_unit,
    };
    sample_curve(
        Mode::Univariate,
        &eval,
        domain,
        sampling,
        resolved_interval,
        units,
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
    let units = SampleUnits {
        param: parameter_unit,
        x: x_unit,
        y: y_unit,
    };
    sample_curve(
        Mode::Parametric,
        &eval,
        domain,
        sampling,
        None,
        units,
        owner,
    )
}

fn sample_curve<F>(
    mode: Mode,
    eval: &F,
    domain: &CurveDomain,
    sampling: &CurveSampling,
    resolved_interval: Option<(f64, f64)>,
    units: SampleUnits<'_>,
    owner: Option<&ElementRef>,
) -> Result<SampleResult>
where
    F: Fn(f64) -> Result<Option<[f64; 2]>>,
{
    let periodic = domain.is_periodic();
    let mut evaluator = Evaluator::new(eval, sampling.get_max_evals());
    let mut max_depth_reached = 0_usize;

    let points: Vec<EvaluatedPoint> = match domain {
        CurveDomain::Nodes { values, .. } => {
            let nodes = validate_nodes(mode, values)?;
            evaluator.check_minimum_budget(nodes.len() as u128)?;
            evaluate_grid(&nodes, &mut evaluator)?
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
        units,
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
            if floats_equal(start, end) {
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
        let mut dir: Option<Ordering> = None;
        for pair in nodes.windows(2) {
            let ord = finite_cmp(pair[0], pair[1]).expect("validated finite nodes");
            if ord == Ordering::Equal {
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

#[expect(
    clippy::cast_precision_loss,
    reason = "bounded grid counts <= MAX_CURVE_SAMPLES stay exact in f64 mantissa"
)]
fn index_ratio(index: usize, denom: usize) -> f64 {
    (index as f64) / (denom as f64)
}

/// Overflow-safe, endpoint-exact linear interpolation at `index / denom` on `[start, end]`.
fn interpolate_grid_point(start: f64, end: f64, index: usize, denom: usize) -> f64 {
    if index == 0 {
        return start;
    }
    if index == denom {
        return end;
    }
    let complement = denom - index;
    if index == complement {
        return start.midpoint(end);
    }
    let (anchor, target, step_index) = if index < complement {
        (start, end, index)
    } else {
        (end, start, complement)
    };
    let ratio = index_ratio(step_index, denom);
    let diff = target - anchor;
    if diff.is_finite() {
        anchor + diff * ratio
    } else {
        // Opposite-sign extreme endpoints: halving is exact (exponent - 1) and
        // `half_diff` is guaranteed finite; doubling back stays finite.
        let half_anchor = 0.5 * anchor;
        let half_diff = 0.5 * target - half_anchor;
        2.0 * (half_anchor + half_diff * ratio)
    }
}

/// Build a strictly ordered, collision-free uniform parameter grid for fixed or
/// adaptive initial intervals before invoking any user callback.
fn generate_uniform_grid(
    start: f64,
    end: f64,
    count: usize,
    denom: usize,
    periodic: bool,
) -> Result<Vec<f64>> {
    if count > MAX_CURVE_SAMPLES + 1 {
        return Err(Error::Data(
            Diagnostic::new(
                DiagnosticKind::InvalidValue {
                    value: Some(RawKey::from(crate::data::ExactInteger::from(count))),
                    constraint: format!("at most {} initial curve points", MAX_CURVE_SAMPLES + 1),
                },
                format!("curve grid requires {count} initial points, exceeding safe limit"),
            )
            .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
        ));
    }
    let direction = finite_cmp(start, end).ok_or_else(|| {
        Error::Data("curve interval endpoints must be finite and distinct".into())
    })?;
    let mut grid = Vec::new();
    crate::data::source::reserve_source(&mut grid, count)?;
    for i in 0..count {
        crate::operation::check()?;
        let t = interpolate_grid_point(start, end, i, denom);
        if !t.is_finite() {
            return Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::InvalidValue {
                        value: Some(RawKey::Float(t)),
                        constraint: "finite generated curve grid coordinate".to_owned(),
                    },
                    format!(
                        "generated curve grid point {i}/{count} on [{start}, {end}] is not finite"
                    ),
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
            ));
        }
        if let Some(&prev) = grid.last() {
            if finite_cmp(prev, t) != Some(direction) {
                return Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::InvalidValue {
                            value: Some(RawKey::Float(t)),
                            constraint: "strictly distinct f64 sample grid points".to_owned(),
                        },
                        format!(
                            "cannot place {count} distinct floating-point sample nodes on [{start}, {end}]; nodes {prev} and {t} collide in f64 precision"
                        ),
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
                ));
            }
        }
        grid.push(t);
    }
    if periodic {
        if let Some(&last) = grid.last() {
            if finite_cmp(last, end) != Some(direction) {
                return Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::InvalidValue {
                            value: Some(RawKey::Float(last)),
                            constraint: "distinct periodic wrap span in f64 precision".to_owned(),
                        },
                        format!(
                            "cannot place {count} distinct periodic sample nodes on [{start}, {end}) in f64 precision"
                        ),
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
                ));
            }
        }
    }
    Ok(grid)
}

fn evaluate_grid<F>(grid: &[f64], evaluator: &mut Evaluator<'_, F>) -> Result<Vec<EvaluatedPoint>>
where
    F: Fn(f64) -> Result<Option<[f64; 2]>>,
{
    let mut out = Vec::new();
    crate::data::source::reserve_source(&mut out, grid.len())?;
    for &t in grid {
        let value = evaluator.call(t)?;
        out.push(EvaluatedPoint { t, value });
    }
    Ok(out)
}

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
            sample_fixed(start, end, *samples, periodic, evaluator)
        }
        CurveSamplingRepr::Adaptive {
            atol,
            rtol,
            initial_segments,
            max_depth,
            second_derivative_bound,
            ..
        } => {
            let config = AdaptiveConfig {
                atol: *atol,
                rtol: *rtol,
                initial_segments: *initial_segments,
                max_depth: *max_depth,
                second_derivative_bound: *second_derivative_bound,
            };
            sample_adaptive(
                mode,
                start,
                end,
                periodic,
                config,
                evaluator,
                max_depth_reached,
            )
        }
    }
}

fn sample_fixed<F>(
    start: f64,
    end: f64,
    samples: usize,
    periodic: bool,
    evaluator: &mut Evaluator<'_, F>,
) -> Result<Vec<EvaluatedPoint>>
where
    F: Fn(f64) -> Result<Option<[f64; 2]>>,
{
    evaluator.check_minimum_budget(samples as u128)?;
    let denom = if periodic { samples } else { samples - 1 };
    let grid = generate_uniform_grid(start, end, samples, denom, periodic)?;
    evaluate_grid(&grid, evaluator)
}

fn sample_adaptive<F>(
    mode: Mode,
    start: f64,
    end: f64,
    periodic: bool,
    config: AdaptiveConfig,
    evaluator: &mut Evaluator<'_, F>,
    max_depth_reached: &mut usize,
) -> Result<Vec<EvaluatedPoint>>
where
    F: Fn(f64) -> Result<Option<[f64; 2]>>,
{
    let segments = config.initial_segments;
    let required_initial = if periodic {
        segments as u128
    } else {
        (segments as u128) + 1
    };
    evaluator.check_minimum_budget(required_initial)?;
    let initial_count = usize::try_from(required_initial).map_err(|_| {
        Error::Data("adaptive initial_segments count overflows platform size".into())
    })?;
    let initial_grid = generate_uniform_grid(start, end, initial_count, segments, periodic)?;
    let initial_nodes = evaluate_grid(&initial_grid, evaluator)?;

    let mut out = Vec::new();
    crate::data::source::reserve_source(&mut out, initial_count)?;
    out.push(initial_nodes[0]);

    let mut stack: Vec<AdaptiveFrame> = Vec::new();
    for seg in 0..segments {
        let left = initial_nodes[seg];
        let is_last_periodic = periodic && seg + 1 == segments;
        let right = if is_last_periodic {
            // Periodic wrap shares f(start) without re-evaluating at `end`.
            EvaluatedPoint {
                t: end,
                value: initial_nodes[0].value,
            }
        } else {
            initial_nodes[seg + 1]
        };
        refine_adaptive_segment(
            mode,
            left,
            right,
            is_last_periodic.then_some(end),
            config,
            evaluator,
            &mut stack,
            &mut out,
            max_depth_reached,
        )?;
    }
    Ok(out)
}

fn evaluate_probes<F>(
    frame: AdaptiveFrame,
    evaluator: &mut Evaluator<'_, F>,
) -> Result<(EvaluatedPoint, EvaluatedPoint, EvaluatedPoint)>
where
    F: Fn(f64) -> Result<Option<[f64; 2]>>,
{
    let t_mid = frame
        .known_mid
        .map_or_else(|| frame.left.t.midpoint(frame.right.t), |m| m.t);
    let t_q1 = frame.left.t.midpoint(t_mid);
    let t_q3 = t_mid.midpoint(frame.right.t);
    if !strictly_between(frame.left.t, t_mid, frame.right.t)
        || !strictly_between(frame.left.t, t_q1, t_mid)
        || !strictly_between(t_mid, t_q3, frame.right.t)
    {
        return Err(non_convergence(
            frame.depth,
            format!(
                "adaptive curve sampling cannot represent distinct 1/4, 1/2, 3/4 probes in f64 precision on [{}, {}]",
                frame.left.t, frame.right.t
            ),
        ));
    }
    let mid = if let Some(m_pt) = frame.known_mid {
        m_pt
    } else {
        EvaluatedPoint {
            t: t_mid,
            value: evaluator.call(t_mid)?,
        }
    };
    let q1 = EvaluatedPoint {
        t: t_q1,
        value: evaluator.call(t_q1)?,
    };
    let q3 = EvaluatedPoint {
        t: t_q3,
        value: evaluator.call(t_q3)?,
    };
    Ok((q1, mid, q3))
}

fn push_split_children(
    stack: &mut Vec<AdaptiveFrame>,
    frame: AdaptiveFrame,
    mid: EvaluatedPoint,
    q1: EvaluatedPoint,
    q3: EvaluatedPoint,
) -> Result<()> {
    let next_depth = frame
        .depth
        .checked_add(1)
        .ok_or_else(|| Error::Render("adaptive curve depth overflowed".into()))?;
    // Push right first so left is popped and emitted first.
    // `q1` and `q3` become the reused midpoints of left and right!
    crate::data::source::reserve_source(stack, 2)?;
    stack.push(AdaptiveFrame {
        left: mid,
        right: frame.right,
        known_mid: Some(q3),
        depth: next_depth,
    });
    stack.push(AdaptiveFrame {
        left: frame.left,
        right: mid,
        known_mid: Some(q1),
        depth: next_depth,
    });
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "adaptive segment refinement threads shared stack, output buffer, and evaluator state"
)]
fn refine_adaptive_segment<F>(
    mode: Mode,
    left: EvaluatedPoint,
    right: EvaluatedPoint,
    periodic_wrap_end: Option<f64>,
    config: AdaptiveConfig,
    evaluator: &mut Evaluator<'_, F>,
    stack: &mut Vec<AdaptiveFrame>,
    out: &mut Vec<EvaluatedPoint>,
    max_depth_reached: &mut usize,
) -> Result<()>
where
    F: Fn(f64) -> Result<Option<[f64; 2]>>,
{
    stack.clear();
    crate::data::source::reserve_source(stack, 1)?;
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
        let (q1, mid, q3) = evaluate_probes(frame, evaluator)?;
        let is_wrap_end = periodic_wrap_end.is_some_and(|end| floats_equal(frame.right.t, end));

        if frame.left.value.is_none()
            && q1.value.is_none()
            && mid.value.is_none()
            && q3.value.is_none()
            && frame.right.value.is_none()
        {
            if !is_wrap_end {
                crate::data::source::reserve_source(out, 1)?;
                out.push(frame.right);
            }
            continue;
        }

        let children_representable =
            can_represent_probes(frame.left.t, mid.t) && can_represent_probes(mid.t, frame.right.t);
        let can_split = frame.depth < config.max_depth && children_representable;

        if let (Some(v0), Some(vq1), Some(vmid), Some(vq3), Some(v1)) = (
            frame.left.value,
            q1.value,
            mid.value,
            q3.value,
            frame.right.value,
        ) {
            let probes = [(q1.t, vq1), (mid.t, vmid), (q3.t, vq3)];
            if segment_within_tolerance(mode, frame.left.t, frame.right.t, v0, v1, probes, config) {
                if !is_wrap_end {
                    crate::data::source::reserve_source(out, 1)?;
                    out.push(frame.right);
                }
            } else if can_split {
                push_split_children(stack, frame, mid, q1, q3)?;
            } else {
                let reason = if !children_representable && frame.depth < config.max_depth {
                    format!(
                        "adaptive curve sampling exhausted f64 precision before meeting tolerance on [{}, {}]",
                        frame.left.t, frame.right.t
                    )
                } else {
                    format!(
                        "adaptive curve sampling did not meet tolerance on [{}, {}] within max_depth={}",
                        frame.left.t, frame.right.t, config.max_depth
                    )
                };
                return Err(non_convergence(frame.depth, reason));
            }
        } else if can_split {
            // Segment straddles an explicit `None` discontinuity boundary:
            // refine up to max_depth (or f64 probe resolution), reusing q1 and q3.
            push_split_children(stack, frame, mid, q1, q3)?;
        } else {
            // Emit the already-verified distinct probe points in order so the
            // gap breaks cleanly without ever drawing a chord across `None`.
            crate::data::source::reserve_source(out, 4)?;
            out.push(q1);
            out.push(mid);
            out.push(q3);
            if !is_wrap_end {
                out.push(frame.right);
            }
        }
    }
    Ok(())
}

/// Exact rational conversion of a finite binary64 value (lossless, zero overflow/underflow).
fn exact_q(value: f64) -> Option<BigRational> {
    BigRational::from_float(value)
}

/// Exact rational tolerance check over the three interior probes and optional
/// `M * dt^2 / 8` second-derivative bound. Uses `BigRational` so extreme spans,
/// tiny/huge slopes, and extreme `M * dt^2 / 8` products never overflow, underflow,
/// or misjudge near tolerance boundaries.
fn segment_within_tolerance(
    mode: Mode,
    t0: f64,
    t1: f64,
    v0: [f64; 2],
    v1: [f64; 2],
    probes: [(f64, [f64; 2]); 3],
    config: AdaptiveConfig,
) -> bool {
    let (Some(qt0), Some(qt1), Some(rel_tol), Some(abs_x), Some(abs_y)) = (
        exact_q(t0),
        exact_q(t1),
        exact_q(config.rtol),
        exact_q(config.atol[0]),
        exact_q(config.atol[1]),
    ) else {
        return false;
    };
    let dt_signed = &qt1 - &qt0;
    if dt_signed.is_zero() {
        return false;
    }

    let abs_tol = [abs_x, abs_y];

    let mut qv0: [Option<BigRational>; 2] = [None, None];
    let mut qv1: [Option<BigRational>; 2] = [None, None];
    for &comp in mode.active_components() {
        qv0[comp] = exact_q(v0[comp]);
        qv1[comp] = exact_q(v1[comp]);
        if qv0[comp].is_none() || qv1[comp].is_none() {
            return false;
        }
    }

    for (t_probe, actual) in probes {
        let Some(qtp) = exact_q(t_probe) else {
            return false;
        };
        let lambda = (&qtp - &qt0) / &dt_signed;
        for &comp in mode.active_components() {
            let Some(qact) = exact_q(actual[comp]) else {
                return false;
            };
            let v0_q = qv0[comp].as_ref().expect("validated component v0");
            let v1_q = qv1[comp].as_ref().expect("validated component v1");
            let interp = v0_q + &lambda * (v1_q - v0_q);
            let err = (&qact - &interp).abs();
            let scale = qact.abs().max(interp.abs());
            let tol = &abs_tol[mode.tol_slot(comp)] + &rel_tol * scale;
            if err > tol {
                return false;
            }
        }
    }

    if let Some(m_bound) = config.second_derivative_bound {
        let dt_abs = dt_signed.abs();
        let eight = BigRational::from_integer(8.into());
        let dt2_over_8 = (&dt_abs * &dt_abs) / eight;
        let v_mid = probes[1].1;
        for &comp in mode.active_components() {
            let slot = mode.tol_slot(comp);
            let (Some(qm), Some(qmid)) = (exact_q(m_bound[slot]), exact_q(v_mid[comp])) else {
                return false;
            };
            let v0_q = qv0[comp].as_ref().expect("validated component v0");
            let v1_q = qv1[comp].as_ref().expect("validated component v1");
            let strict_err = qm * &dt2_over_8;
            let scale = v0_q.abs().max(v1_q.abs()).max(qmid.abs());
            let tol = &abs_tol[slot] + &rel_tol * scale;
            if strict_err > tol {
                return false;
            }
        }
    }
    true
}

struct SampleColumns {
    params: Vec<f64>,
    xs: Vec<Option<f64>>,
    ys: Vec<Option<f64>>,
    mask: Vec<bool>,
    segments: Vec<SampleSegment>,
    defined_count: usize,
}

fn build_sample_columns(mode: Mode, points: &[EvaluatedPoint]) -> Result<SampleColumns> {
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

    Ok(SampleColumns {
        params,
        xs,
        ys,
        mask,
        segments,
        defined_count,
    })
}

fn build_sample_path(
    points: &[EvaluatedPoint],
    segments: &[SampleSegment],
    closed: bool,
) -> Result<Path2D> {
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
        for seg in segments {
            path = append_open_run(path, &points[seg.start()..seg.end()])?;
        }
    }
    Ok(path)
}

fn finalize_result(
    mode: Mode,
    points: &[EvaluatedPoint],
    periodic: bool,
    evaluations: usize,
    max_depth_reached: usize,
    units: SampleUnits<'_>,
    owner: Option<&ElementRef>,
) -> Result<SampleResult> {
    let cols = build_sample_columns(mode, points)?;
    let closed = periodic
        && cols.defined_count >= 2
        && points.first().is_some_and(|p| p.value.is_some())
        && points.last().is_some_and(|p| p.value.is_some());
    let path = build_sample_path(points, &cols.segments, closed)?;

    let param_name = match mode {
        Mode::Univariate => "x",
        Mode::Parametric => "t",
    };
    let mut parameters = NumericValues::new(param_name, cols.params);
    if let Some(u) = units.param {
        parameters = parameters.unit(u.clone())?;
    }
    let mut x_col = NumericValues::nullable("x", cols.xs);
    if let Some(u) = units.x {
        x_col = x_col.unit(u.clone())?;
    }
    let mut y_col = NumericValues::nullable("y", cols.ys);
    if let Some(u) = units.y {
        y_col = y_col.unit(u.clone())?;
    }
    let defined = BooleanValues::new("defined", cols.mask);

    SampleResult::new(
        owner,
        parameters,
        x_col,
        y_col,
        defined,
        Geometry2D::Path(path),
        cols.segments,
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
