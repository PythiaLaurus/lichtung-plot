//! Paired scatter in coordinate units, before panel projection.
use crate::elements::{
    primary_emit::{with_mark_tag, PrimaryMarkTag},
    ElementRole,
};
use crate::render::backend::{with_clip, Backend, FillStyle, LineStyle, Point2D, PointStyle};
use crate::{
    builder::PlotDescription,
    data::{source::push_source, DataRole, GroupKey, PlotData},
    input::PlotInput,
    units::{Converter, Unit},
    Error, Result,
};

mod model;
use model::{Contour, DataFit};
pub use model::{EllipseMethod, EllipseSpec};
pub(crate) use model::{EllipseMode, Policy};

/// How the scatter matrix was obtained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CovarianceEllipseMethod {
    /// Paired samples with the reliability weight correction.
    Sample,
    /// Caller-supplied center and matrix.
    Supplied,
}
impl CovarianceEllipseMethod {
    /// Stable scientific method name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sample => "sample",
            Self::Supplied => "supplied",
        }
    }
}

/// Principal axes and actual inputs of one group, in effective coordinate units.
#[derive(Debug, Clone)]
pub struct EllipseGeometry {
    domains: Vec<crate::data::DataDomainInfo>,
    members: Option<crate::data::SourceMembers>,
    /// Original grouping key.
    pub group: Option<GroupKey>,
    /// Center point.
    pub center: [f64; 2],
    /// Decreasing principal radii.
    pub semi_axes: [f64; 2],
    /// Unit direction of first principal axis.
    pub direction: [f64; 2],
    /// Count before removing zero mass, absent for supplied matrices.
    pub n: Option<usize>,
    /// Retained input slots.
    pub slots: Vec<usize>,
    /// Original source row addresses.
    pub rows: Vec<usize>,
    /// Effective pairs in retained order.
    pub pairs: Vec<[f64; 2]>,
    /// Actual retained weights when supplied.
    pub weights: Option<Vec<f64>>,
    /// Units of center coordinates.
    pub units: [Option<Unit>; 2],
}

/// Scatter or supplied covariance, scaled by a standard deviation multiple.
#[derive(Debug, Clone)]
pub struct CovarianceEllipseResult {
    geometry: EllipseGeometry,
    /// Covariance in axis units.
    pub covariance: Matrix,
    /// Coordinate difference product units xx, xy, yy.
    pub covariance_units: [Option<Unit>; 3],
    /// Standard deviation multiple.
    pub n_std: f64,
}
/// Statistical ellipse or metric circle for a single group.
#[derive(Debug, Clone)]
pub struct DataEllipseResult {
    geometry: EllipseGeometry,
    /// Actual scientific settings.
    pub spec: EllipseSpec,
    /// Effective scatter for t and norm; absent for euclid.
    pub shape: Option<Matrix>,
    /// Product units xx, xy and yy for a fitted matrix.
    pub shape_units: Option<[Option<Unit>; 3]>,
    /// Numerator and denominator degrees of freedom.
    pub df: Option<(usize, usize)>,
    /// Finite-sample multiplier.
    pub factor: Option<f64>,
    /// Completed robust iterations.
    pub iterations: Option<usize>,
    /// Actual convergence status, only for iterative methods.
    pub converged: Option<bool>,
    /// Radius unit for a measured Euclidean distance.
    pub radius_unit: Option<Unit>,
}
impl DataEllipseResult {
    /// Selected scientific method.
    pub const fn method(&self) -> EllipseMethod {
        self.spec.method()
    }
}
impl std::ops::Deref for DataEllipseResult {
    type Target = EllipseGeometry;
    fn deref(&self) -> &EllipseGeometry {
        &self.geometry
    }
}
impl std::ops::Deref for CovarianceEllipseResult {
    type Target = EllipseGeometry;
    fn deref(&self) -> &EllipseGeometry {
        &self.geometry
    }
}
#[derive(Debug)]
pub(crate) struct PreparedResult {
    pub(crate) geometry: EllipseGeometry,
    matrix: Option<Matrix>,
    products: [Option<Unit>; 3],
    model: Calibration,
}
#[derive(Debug)]
enum Calibration {
    Scatter(f64),
    Data(DataFit),
}
#[derive(Debug)]
pub(crate) struct PreparedEllipse {
    pub(crate) results: Vec<PreparedResult>,
    pub(crate) ranges: [Option<(f64, f64)>; 2],
}
impl PreparedEllipse {
    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.results.len() as u128
    }
}
fn invalid(msg: &str) -> Error {
    Error::Data(format!("ellipse: {msg}").into())
}

use crate::numeric::binary::{signed_ratio, units as dyadic};
use num_bigint::{BigInt, BigUint};

type Matrix = [[f64; 2]; 2];
type Axes = ([f64; 2], [f64; 2]);

// This ratio = 1-rho² is invariant under affine unit changes. Evaluate
// before rounding the moments: a rank-one sample must remain rank one.
fn relative_determinant(xx: &BigInt, xy: &BigInt, yy: &BigInt) -> Result<f64> {
    let product = xx * yy;
    let determinant = &product - xy * xy;
    if determinant < BigInt::ZERO {
        return Err(invalid("negative eigenvalue in covariance matrix"));
    }
    if determinant == BigInt::ZERO {
        return Ok(0.);
    }
    signed_ratio(determinant, product.into_parts().1)
}

#[derive(Clone, Copy)]
struct Shape {
    center: [f64; 2],
    matrix: Matrix,
    relative_det: f64,
}
impl Shape {
    #[allow(
        clippy::float_cmp,
        reason = "supplied covariance must be exactly symmetric"
    )]
    fn supplied(center: [f64; 2], matrix: Matrix) -> Result<Self> {
        let [[xx, xy], [yx, yy]] = matrix;
        if !matrix.as_flattened().iter().all(|v| v.is_finite()) || xx < 0. || yy < 0. || xy != yx {
            return Err(invalid(
                "expected a finite symmetric positive semidefinite covariance matrix",
            ));
        }
        Ok(Self {
            center,
            matrix,
            relative_det: relative_determinant(&dyadic(xx)?, &dyadic(xy)?, &dyadic(yy)?)?,
        })
    }
    fn principal(&self, k: f64) -> Result<Axes> {
        if !k.is_finite() || k <= 0. {
            return Err(invalid("n_std must be finite and positive"));
        }
        let [[xx, xy], [_, yy]] = self.matrix;
        let hi = xx.max(yy);
        let lo = xx.min(yy);
        if xy == 0. {
            return Ok((
                [k * hi.sqrt(), k * lo.sqrt()],
                if xx >= yy { [1., 0.] } else { [0., 1.] },
            ));
        }
        // Scaled Jacobi rotation. Recover the small eigenvalue as
        // determinant / large eigenvalue, without squaring a variance.
        let gap = (hi - lo) / hi;
        let off = xy / hi;
        let tangent = if gap == 0. {
            xy.signum()
        } else {
            2. * off / (gap + gap.hypot(2. * off))
        };
        let cosine = 1. / tangent.hypot(1.);
        let sine = tangent * cosine;
        let major = 1. + off * tangent;
        let minor = self.relative_det / major;
        Ok((
            [k * hi.sqrt() * major.sqrt(), k * lo.sqrt() * minor.sqrt()],
            if xx >= yy {
                [cosine, sine]
            } else {
                [sine, cosine]
            },
        ))
    }
}

#[derive(Default)]
struct Sample {
    pairs: Vec<[f64; 2]>,
    weights: Option<Vec<f64>>,
    slots: Vec<usize>,
    rows: Vec<usize>,
}

// An affine map acts on the finished moments. Keep the numerators until
// then: the displayed covariance can be representable even if the squared
// source coordinate would overflow or underflow binary64.
#[derive(Clone, Copy, Default)]
struct DisplayMaps<'a>([Option<&'a Converter>; 2]);

impl DisplayMaps<'_> {
    fn center(self, [x, y]: [BigInt; 2], denominator: &BigUint) -> Result<[f64; 2]> {
        let position = |axis: usize, value| match self.0[axis] {
            Some(map) => map.model_value(value, denominator, false),
            None => signed_ratio(value, denominator.clone()),
        };
        Ok([position(0, x)?, position(1, y)?])
    }

    fn covariance(self, [xx, xy, yy]: [BigInt; 3], denominator: BigUint) -> Result<Matrix> {
        let [x, y] = self.0;
        let xx = Converter::covariance(x, x, xx, denominator.clone())?;
        let xy = Converter::covariance(x, y, xy, denominator.clone())?;
        let yy = Converter::covariance(y, y, yy, denominator)?;
        Ok([[xx, xy], [xy, yy]])
    }

    fn point(self, mut pair: [f64; 2]) -> Result<[f64; 2]> {
        for (value, map) in pair.iter_mut().zip(self.0) {
            if let Some(map) = map {
                *value = map.convert(*value)?;
            }
        }
        Ok(pair)
    }
}

struct Moments {
    first: [BigInt; 2],
    mass: BigUint,
    second: [BigInt; 3],
    denominator: BigUint,
    relative_det: f64,
}

impl Moments {
    fn display(self, maps: DisplayMaps<'_>) -> Result<Shape> {
        Ok(Shape {
            center: maps.center(self.first, &self.mass)?,
            matrix: maps.covariance(self.second, self.denominator)?,
            relative_det: self.relative_det,
        })
    }
}

impl Sample {
    // Coordinates and weights are exact multiples of 2^-1074. Form
    // W sum(w xy) - sum(w x) sum(w y) in that integer basis. The
    // reliability denominator W²-sum(w²) also works for equal weights.
    fn moments(&self, group: Option<&GroupKey>) -> Result<Moments> {
        let [mut mass, mut squares, mut first_x, mut first_y, mut second_x, mut cross, mut second_y] =
            [const { BigInt::ZERO }; 7];
        for (i, &[x, y]) in self.pairs.iter().enumerate() {
            if i.is_multiple_of(256) {
                crate::operation::checkpoint()?;
            }
            let weight = self.weights.as_ref().map_or(1., |w| w[i]);
            if weight == 0. {
                continue;
            }
            let w = dyadic(weight)?;
            let x = dyadic(x)?;
            let y = dyadic(y)?;
            let wx = &w * &x;
            let wy = &w * &y;
            mass += &w;
            squares += &w * &w;
            second_x += &wx * &x;
            cross += &wx * &y;
            second_y += &wy * &y;
            first_x += wx;
            first_y += wy;
        }
        let denominator = &mass * &mass - squares;
        if denominator == BigInt::ZERO {
            return Err(invalid(&format!(
                "group {group:?}: need two positive-weight pairs"
            )));
        }
        let xx = &mass * second_x - &first_x * &first_x;
        let xy = &mass * cross - &first_x * &first_y;
        let yy = &mass * second_y - &first_y * &first_y;
        let relative_det = relative_determinant(&xx, &xy, &yy)?;
        Ok(Moments {
            first: [first_x, first_y],
            mass: mass.magnitude() << 1074_usize,
            second: [xx, xy, yy],
            denominator: denominator.magnitude() << 2148_usize,
            relative_det,
        })
    }
}

impl PreparedEllipse {
    fn append(
        &mut self,
        group: Option<GroupKey>,
        sample: Sample,
        contour: Contour,
        units: [Option<Unit>; 2],
    ) -> Result<()> {
        let (center, semi_axes, direction, radii, matrix, model) = match contour {
            Contour::Circle(center, [x, y], fit) => {
                let (axes, direction) = if x >= y {
                    ([x, y], [1., 0.])
                } else {
                    ([y, x], [0., 1.])
                };
                (
                    center,
                    axes,
                    direction,
                    [x, y],
                    None,
                    Calibration::Data(fit),
                )
            }
            Contour::Scatter(shape, k) | Contour::Fitted(shape, k, _) => {
                let (axes, direction) = shape.principal(k)?;
                let model = if let Contour::Fitted(_, _, fit) = contour {
                    Calibration::Data(fit)
                } else {
                    Calibration::Scatter(k)
                };
                (
                    shape.center,
                    axes,
                    direction,
                    [0, 1].map(|i| k * shape.matrix[i][i].sqrt()),
                    Some(shape.matrix),
                    model,
                )
            }
        };
        let mut delta = [None, None];
        for i in 0..2 {
            let radius = radii[i];
            let (low, high) = (center[i] - radius, center[i] + radius);
            if !low.is_finite() || !high.is_finite() || !semi_axes[i].is_finite() {
                return Err(invalid("non-finite ellipse extent"));
            }
            self.ranges[i] =
                Some(self.ranges[i].map_or((low, high), |(a, b)| (a.min(low), b.max(high))));
            delta[i] = units[i].as_ref().map(Unit::difference).transpose()?;
        }
        let product = |i: usize, j: usize| {
            delta[i]
                .as_ref()
                .zip(delta[j].as_ref())
                .map(|(x, y)| x.mul(y))
                .transpose()
        };
        push_source(
            &mut self.results,
            PreparedResult {
                model,
                matrix,
                geometry: EllipseGeometry {
                    domains: Vec::new(),
                    members: None,
                    group,
                    center,
                    semi_axes,
                    direction,
                    n: (!sample.rows.is_empty()).then_some(sample.rows.len()),
                    slots: sample.slots,
                    rows: sample.rows,
                    pairs: sample.pairs,
                    weights: sample.weights,
                    units,
                },
                products: [product(0, 0)?, product(0, 1)?, product(1, 1)?],
            },
        )
    }
}
fn paired_samples(
    data: PlotData<'_, '_>,
    x: &crate::NumericValues,
    y: &crate::NumericValues,
    weights: Option<&crate::NumericValues>,
    group: Option<&crate::CategoryValues>,
) -> Result<Vec<(Option<GroupKey>, Sample)>> {
    if x.len() != y.len()
        || weights.is_some_and(|w| w.len() != x.len())
        || group.is_some_and(|g| g.len() != x.len())
    {
        return Err(invalid("unaligned pairs, group or weights"));
    }
    let mut groups = Vec::<(Option<GroupKey>, Sample)>::new();
    let mut lookup = std::collections::HashMap::new();
    for row in 0..data.height() {
        if row.is_multiple_of(256) {
            crate::operation::checkpoint()?;
        }
        let slot = data.row_index(row);
        let id = data.source_row(row);
        let key = group
            .map(|g| {
                g.key_at(slot)
                    .map(GroupKey::single)
                    .ok_or_else(|| invalid("missing group"))
            })
            .transpose()?;
        lookup
            .try_reserve(1)
            .map_err(|e| Error::Render(format!("ellipse groups: {e}").into()))?;
        let idx = if let Some(&idx) = lookup.get(&key) {
            idx
        } else {
            lookup.insert(key.clone(), groups.len());
            crate::data::source::reserve_source(&mut groups, 1)?;
            groups.push((
                key,
                Sample {
                    weights: weights.map(|_| Vec::new()),
                    ..Sample::default()
                },
            ));
            groups.len() - 1
        };
        let sample = &mut groups[idx].1;
        let Some(w) = weights.map_or(Some(1.), |w| w.get(slot).flatten()) else {
            continue;
        };
        if !w.is_finite() || w < 0. {
            return Err(invalid(&format!("invalid weight at source row {id}")));
        }
        let Some((px, py)) = x.get(slot).flatten().zip(y.get(slot).flatten()) else {
            continue;
        };
        if !px.is_finite() || !py.is_finite() {
            continue;
        }
        push_source(&mut sample.pairs, [px, py])?;
        push_source(&mut sample.rows, id)?;
        push_source(&mut sample.slots, slot)?;
        if let Some(v) = &mut sample.weights {
            push_source(v, w)?;
        }
    }

    if groups.is_empty() && x.is_empty() {
        return Err(invalid("no paired observations"));
    }
    Ok(groups)
}
pub(crate) fn prepare(chart: &PlotDescription, data: PlotData<'_, '_>) -> Result<PreparedEllipse> {
    data.validate_row_source()?;
    let mut out = PreparedEllipse {
        results: Vec::new(),
        ranges: [None, None],
    };
    let axes = [chart.x_axis_spec(), chart.y_axis_spec()];
    let mut units = axes.map(|a| a.effective_unit().cloned());
    let maps = [chart.estimate_converter(0)?, chart.estimate_converter(1)?];
    if maps.iter().flatten().any(|map| !map.is_affine()) {
        return Err(invalid("ellipse coordinates require affine units"));
    }
    let maps = DisplayMaps(maps.each_ref().map(Option::as_ref));
    let group = chart.legend_group_values();
    match chart.input_ref() {
        PlotInput::SuppliedEllipse {
            center,
            covariance,
            n_std,
            weights,
        } => {
            if group.is_some() || weights.is_some() || chart.source_row_map().is_some() {
                return Err(invalid(
                    "supplied matrix has no sample rows, group or weights",
                ));
            }
            let mut supplied = Shape::supplied(*center, *covariance)?;
            if maps.0.iter().any(Option::is_some) {
                supplied.center = maps.point(*center)?;
                let [[xx, xy], [_, yy]] = *covariance;
                supplied.matrix = maps.covariance(
                    [dyadic(xx)?, dyadic(xy)?, dyadic(yy)?],
                    BigUint::from(1u8) << 1074_usize,
                )?;
            }
            out.append(
                None,
                Sample::default(),
                Contour::Scatter(supplied, *n_std),
                units,
            )?;
        }
        PlotInput::EllipseSamples {
            x,
            y,
            weights,
            mode,
        } => {
            for (unit, v) in units.iter_mut().zip([x, y]) {
                if unit.is_none() {
                    *unit = v.get_unit().cloned();
                }
            }
            let groups = paired_samples(data, x, y, weights.as_ref(), group)?;
            for (key, mut sample) in groups {
                let source = axes.map(|axis| axis.units.as_deref().and_then(|u| u.source.as_ref()));
                let contour = model::fit(&sample, key.as_ref(), mode, source, &units, maps)?;
                if maps.0.iter().any(Option::is_some) {
                    for (i, pair) in sample.pairs.iter_mut().enumerate() {
                        if i.is_multiple_of(256) {
                            crate::operation::checkpoint()?;
                        }
                        *pair = maps.point(*pair)?;
                    }
                }
                out.append(key, sample, contour, units.clone())?;
            }
        }
        _ => unreachable!(),
    }
    for (axis, range) in axes.into_iter().zip(out.ranges) {
        if let Some(bounds) = range {
            axis.scale.validate_observations(bounds)?;
        }
    }
    Ok(out)
}
#[derive(Debug, Clone)]
pub(crate) struct EllipsePayload {
    clip: crate::layout::PixelRect,
    items: Vec<(PrimaryMarkTag, Vec<Point2D>, Ink)>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}
#[derive(Debug, Clone)]
enum Ink {
    Point(PointStyle),
    Line(LineStyle),
    Face(FillStyle),
}
impl CovarianceEllipseResult {
    /// Distinguish supplied scatter from an estimate.
    pub fn method(&self) -> CovarianceEllipseMethod {
        if self.n.is_some() {
            CovarianceEllipseMethod::Sample
        } else {
            CovarianceEllipseMethod::Supplied
        }
    }
}
impl PreparedResult {
    pub(crate) fn capture(
        &self,
        chart: &PlotDescription,
        layer: &crate::elements::ElementRef,
    ) -> Result<crate::stats::ScientificResult> {
        use crate::{data::source::source_arc, stats::ScientificResult};
        let geometry = self
            .geometry
            .capture(chart, layer, self.matrix, &self.products)?;
        Ok(match &self.model {
            Calibration::Scatter(k) => {
                ScientificResult::CovarianceEllipse(source_arc(CovarianceEllipseResult {
                    geometry,
                    n_std: *k,
                    covariance: self.matrix.expect("scatter matrix"),
                    covariance_units: self.products.clone(),
                })?)
            }
            Calibration::Data(fit) => {
                ScientificResult::DataEllipse(source_arc(DataEllipseResult {
                    geometry,
                    spec: fit.spec.clone(),
                    shape: self.matrix,
                    shape_units: self.matrix.map(|_| self.products.clone()),
                    df: fit.df,
                    factor: fit.factor,
                    iterations: fit.iterations,
                    converged: fit.iterations.map(|_| true),
                    radius_unit: fit.radius_unit.clone(),
                })?)
            }
        })
    }
}
impl EllipseGeometry {
    /// Derived one-row domain of this actual group or supplied shape.
    pub fn domains(&self) -> &[crate::data::DataDomainInfo] {
        &self.domains
    }
    /// Source observations contributing to the fitted shape.
    pub fn members(&self) -> Option<&crate::data::SourceMembers> {
        self.members.as_ref()
    }
    fn capture(
        &self,
        chart: &PlotDescription,
        layer: &crate::elements::ElementRef,
        matrix: Option<Matrix>,
        products: &[Option<Unit>; 3],
    ) -> Result<Self> {
        use crate::data::{
            DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, SourceMembers,
        };
        let mut result = self.clone();
        if self.n.is_some() {
            let originals = chart.primary_layer_data(&layer.declaration());
            let columns: Vec<_> = [DataRole::X, DataRole::Y, DataRole::Weights, DataRole::Group]
                .into_iter()
                .filter_map(|role| crate::data::select_value(&originals, role.into()).ok())
                .collect();
            let refs: Vec<_> = columns.iter().collect();
            result.members = Some(SourceMembers::from_slots(
                &refs,
                self.slots.iter().copied(),
            )?);
        }
        let mut components = Vec::new();
        let mut fields = vec![
            ("center_x", self.center[0], self.units[0].as_ref()),
            ("center_y", self.center[1], self.units[1].as_ref()),
            ("semi_major", self.semi_axes[0], None),
            ("semi_minor", self.semi_axes[1], None),
        ];
        if let Some(matrix) = matrix {
            fields.extend([
                ("covariance_xx", matrix[0][0], products[0].as_ref()),
                ("covariance_xy", matrix[0][1], products[1].as_ref()),
                ("covariance_yy", matrix[1][1], products[2].as_ref()),
            ]);
        }
        for (label, value, unit) in fields {
            let mut v = crate::NumericValues::new(label, [value]);
            if let Some(unit) = unit {
                v = v.with_default_unit(unit);
            }
            push_source(
                &mut components,
                DataComponentInfo::scientific_with_members(
                    label,
                    &DataPayload::Numeric(v),
                    std::slice::from_ref(&result.members),
                )?,
            )?;
        }
        result.domains = vec![DataDomainInfo::bound(
            DataDomainRef::scientific(layer, self.group.as_ref()),
            1,
            None,
            components,
        )];
        Ok(result)
    }
    fn tag(&self, refs: &[&crate::data::DataValue], has_rows: bool) -> Result<PrimaryMarkTag> {
        use crate::coordinates::{DataCoordinate, DataPosition, NumericCoordinate};
        let mut tag = PrimaryMarkTag::role(ElementRole::Ellipse).with_group(self.group.clone());
        if let Some(group) = &self.group {
            tag = tag.with_member(crate::elements::MemberKey::aggregate(group.clone())?);
        }
        let coordinate = |i: usize| {
            DataCoordinate::numeric(NumericCoordinate(self.center[i], self.units[i].clone()))
        };
        tag.data_pos = Some(DataPosition::new(coordinate(0)?, coordinate(1)?));
        if self.n.is_some() {
            let members = crate::data::SourceMembers::from_slots(refs, self.slots.iter().copied())?;
            tag = tag.with_source_members(crate::data::source::source_arc(members)?);
            if has_rows {
                tag.member_rows = Some(crate::data::source::source_arc(
                    crate::data::SourceRows::new(self.rows.iter().copied())?,
                )?);
            }
        }
        Ok(tag)
    }
    #[allow(
        clippy::many_single_char_names,
        reason = "standard two-axis rotation notation"
    )]
    fn geometry(
        &self,
        projection: &crate::layout::Projection,
        chart: &PlotDescription,
        request: &crate::theme::ResolvedTheme,
        rgb: (u8, u8, u8),
    ) -> Result<Vec<(Vec<Point2D>, Ink)>> {
        use crate::plots::connection::{clipped_edges, parametric_path};
        let [a, b] = self.semi_axes;
        let mut out = Vec::new();
        if a == 0. {
            let [x, y] = self.center;
            if let Some(point) = parametric_path(projection, |_| Ok((x, y)), 1)?[0].visible {
                push_source(
                    &mut out,
                    (
                        vec![Point2D::new(point.0, point.1)],
                        Ink::Point(chart.point_style(request, rgb, 2)),
                    ),
                )?;
            }
            return Ok(out);
        }
        // Keep both adaptive samples and polygon vertices in the same frame.
        // Break clipping and nonlinear maps still require absolute coordinates.
        let local = projection.linear_offsets(self.center);
        let (projection, [x, y]) = match &local {
            Some(offsets) => (offsets, [0., 0.]),
            None => (projection, self.center),
        };
        let [c, s] = self.direction;
        let line = b == 0.;
        let path = parametric_path(
            projection,
            |t| {
                let (v, u) = if line {
                    (0., 2. * t - 1.)
                } else if t >= 1. {
                    (0., 1.)
                } else {
                    (std::f64::consts::TAU * t).sin_cos()
                };
                Ok((x + a * c * u - b * s * v, y + a * s * u + b * c * v))
            },
            if line { 1 } else { 8 },
        )?;
        let breaks = !projection.x_breaks().is_empty() || !projection.y_breaks().is_empty();
        let color = crate::Color::rgb(rgb.0, rgb.1, rgb.2);
        if !line {
            let face =
                crate::data::source::collect_source(path.iter().map(|p| Ok([p.data.0, p.data.1])))?;
            let pieces = crate::coordinates::scale::split_polygon_by_breaks(
                face,
                projection.x_breaks(),
                projection.y_breaks(),
            )?;
            for piece in pieces {
                let points =
                    crate::data::source::collect_source(piece.into_iter().map(|[px, py]| {
                        let (px, py) = projection.try_project(px, py)?;
                        Ok(Point2D::new(px, py))
                    }))?;
                let fill = if breaks {
                    FillStyle::new(color.alpha(0.18)?, crate::Color::TRANSPARENT, 0.)
                } else {
                    FillStyle::new(color.alpha(0.18)?, color, 1.5)
                };
                push_source(&mut out, (points, Ink::Face(fill)))?;
            }
        }
        if line || breaks {
            let style = crate::plots::ticks::base_line_style(request, Some(rgb));
            clipped_edges(
                &path,
                projection,
                std::convert::identity,
                |(x, y)| projection.try_project(x, y),
                &mut false,
                |p, q, connected| {
                    if !connected {
                        push_source(
                            &mut out,
                            (vec![Point2D::new(p.0, p.1)], Ink::Line(style.clone())),
                        )?;
                    }
                    push_source(
                        &mut out.last_mut().expect("visible edge").0,
                        Point2D::new(q.0, q.1),
                    )
                },
            )?;
        }
        Ok(out)
    }
}
impl EllipsePayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        with_clip(backend, self.clip, |b| {
            for (tag, points, ink) in &self.items {
                with_mark_tag(b, tag, |b| match ink {
                    Ink::Point(s) => b.draw_scatter(points, s),
                    Ink::Line(s) => b.draw_line(points, s),
                    Ink::Face(s) => b.draw_polygon(points, s),
                })?;
            }
            Ok(())
        })
    }
}
use crate::{layout::interior::MeasuredCoordinateMarks, spec::PlotMeasureContext};
pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> std::result::Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    use crate::layout::interior::{
        automatic_absolute_ink_expansions, MarkPayload, SelectedMarkPlan,
    };
    use crate::orchestrator::registration::FamilyRef;
    let reg = context.registered;
    let (FamilyRef::CovarianceEllipse(prepared) | FamilyRef::DataEllipse(prepared)) =
        reg.family.as_ref()
    else {
        return Err(
            Error::Render("ellipse measurement requires root-prepared marks".into()).into(),
        );
    };

    let projection = &layout.projection;
    let clip = projection.panel_box();
    let mut items = Vec::new();
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let mut full = crate::render::geometry::GeometrySnapshot::new();
    if chart.primary_present_spec() && chart.primary_visible_spec() {
        let layer = crate::orchestrator::science::primary(reg, &reg.scope.panel_path())?;
        let originals = reg.source.primary_layer_data(&layer.declaration());
        let columns: Vec<_> = [DataRole::X, DataRole::Y, DataRole::Weights, DataRole::Group]
            .into_iter()
            .filter_map(|role| crate::data::select_value(&originals, role.into()).ok())
            .collect();
        let refs: Vec<_> = columns.iter().collect();
        let accents = crate::theme::AccentColors::resolve(
            request.marks.get_accents(),
            prepared.results.len().max(1),
        )?;
        for (idx, r) in prepared.results.iter().enumerate() {
            crate::operation::check()?;
            let rgb = accents.color(idx)?;
            let r = &r.geometry;
            let tag = r.tag(&refs, chart.source_row_map().is_some())?;
            for (points, ink) in r.geometry(projection, chart, request, rgb)? {
                for (snapshot, clipping) in [(&mut geometry, Some(clip)), (&mut full, None)] {
                    match &ink {
                        Ink::Point(style) => {
                            snapshot.scatter_with_clip(&points, style, clipping)?;
                        }
                        Ink::Line(style) => snapshot.line(&points, style, clipping)?,
                        Ink::Face(style) => snapshot.polygon(&points, style, clipping)?,
                    }
                }
                push_source(&mut items, (tag.clone(), points, ink))?;
            }
        }
    }
    let domain_expansions = if let Some(ink) = full
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let expand = [
            reg.raw_windows()[0].is_none() && reg.axes.groups(0).is_none(),
            reg.raw_windows()[1].is_none() && reg.axes.groups(1).is_none(),
        ];
        automatic_absolute_ink_expansions(
            [0, 1].map(|i| {
                prepared.ranges[i].unwrap_or([projection.x_range(), projection.y_range()][i])
            }),
            projection,
            ink,
            expand,
            context.fit_scope(),
        )?
    } else {
        [None, None]
    };

    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(SelectedMarkPlan {
            payload: MarkPayload::Ellipse(EllipsePayload {
                clip,

                items,
                domain_expansions,
            }),
            geometry,
        })?,
    ))
}
