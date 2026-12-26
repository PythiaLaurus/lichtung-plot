//! Normal-direction error bands along source-ordered [`crate::kind::LinePath`] curves.
//!
//! Tangents and unit normals are evaluated in the declared metric in original source
//! coordinates before any display-unit conversion, axis reversal, or nonlinear projection.

use std::fmt;
use std::sync::Arc;

use super::{
    connection_piece, ConnectionCoordinate, ConnectionPoint, LineGroup, LineMark, Projected,
};
use crate::builder::PlotDescription;
use crate::data::source::{collect_source, push_source, reserve_source};
use crate::data::{DataRole, DataValue, NdArray, SourceMembers, SourceRows};
use crate::input::NormalBandInput;
use crate::layout::{Layout, Projection};
use crate::numeric::binary::has_nonzero_area;
use crate::render::backend::{FillStyle, Point2D};
use crate::spec::PlotMeasureContext;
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

#[derive(Debug, Clone, Copy)]
pub(super) struct Endpoint {
    pub(super) source: [f64; 2],
    pub(super) display: [f64; 2],
}

/// Two directed edges in source order. Only an explicit template interpolates
/// the source endpoints; the default path joins projected vertices.
#[derive(Debug, Clone)]
pub(super) struct NormalBandSpan {
    pub(super) edges: [[Endpoint; 2]; 2],
    /// Parent table row slots `[start, end]` of the two source endpoints.
    parent_slots: [usize; 2],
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

/// Decide adjacency before building either the stroke or its offsets.
/// Even an omitted position must not conceal invalid supplied data.
pub(super) fn retained_position(
    band: &NormalBandInput,
    slot: usize,
    position: Option<(f64, f64)>,
    allow_gaps: bool,
) -> Result<Option<(f64, f64)>> {
    let distance = read_error_slot(&band.error, slot, allow_gaps, band.metric)?;
    if position.is_some() && distance.is_some() {
        return Ok(position);
    }
    if let Some(normals) = &band.normals {
        read_supplied_normal(normals, slot, band.metric)?;
    }
    Ok(None)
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
pub(super) fn compute_group_spans(
    band: &NormalBandInput,
    group: &LineGroup,
    converters: &[Option<Converter>; 2],
    x_unit: Option<&Unit>,
    y_unit: Option<&Unit>,
) -> Result<GroupSpans> {
    let metric = band.metric;
    let plan = MetricPlan::resolve(metric, x_unit, y_unit, band.error.get_unit())?;
    let mut spans = Vec::new();
    let mut range = [(f64::INFINITY, f64::NEG_INFINITY); 2];
    for run in group.runs() {
        reserve_source(&mut spans, run.len().saturating_sub(1))?;
        let mut previous: Option<[Endpoint; 2]> = None;
        for (i, pt) in run.iter().enumerate() {
            crate::operation::check()?;
            let slot = pt.alpha.slot;
            let supplied = band
                .normals
                .as_ref()
                .map(|n| read_supplied_normal(n, slot, metric))
                .transpose()?;
            if run.len() < 2 {
                continue;
            }
            let raw = band.error.get(slot).flatten().expect("retained error");
            let em = plan.error_to_metric(raw, slot, metric)?;
            let (nx, ny) = if let Some(normal) = supplied {
                normal
            } else {
                let p0 = &run[i.saturating_sub(1)];
                let p1 = &run[(i + 1).min(run.len() - 1)];
                let dx = p1.source_x.unwrap_or(p1.x) - p0.source_x.unwrap_or(p0.x);
                let dy = p1.source_y.unwrap_or(p1.y) - p0.source_y.unwrap_or(p0.y);
                let (tx, ty) = plan.tangent_to_metric(dx, dy, slot, metric)?;
                let t_norm = tx.hypot(ty);
                if !t_norm.is_finite() || t_norm == 0.0 {
                    return Err(Error::Data(format!(
                        "line path normal_band: zero or non-finite tangent at source slot {slot} under metric {metric}; supply explicit normals(...) or remove coincident points"
                    ).into()));
                }
                (-ty / t_norm, tx / t_norm)
            };
            let (dx, dy) = plan.offset_to_source(em, nx, ny, slot, metric)?;
            let (xp, xm) = add_offset_checked(pt.source_x.unwrap_or(pt.x), dx, "x", slot, metric)?;
            let (yp, ym) = add_offset_checked(pt.source_y.unwrap_or(pt.y), dy, "y", slot, metric)?;
            let endpoint = |source| -> Result<Endpoint> {
                let display = convert_point(source, converters, slot, metric).map_err(|e| {
                    e.with_prefix(&format!(
                        "normal_band source slot {slot} under metric {metric}"
                    ))
                })?;
                Ok(Endpoint { source, display })
            };
            let pair = [endpoint([xp, yp])?, endpoint([xm, ym])?];
            for (axis, (lo, hi)) in range.iter_mut().enumerate() {
                let [a, b] = pair.map(|p| p.display[axis]);
                let center = [pt.x, pt.y][axis];
                // Exact equality detects a representable source offset rounded
                // away by conversion, including opposite signed zeros.
                #[expect(clippy::float_cmp, reason = "detect exact endpoint collapse")]
                let collapsed = a == center || b == center || a == b;
                if [dx, dy][axis] != 0. && collapsed {
                    return Err(Error::Data(format!(
                        "line path normal_band: {} offset lost precision after unit conversion at source slot {slot} under metric {metric}", ["x","y"][axis]
                    ).into()));
                }
                *lo = lo.min(a).min(b);
                *hi = hi.max(a).max(b);
            }
            if let Some([plus, minus]) = previous {
                spans.push(NormalBandSpan {
                    edges: [[plus, pair[0]], [minus, pair[1]]],
                    parent_slots: [run[i - 1].alpha.slot, slot],
                });
            }
            previous = Some(pair);
        }
    }
    let extents = (!spans.is_empty()).then_some(range);
    Ok((spans, extents))
}

impl Endpoint {
    pub(super) fn coord<'a>(
        &self,
        axis: usize,
        converters: &'a [Option<Converter>; 2],
    ) -> ConnectionCoordinate<'a> {
        match &converters[axis] {
            Some(c) => {
                ConnectionCoordinate::converted_numeric(self.display[axis], self.source[axis], c)
            }
            None => ConnectionCoordinate::numeric(self.display[axis]),
        }
    }
}

impl NormalBandSpan {
    fn projected_faces(
        &self,
        chart: &PlotDescription,
        projection: &Projection,
        converters: &[Option<Converter>; 2],
    ) -> Result<Vec<Vec<[f64; 2]>>> {
        let breaks = !projection.x_breaks().is_empty() || !projection.y_breaks().is_empty();
        let template = chart.line_connection_spec();
        let mut face = Vec::new();
        for (side, edge) in self.edges.iter().enumerate() {
            let start = face.len();
            if let Some(template) = template {
                let [from, to] = edge
                    .map(|p| ConnectionPoint::new(p.coord(0, converters), p.coord(1, converters)));
                let samples = connection_piece(
                    template,
                    chart.payload.axis_order,
                    from,
                    to,
                    None,
                    &mut |x, y| Projected::primary(projection, x, y),
                )?;
                reserve_source(&mut face, samples.len())?;
                for sample in samples {
                    let (x, y) = if breaks { sample.data } else { sample.css };
                    face.push([x, y]);
                }
            } else {
                for p in edge {
                    push_source(&mut face, p.display)?;
                }
            }
            if side == 1 {
                face[start..].reverse();
            }
        }
        // The stroke cuts fitted edges at open strips in display units.
        // Viewport clipping, in contrast, must follow projection.
        let pieces = crate::coordinates::scale::split_polygon_by_breaks(
            face,
            projection.x_breaks(),
            projection.y_breaks(),
        )?;
        let mut output = Vec::new();
        for piece in pieces {
            let pixels = if template.is_some() && !breaks {
                piece
            } else if template.is_none() && projection.has_custom_coordinates() {
                custom_face(&piece, projection)?
            } else {
                collect_source(
                    piece
                        .into_iter()
                        .map(|[x, y]| projection.try_project(x, y).map(Into::into)),
                )?
            };
            let faces = match pixels.as_slice() {
                &[a, b, c, d] => simple_faces(a, b, c, d),
                _ => vec![pixels],
            };
            // LinePayload applies the panel clip to geometry, picking and paint.
            // An extra polygon cut here creates artificial near-coincident vertices
            // where a projected edge passes through a viewport corner.
            for polygon in faces {
                if has_nonzero_area(&polygon)? {
                    push_source(&mut output, polygon)?;
                }
            }
        }
        Ok(output)
    }
}

fn custom_face(face: &[[f64; 2]], projection: &Projection) -> Result<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    let mut a = *face.last().expect("nonempty face");
    for &b in face {
        crate::operation::check()?;
        let pieces = super::subdivide_custom_segment(a.into(), b.into(), &|x, y| {
            let (u, v) = projection.project(x, y);
            Point2D::new(u, v)
        });
        let [piece] = pieces.as_slice() else {
            return Err(Error::Data(
                "normal_band: discontinuous custom projection along boundary".into(),
            ));
        };
        if !piece.from_start || !piece.to_end {
            return Err(Error::Data(
                "normal_band: undefined custom projection along boundary".into(),
            ));
        }
        for point in piece.points.iter().skip(1) {
            push_source(&mut out, [point.x, point.y])?;
        }
        a = b;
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
    let source_rows = chart.source_row_map();
    let layer = crate::orchestrator::science::primary(
        context.registered,
        &context.registered.scope.panel_path(),
    )?;
    let role_values = collect_role_values(context.registered.source, &layer);
    let vectors = role_values
        .iter()
        .find(|v| v.info().role() == Some(DataRole::Normals));
    let role_refs: Vec<&DataValue> = role_values
        .iter()
        .filter(|v| v.info().role() != Some(DataRole::Normals))
        .collect();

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
        let members = if let Some(vectors) = vectors {
            Some(Arc::new(SourceMembers::from_vector_rows(
                &role_refs,
                vectors,
                span.parent_slots,
            )?))
        } else if role_refs.is_empty() {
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

        for face in span.projected_faces(chart, projection, converters)? {
            let polygon = collect_source(face.into_iter().map(|[x, y]| Ok(Point2D::new(x, y))))?;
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
    Ok(())
}
