//! Normal-direction error bands along source-ordered [`crate::kind::LinePath`] curves.
//!
//! Tangents and unit normals are evaluated in the declared metric in original source
//! coordinates before any display-unit conversion, axis reversal, or nonlinear projection.

use std::fmt;
use std::sync::Arc;

use super::{LineGroup, LineMark, LinePoint};
use crate::builder::PlotDescription;
use crate::coordinates::scale::clip_polygon_axis as clip;
use crate::data::source::{collect_source, push_source, reserve_source};
use crate::data::{DataRole, DataValue, NdArray, SourceMembers, SourceRows};
use crate::input::NormalBandInput;
use crate::layout::{Layout, Projection};
use crate::numeric::binary::has_nonzero_area;
use crate::render::backend::{FillStyle, Point2D};
use crate::spec::{GapPolicy, PlotMeasureContext};
use crate::units::{Converter, Unit};
use crate::{Error, NumericValues, Result};

/// Metric used to define tangents, unit normals, and normal-band offsets on a
/// [`crate::kind::LinePath`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NormalMetric {
    repr: NormalMetricRepr,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum NormalMetricRepr {
    Isotropic,
    Scaled { x: f64, y: f64 },
}

impl Default for NormalMetric {
    fn default() -> Self {
        Self::isotropic()
    }
}

impl NormalMetric {
    /// Euclidean metric in bare coordinates or commensurable physical difference units.
    #[must_use]
    pub const fn isotropic() -> Self {
        Self {
            repr: NormalMetricRepr::Isotropic,
        }
    }

    /// Explicit positive finite coordinate scales `(x, y)` per unit normal distance.
    ///
    /// A displacement `(dx, dy)` in source coordinates has metric components
    /// `(dx / x, dy / y)` and norm `hypot(dx / x, dy / y)`.
    pub fn scaled(x: f64, y: f64) -> Result<Self> {
        if !x.is_finite() || x <= 0.0 || !y.is_finite() || y <= 0.0 {
            return Err(Error::Data(
                format!(
                    "line path normal_band: metric scales must be positive and finite, got ({x}, {y})"
                )
                .into(),
            ));
        }
        Ok(Self {
            repr: NormalMetricRepr::Scaled { x, y },
        })
    }

    /// Whether this metric is the default isotropic Euclidean metric.
    #[must_use]
    pub const fn is_isotropic(self) -> bool {
        matches!(self.repr, NormalMetricRepr::Isotropic)
    }

    /// Explicit positive finite `(x, y)` scales, or `None` for [`Self::isotropic`].
    #[must_use]
    pub const fn scales(self) -> Option<(f64, f64)> {
        match self.repr {
            NormalMetricRepr::Isotropic => None,
            NormalMetricRepr::Scaled { x, y } => Some((x, y)),
        }
    }
}

impl fmt::Display for NormalMetric {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.repr {
            NormalMetricRepr::Isotropic => write!(f, "isotropic"),
            NormalMetricRepr::Scaled { x, y } => write!(f, "scaled(x={x}, y={y})"),
        }
    }
}

/// One simple (non-self-intersecting) normal-band polygon between two adjacent
/// retained observations along a [`LineGroup`].
#[derive(Debug, Clone)]
pub(crate) struct NormalBandSpan {
    /// Display-unit polygon vertices in `(x, y)` order (3 or 4 vertices).
    pub(crate) display_face: Vec<[f64; 2]>,
    /// Source-unit polygon vertices when either axis has a nonlinear unit map.
    pub(crate) source_face: Option<Vec<[f64; 2]>>,
    /// Parent table row slots `[start, end]` of the two source endpoints.
    pub(crate) parent_slots: [usize; 2],
}

enum MetricPlan {
    BareIsotropic,
    PhysicalIsotropic {
        y_to_metric: Option<Converter>,
        metric_to_y: Option<Converter>,
        err_to_metric: Option<Converter>,
    },
    Scaled {
        sx: f64,
        sy: f64,
        err_to_unitless: Option<Converter>,
    },
}

impl MetricPlan {
    fn resolve_physical_isotropic(
        metric: NormalMetric,
        xu: &Unit,
        yu: &Unit,
        err_unit: Option<&Unit>,
    ) -> Result<Self> {
        let x_diff = xu.difference().map_err(|err| {
            Error::Data(
                format!(
                    "line path normal_band: x unit {:?} has no linear difference under metric {metric}: {err}",
                    xu.expression()
                )
                .into(),
            )
        })?;
        let y_diff = yu.difference().map_err(|err| {
            Error::Data(
                format!(
                    "line path normal_band: y unit {:?} has no linear difference under metric {metric}: {err}",
                    yu.expression()
                )
                .into(),
            )
        })?;
        let (y_to_metric, metric_to_y) = if y_diff.same_representation(&x_diff) {
            (None, None)
        } else {
            let y_to_m = y_diff.converter_to(&x_diff).map_err(|err| {
                Error::Data(
                    format!(
                        "line path normal_band: x unit {:?} and y unit {:?} are incommensurable under metric {metric}: {err}",
                        xu.expression(),
                        yu.expression()
                    )
                    .into(),
                )
            })?;
            let m_to_y = x_diff.converter_to(&y_diff)?;
            (Some(y_to_m), Some(m_to_y))
        };
        let err_to_metric = if let Some(eu) = err_unit {
            if eu.may_be_temperature_point() {
                return Err(Error::Data(
                    format!(
                        "line path normal_band: normal_error uses temperature point unit {:?} under metric {metric}; declare a temperature difference unit such as Δ°C, Δ°F, or ΔK",
                        eu.expression()
                    )
                    .into(),
                ));
            }
            if eu.same_representation(&x_diff) {
                None
            } else {
                Some(eu.converter_to(&x_diff).map_err(|err| {
                    Error::Data(
                        format!(
                            "line path normal_band: normal_error unit {:?} is incompatible with metric {metric} (working difference unit {:?}): {err}",
                            eu.expression(),
                            x_diff.expression()
                        )
                        .into(),
                    )
                })?)
            }
        } else {
            if !y_diff.same_representation(&x_diff) {
                return Err(Error::Data(
                    format!(
                        "line path normal_band: normal_error requires an explicit unit when x ({:?}) and y ({:?}) use different units under metric {metric}",
                        xu.expression(),
                        yu.expression()
                    )
                    .into(),
                ));
            }
            None
        };
        Ok(Self::PhysicalIsotropic {
            y_to_metric,
            metric_to_y,
            err_to_metric,
        })
    }

    fn resolve(
        metric: NormalMetric,
        x_unit: Option<&Unit>,
        y_unit: Option<&Unit>,
        err_unit: Option<&Unit>,
    ) -> Result<Self> {
        match metric.repr {
            NormalMetricRepr::Isotropic => match (x_unit, y_unit) {
                (None, None) => {
                    if let Some(eu) = err_unit {
                        return Err(Error::Data(
                            format!(
                                "line path normal_band: normal_error declares unit {:?}, but x and y have no declared unit under metric {metric}",
                                eu.expression()
                            )
                            .into(),
                        ));
                    }
                    Ok(Self::BareIsotropic)
                }
                (Some(xu), None) => Err(Error::Data(
                    format!(
                        "line path normal_band: x uses unit {:?} while y is unmeasured under metric {metric}; declare a compatible y unit or an explicit scaled metric",
                        xu.expression()
                    )
                    .into(),
                )),
                (None, Some(yu)) => Err(Error::Data(
                    format!(
                        "line path normal_band: y uses unit {:?} while x is unmeasured under metric {metric}; declare a compatible x unit or an explicit scaled metric",
                        yu.expression()
                    )
                    .into(),
                )),
                (Some(xu), Some(yu)) => Self::resolve_physical_isotropic(metric, xu, yu, err_unit),
            },
            NormalMetricRepr::Scaled { x: sx, y: sy } => {
                let err_to_unitless = if let Some(eu) = err_unit {
                    let one = Unit::parse("1")?;
                    if eu.same_representation(&one) {
                        None
                    } else {
                        Some(eu.converter_to(&one).map_err(|err| {
                            Error::Data(
                                format!(
                                    "line path normal_band: normal_error unit {:?} must be dimensionless under metric {metric}: {err}",
                                    eu.expression()
                                )
                                .into(),
                            )
                        })?)
                    }
                } else {
                    None
                };
                Ok(Self::Scaled {
                    sx,
                    sy,
                    err_to_unitless,
                })
            }
        }
    }

    fn tangent_to_metric(
        &self,
        dx: f64,
        dy: f64,
        slot: usize,
        metric: NormalMetric,
    ) -> Result<(f64, f64)> {
        let (tx, ty) = match self {
            Self::BareIsotropic => (dx, dy),
            Self::PhysicalIsotropic { y_to_metric, .. } => {
                let ty = match y_to_metric {
                    Some(conv) => conv.convert(dy)?,
                    None => dy,
                };
                if dy != 0.0 && ty == 0.0 {
                    return Err(Error::Data(
                        format!(
                            "line path normal_band: y tangent difference underflowed to zero at source slot {slot} under metric {metric}"
                        )
                        .into(),
                    ));
                }
                (dx, ty)
            }
            Self::Scaled { sx, sy, .. } => {
                let tx = dx / sx;
                let ty = dy / sy;
                if (dx != 0.0 && tx == 0.0) || (dy != 0.0 && ty == 0.0) {
                    return Err(Error::Data(
                        format!(
                            "line path normal_band: scaled tangent difference underflowed to zero at source slot {slot} under metric {metric}"
                        )
                        .into(),
                    ));
                }
                (tx, ty)
            }
        };
        if !tx.is_finite() || !ty.is_finite() {
            return Err(Error::Data(
                format!(
                    "line path normal_band: tangent difference overflowed at source slot {slot} under metric {metric}"
                )
                .into(),
            ));
        }
        Ok((tx, ty))
    }

    fn error_to_metric(&self, raw_error: f64, slot: usize, metric: NormalMetric) -> Result<f64> {
        if !raw_error.is_finite() || raw_error < 0.0 {
            return Err(Error::Data(
                format!(
                    "line path normal_band: normal_error must be finite and non-negative, got {raw_error} at source slot {slot} under metric {metric}"
                )
                .into(),
            ));
        }
        let converted = match self {
            Self::BareIsotropic => raw_error,
            Self::PhysicalIsotropic { err_to_metric, .. } => match err_to_metric {
                Some(conv) => conv.convert(raw_error)?,
                None => raw_error,
            },
            Self::Scaled {
                err_to_unitless, ..
            } => match err_to_unitless {
                Some(conv) => conv.convert(raw_error)?,
                None => raw_error,
            },
        };
        if !converted.is_finite() || converted < 0.0 {
            return Err(Error::Data(
                format!(
                    "line path normal_band: normal_error converted to invalid value {converted} at source slot {slot} under metric {metric}"
                )
                .into(),
            ));
        }
        if raw_error > 0.0 && converted == 0.0 {
            return Err(Error::Data(
                format!(
                    "line path normal_band: positive normal_error underflowed to zero at source slot {slot} under metric {metric}"
                )
                .into(),
            ));
        }
        Ok(converted)
    }

    fn offset_to_source(
        &self,
        em: f64,
        nx: f64,
        ny: f64,
        slot: usize,
        metric: NormalMetric,
    ) -> Result<(f64, f64)> {
        let (x_offset, y_offset) = match self {
            Self::BareIsotropic => (em * nx, em * ny),
            Self::PhysicalIsotropic { metric_to_y, .. } => {
                let x_off = em * nx;
                let y_metric = em * ny;
                let y_off = match metric_to_y {
                    Some(conv) => conv.convert(y_metric)?,
                    None => y_metric,
                };
                (x_off, y_off)
            }
            Self::Scaled { sx, sy, .. } => ((em * nx) * sx, (em * ny) * sy),
        };
        if !x_offset.is_finite() || !y_offset.is_finite() {
            return Err(Error::Data(
                format!(
                    "line path normal_band: normal offset overflowed at source slot {slot} under metric {metric}"
                )
                .into(),
            ));
        }
        if em > 0.0 && ((nx != 0.0 && x_offset == 0.0) || (ny != 0.0 && y_offset == 0.0)) {
            return Err(Error::Data(
                format!(
                    "line path normal_band: nonzero normal offset underflowed to zero at source slot {slot} under metric {metric}"
                )
                .into(),
            ));
        }
        Ok((x_offset, y_offset))
    }
}

fn validate_unit_normal(
    comp_x: f64,
    comp_y: f64,
    slot: usize,
    metric: NormalMetric,
) -> Result<(f64, f64)> {
    if !comp_x.is_finite() || !comp_y.is_finite() {
        return Err(Error::Data(
            format!(
                "line path normal_band: supplied normal ({comp_x}, {comp_y}) must be finite at source slot {slot} under metric {metric}"
            )
            .into(),
        ));
    }
    let norm = comp_x.hypot(comp_y);
    if !norm.is_finite() || norm == 0.0 {
        return Err(Error::Data(
            format!(
                "line path normal_band: supplied normal ({comp_x}, {comp_y}) has zero or non-finite length at source slot {slot} under metric {metric}"
            )
            .into(),
        ));
    }
    Ok((comp_x / norm, comp_y / norm))
}

fn read_supplied_normal(
    normals: &NdArray<f64, 2>,
    slot: usize,
    metric: NormalMetric,
) -> Result<(f64, f64)> {
    let Some(Some(&comp_x)) = normals.get([slot, 0]) else {
        return Err(Error::Data(
            format!(
                "line path normal_band: missing normal x component at source slot {slot} under metric {metric}"
            )
            .into(),
        ));
    };
    let Some(Some(&comp_y)) = normals.get([slot, 1]) else {
        return Err(Error::Data(
            format!(
                "line path normal_band: missing normal y component at source slot {slot} under metric {metric}"
            )
            .into(),
        ));
    };
    validate_unit_normal(comp_x, comp_y, slot, metric)
}

fn read_error_slot(
    error: &NumericValues,
    slot: usize,
    allow_gaps: bool,
    metric: NormalMetric,
) -> Result<Option<f64>> {
    match error.get(slot) {
        Some(Some(v)) => {
            if !v.is_finite() || v < 0.0 {
                return Err(Error::Data(
                    format!(
                        "line path normal_band: normal_error must be finite and non-negative, got {v} at source slot {slot} under metric {metric}"
                    )
                    .into(),
                ));
            }
            Ok(Some(v))
        }
        Some(None) => {
            if allow_gaps {
                Ok(None)
            } else {
                Err(Error::Data(
                    format!(
                        "line path normal_band: missing normal_error at source slot {slot} under metric {metric}"
                    )
                    .into(),
                ))
            }
        }
        None => Err(Error::Data(
            format!(
                "line path normal_band: source slot {slot} is outside normal_error length {}",
                error.len()
            )
            .into(),
        )),
    }
}

fn add_offset_checked(
    base: f64,
    offset: f64,
    axis: &str,
    slot: usize,
    metric: NormalMetric,
) -> Result<(f64, f64)> {
    let plus = base + offset;
    let minus = base - offset;
    if !plus.is_finite() || !minus.is_finite() {
        return Err(Error::Data(
            format!(
                "line path normal_band: {axis} offset endpoint overflowed at source slot {slot} under metric {metric}"
            )
            .into(),
        ));
    }
    if offset != 0.0 && (plus.to_bits() == base.to_bits() || minus.to_bits() == base.to_bits()) {
        return Err(Error::Data(
            format!(
                "line path normal_band: {axis} offset lost precision against coordinate {base} at source slot {slot} under metric {metric}"
            )
            .into(),
        ));
    }
    Ok((plus, minus))
}

fn convert_point(
    pt: [f64; 2],
    converters: &[Option<Converter>; 2],
    slot: usize,
    metric: NormalMetric,
) -> Result<[f64; 2]> {
    let x = match &converters[0] {
        Some(conv) => conv.convert(pt[0])?,
        None => pt[0],
    };
    let y = match &converters[1] {
        Some(conv) => conv.convert(pt[1])?,
        None => pt[1],
    };
    if !x.is_finite() || !y.is_finite() {
        return Err(Error::Data(
            format!(
                "line path normal_band: converted band endpoint is not finite at source slot {slot} under metric {metric}"
            )
            .into(),
        ));
    }
    Ok([x, y])
}

fn segment_intersection(
    p0: [f64; 2],
    p1: [f64; 2],
    q0: [f64; 2],
    q1: [f64; 2],
) -> Option<[f64; 2]> {
    let seg_a = [p1[0] - p0[0], p1[1] - p0[1]];
    let seg_b = [q1[0] - q0[0], q1[1] - q0[1]];
    let denom = seg_a[0] * seg_b[1] - seg_a[1] * seg_b[0];
    if denom == 0.0 || !denom.is_finite() {
        return None;
    }
    let diff = [q0[0] - p0[0], q0[1] - p0[1]];
    let param_a = (diff[0] * seg_b[1] - diff[1] * seg_b[0]) / denom;
    let param_b = (diff[0] * seg_a[1] - diff[1] * seg_a[0]) / denom;
    if param_a > 0.0 && param_a < 1.0 && param_b > 0.0 && param_b < 1.0 {
        Some([p0[0] + param_a * seg_a[0], p0[1] + param_a * seg_a[1]])
    } else {
        None
    }
}

/// Decompose a quad `[a, b, c, d]` into one simple quad or two simple triangles
/// if opposite edges strictly cross (bowtie fold at a sharp bend).
fn simple_faces(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Vec<Vec<[f64; 2]>> {
    if let Some(q) = segment_intersection(a, b, c, d) {
        return vec![vec![a, q, d], vec![q, b, c]];
    }
    if let Some(q) = segment_intersection(b, c, d, a) {
        return vec![vec![a, b, q], vec![q, c, d]];
    }
    vec![vec![a, b, c, d]]
}

pub(super) type GroupSpans = (Vec<NormalBandSpan>, Option<[(f64, f64); 2]>);

/// Compute normal-band polygons and display-unit range extents for a single [`LineGroup`].
#[expect(
    clippy::too_many_lines,
    reason = "single pass validates slots, resolves tangents/normals, converts once, and builds simple band spans"
)]
pub(super) fn compute_group_spans(
    chart: &PlotDescription,
    band: &NormalBandInput,
    group: &LineGroup,
    converters: &[Option<Converter>; 2],
    x_unit: Option<&Unit>,
    y_unit: Option<&Unit>,
) -> Result<GroupSpans> {
    let metric = band.metric;
    let plan = MetricPlan::resolve(metric, x_unit, y_unit, band.error.get_unit())?;
    let allow_gaps = chart.gaps != GapPolicy::FamilyDefault;
    let nonlinear = converters[0].as_ref().is_some_and(|c| !c.is_affine())
        || converters[1].as_ref().is_some_and(|c| !c.is_affine());

    let mut spans = Vec::new();
    let mut range_x: Option<(f64, f64)> = None;
    let mut range_y: Option<(f64, f64)> = None;
    let mut include = |pt: [f64; 2]| {
        range_x = Some(match range_x {
            Some((lo, hi)) => (lo.min(pt[0]), hi.max(pt[0])),
            None => (pt[0], pt[0]),
        });
        range_y = Some(match range_y {
            Some((lo, hi)) => (lo.min(pt[1]), hi.max(pt[1])),
            None => (pt[1], pt[1]),
        });
    };

    for raw_run in group.runs() {
        // Split run further if normal_error has a null gap under an explicit GapPolicy.
        let mut sub_run: Vec<(&LinePoint, f64)> = Vec::new();
        let mut sub_runs: Vec<Vec<(&LinePoint, f64)>> = Vec::new();
        for point in raw_run {
            crate::operation::check()?;
            let slot = point.alpha.slot;
            let Some(err_raw) = read_error_slot(&band.error, slot, allow_gaps, metric)? else {
                if !sub_run.is_empty() {
                    sub_runs.push(std::mem::take(&mut sub_run));
                }
                continue;
            };
            let em = plan.error_to_metric(err_raw, slot, metric)?;
            if let Some(normals) = &band.normals {
                // Validate supplied normals even on singleton runs.
                let _ = read_supplied_normal(normals, slot, metric)?;
            }
            sub_run.push((point, em));
        }
        if !sub_run.is_empty() {
            sub_runs.push(sub_run);
        }

        for run in sub_runs {
            let m = run.len();
            if m < 2 {
                continue;
            }
            let mut src_plus: Vec<[f64; 2]> = Vec::with_capacity(m);
            let mut src_minus: Vec<[f64; 2]> = Vec::with_capacity(m);
            let mut disp_plus: Vec<[f64; 2]> = Vec::with_capacity(m);
            let mut disp_minus: Vec<[f64; 2]> = Vec::with_capacity(m);

            for i in 0..m {
                crate::operation::check()?;
                let (pt, em) = run[i];
                let slot = pt.alpha.slot;
                let rx = pt.source_x.unwrap_or(pt.x);
                let ry = pt.source_y.unwrap_or(pt.y);

                let (nx, ny) = if let Some(normals) = &band.normals {
                    read_supplied_normal(normals, slot, metric)?
                } else {
                    let (p0, p1) = if i == 0 {
                        (run[0].0, run[1].0)
                    } else if i + 1 == m {
                        (run[m - 2].0, run[m - 1].0)
                    } else {
                        (run[i - 1].0, run[i + 1].0)
                    };
                    let dx = p1.source_x.unwrap_or(p1.x) - p0.source_x.unwrap_or(p0.x);
                    let dy = p1.source_y.unwrap_or(p1.y) - p0.source_y.unwrap_or(p0.y);
                    let (tx, ty) = plan.tangent_to_metric(dx, dy, slot, metric)?;
                    let t_norm = tx.hypot(ty);
                    if !t_norm.is_finite() || t_norm == 0.0 {
                        return Err(Error::Data(
                            format!(
                                "line path normal_band: zero or non-finite tangent at source slot {slot} under metric {metric}; supply explicit normals(...) or remove coincident points"
                            )
                            .into(),
                        ));
                    }
                    (-ty / t_norm, tx / t_norm)
                };

                let (x_offset, y_offset) = plan.offset_to_source(em, nx, ny, slot, metric)?;
                let (xp, xm) = add_offset_checked(rx, x_offset, "x", slot, metric)?;
                let (yp, ym) = add_offset_checked(ry, y_offset, "y", slot, metric)?;
                let sp = [xp, yp];
                let sm = [xm, ym];
                let dp = convert_point(sp, converters, slot, metric)?;
                let dm = convert_point(sm, converters, slot, metric)?;
                include(dp);
                include(dm);
                src_plus.push(sp);
                src_minus.push(sm);
                disp_plus.push(dp);
                disp_minus.push(dm);
            }

            reserve_source(&mut spans, m - 1)?;
            for i in 0..(m - 1) {
                let parent_slots = [run[i].0.alpha.slot, run[i + 1].0.alpha.slot];
                if nonlinear {
                    for face in
                        simple_faces(src_plus[i], src_plus[i + 1], src_minus[i + 1], src_minus[i])
                    {
                        let disp_face = collect_source(
                            face.iter()
                                .copied()
                                .map(|pt| convert_point(pt, converters, parent_slots[0], metric)),
                        )?;
                        push_source(
                            &mut spans,
                            NormalBandSpan {
                                display_face: disp_face,
                                source_face: Some(face),
                                parent_slots,
                            },
                        )?;
                    }
                } else {
                    for face in simple_faces(
                        disp_plus[i],
                        disp_plus[i + 1],
                        disp_minus[i + 1],
                        disp_minus[i],
                    ) {
                        push_source(
                            &mut spans,
                            NormalBandSpan {
                                display_face: face,
                                source_face: None,
                                parent_slots,
                            },
                        )?;
                    }
                }
            }
        }
    }

    let range = match (range_x, range_y) {
        (Some(rx), Some(ry)) => Some([rx, ry]),
        _ => None,
    };
    Ok((spans, range))
}

fn project_face(
    face: &[[f64; 2]],
    projection: &Projection,
    chart: &PlotDescription,
    converters: &[Option<Converter>; 2],
    in_source_space: bool,
) -> Result<Vec<Point2D>> {
    let conv_x = in_source_space.then_some(converters[0].as_ref()).flatten();
    let conv_y = in_source_space.then_some(converters[1].as_ref()).flatten();
    let project = |[x, y]: [f64; 2]| -> Result<Point2D> {
        let x = conv_x.map_or(Ok(x), |c| c.convert(x))?;
        let y = conv_y.map_or(Ok(y), |c| c.convert(y))?;
        let (sx, sy) = projection.try_project(x, y)?;
        Ok(Point2D::new(sx, sy))
    };
    let nonlinear = projection.has_custom_coordinates()
        || chart.x_axis_spec().scale.is_nonlinear()
        || chart.y_axis_spec().scale.is_nonlinear()
        || conv_x.is_some()
        || conv_y.is_some();
    if !nonlinear {
        return collect_source(face.iter().copied().map(project));
    }
    let mut out = Vec::new();
    let mut a = *face.last().expect("nonempty face");
    let mut pa = project(a)?;
    for &b in face {
        let pb = project(b)?;
        let mut pending = vec![(a, pa, b, pb, 0_u8)];
        while let Some((u, start, v, end, depth)) = pending.pop() {
            let mid = [u[0].midpoint(v[0]), u[1].midpoint(v[1])];
            let center = project(mid)?;
            let error =
                (center.x - start.x.midpoint(end.x)).hypot(center.y - start.y.midpoint(end.y));
            if depth < 12 && (depth < 1 || error > 0.25) {
                pending.push((mid, center, v, end, depth + 1));
                pending.push((u, start, mid, center, depth + 1));
            } else {
                push_source(&mut out, end)?;
            }
        }
        a = b;
        pa = pb;
    }
    Ok(out)
}

fn collect_role_values(
    source: &PlotDescription,
    layer: &crate::elements::ElementRef,
) -> Vec<DataValue> {
    let originals = source.primary_layer_data(&layer.declaration());
    let mut roles = Vec::new();
    for role in [
        DataRole::X,
        DataRole::Y,
        DataRole::NormalError,
        DataRole::Normals,
        DataRole::Group,
        DataRole::Hue,
    ] {
        if let Ok(value) = crate::data::select_value(&originals, role.into()) {
            roles.push(value);
        }
    }
    roles
}

/// Project and clip all normal-band spans for one [`LineGroup`] across viewport
/// limits and dual-axis breaks, emitting [`LineMark::Ribbon`] marks with full
/// member keys and source rows.
pub(super) fn project_group_spans(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    layout: &Layout,
    group: &LineGroup,
    converters: &[Option<Converter>; 2],
    style: &FillStyle,
    marks: &mut Vec<LineMark>,
) -> Result<()> {
    if group.normal_band_spans.is_empty() {
        return Ok(());
    }
    let projection = &layout.projection;
    let phys_ranges =
        context.assignment.local.ranges().ok_or_else(|| {
            Error::Render("line path normal_band requires coordinate axes".into())
        })?;
    let x_extent = (
        phys_ranges[0].0.min(phys_ranges[0].1),
        phys_ranges[0].0.max(phys_ranges[0].1),
    );
    let y_extent = (
        phys_ranges[1].0.min(phys_ranges[1].1),
        phys_ranges[1].0.max(phys_ranges[1].1),
    );
    let x_segs =
        crate::coordinates::FloatingAxis::sample_varying_segments(x_extent, projection.x_breaks());
    let y_segs =
        crate::coordinates::FloatingAxis::sample_varying_segments(y_extent, projection.y_breaks());
    let source_rows = chart.source_row_map();
    let layer = crate::orchestrator::science::primary(
        context.registered,
        &context.registered.scope.panel_path(),
    )?;
    let role_values = collect_role_values(context.registered.source, &layer);
    let role_refs: Vec<&DataValue> = role_values.iter().collect();

    for span in &group.normal_band_spans {
        crate::operation::check()?;
        let explicit_ids = source_rows
            .map(|ids| -> Result<[usize; 2]> {
                Ok([
                    ids.get(span.parent_slots[0]).ok_or_else(|| {
                        Error::Render("normal_band span endpoint outside source rows".into())
                    })?,
                    ids.get(span.parent_slots[1]).ok_or_else(|| {
                        Error::Render("normal_band span endpoint outside source rows".into())
                    })?,
                ])
            })
            .transpose()?;
        let seg_keys = explicit_ids.unwrap_or_else(|| {
            [
                chart.observation_slot(span.parent_slots[0]),
                chart.observation_slot(span.parent_slots[1]),
            ]
        });
        let mut member_key = crate::elements::MemberKey::segment(seg_keys[0], seg_keys[1])?;
        if let Some(group_key) = &group.key {
            member_key = member_key.group(group_key.clone());
        }
        let members = if role_refs.is_empty() {
            None
        } else {
            Some(Arc::new(SourceMembers::from_slots(
                &role_refs,
                span.parent_slots,
            )?))
        };
        let member_rows = explicit_ids
            .map(|ids| Ok::<_, Error>(Arc::new(SourceRows::new(ids)?)))
            .transpose()?;

        let base_face = span.display_face.as_slice();
        for &(x_min, x_max) in &x_segs {
            let x_clipped = clip(&clip(base_face, 0, x_min, true), 0, x_max, false);
            if !has_nonzero_area(&x_clipped)? {
                continue;
            }
            for &(y_min, y_max) in &y_segs {
                let face = clip(&clip(&x_clipped, 1, y_min, true), 1, y_max, false);
                if !has_nonzero_area(&face)? {
                    continue;
                }
                let polygon = project_face(&face, projection, chart, converters, false)?;
                push_source(
                    marks,
                    LineMark::Ribbon {
                        polygon,
                        style: style.clone(),
                        group_key: group.key.clone(),
                        member_key: Some(Box::new(member_key.clone())),
                        members: members.clone(),
                        member_rows: member_rows.clone(),
                    },
                )?;
            }
        }
    }
    Ok(())
}
