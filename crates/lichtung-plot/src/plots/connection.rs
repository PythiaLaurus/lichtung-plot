//! Dual-axis connection templates and shared scientific-space geometry.

use crate::{builder::AxisOrder, Error, Result};

const LINEAR_COLUMNS: &[[f64; 2]] = &[[0.0, 0.0], [1.0, 1.0]];
const HV_COLUMNS: &[[f64; 2]] = &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
const VH_COLUMNS: &[[f64; 2]] = &[[0.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
const MID_COLUMNS: &[[f64; 2]] = &[[0.0, 0.0], [0.5, 0.0], [0.5, 1.0], [1.0, 1.0]];

/// Geometry tolerance used while sampling a template in projected CSS pixels.
pub(crate) const CONNECTION_TOLERANCE_PX: f64 = 0.15;
const MAX_CONNECTION_DEPTH: u8 = 12;
const MAX_CONNECTION_VERTICES: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NamedConnection {
    Linear,
    Hv,
    Vh,
    Mid,
    Smoothstep,
}

impl NamedConnection {
    const fn name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Hv => "hv",
            Self::Vh => "vh",
            Self::Mid => "mid",
            Self::Smoothstep => "smoothstep",
        }
    }

    const fn columns(self) -> Option<&'static [[f64; 2]]> {
        match self {
            Self::Linear => Some(LINEAR_COLUMNS),
            Self::Hv => Some(HV_COLUMNS),
            Self::Vh => Some(VH_COLUMNS),
            Self::Mid => Some(MID_COLUMNS),
            Self::Smoothstep => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum ConnectionKind {
    Named(NamedConnection),
    Columns(Vec<[f64; 2]>),
}

/// A finite two-axis connection template for adjacent line endpoints.
///
/// Applying a template to adjacent valid endpoints `P` and `Q` evaluates each
/// coefficient pair `(u, v)` in the original scientific coordinate space as
/// `(Px + u(Qx - Px), Py + v(Qy - Py))`. The built-in `linear`, `hv`, `vh`,
/// `mid` and `smoothstep` templates are constructed with their same-named
/// factories. An explicit finite two-column template is accepted by
/// [`ConnectionTemplate::new`].
///
/// Default straight connection is retained when no template is declared. A
/// template does not create observations, rows or source keys; it is a finite
/// geometric interpolation declaration. Explicit templates are not silently
/// replaced by `linear` when invalid.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectionTemplate {
    kind: ConnectionKind,
}

impl std::str::FromStr for ConnectionTemplate {
    type Err = Error;

    fn from_str(name: &str) -> Result<Self> {
        match name {
            "linear" => Ok(Self::linear()),
            "hv" => Ok(Self::hv()),
            "vh" => Ok(Self::vh()),
            "mid" => Ok(Self::mid()),
            "smoothstep" => Ok(Self::smoothstep()),
            _ => Err(Error::Data(format!(
                "unknown connection template {name:?}; expected linear, hv, vh, mid, smoothstep or explicit [[u, v], ...]"
            ).into())),
        }
    }
}

impl ConnectionTemplate {
    /// Straight interpolation between adjacent endpoints.
    #[must_use]
    pub const fn linear() -> Self {
        Self {
            kind: ConnectionKind::Named(NamedConnection::Linear),
        }
    }

    /// Horizontal then vertical step between adjacent endpoints.
    #[must_use]
    pub const fn hv() -> Self {
        Self {
            kind: ConnectionKind::Named(NamedConnection::Hv),
        }
    }

    /// Vertical then horizontal step between adjacent endpoints.
    #[must_use]
    pub const fn vh() -> Self {
        Self {
            kind: ConnectionKind::Named(NamedConnection::Vh),
        }
    }

    /// Half-step horizontal, vertical, then horizontal between adjacent endpoints.
    #[must_use]
    pub const fn mid() -> Self {
        Self {
            kind: ConnectionKind::Named(NamedConnection::Mid),
        }
    }

    /// Continuous monotone `u in [0, 1]`, `v = 3u^2 - 2u^3` connection.
    ///
    /// The curve is sampled adaptively against its actual projected CSS
    /// curvature, includes exact `u = 0` and `u = 1` endpoints and never
    /// overshoots the endpoint interval in data space.
    #[must_use]
    pub const fn smoothstep() -> Self {
        Self {
            kind: ConnectionKind::Named(NamedConnection::Smoothstep),
        }
    }

    /// Validate and store an explicit finite two-column `(u, v)` template.
    ///
    /// Rows are evaluated in declaration order between adjacent valid endpoint
    /// pairs. The connection start and end endpoints are always retained. A
    /// non-finite coefficient reports its row and axis.
    pub fn new(columns: impl IntoIterator<Item = [f64; 2]>) -> Result<Self> {
        let rows = columns.into_iter().enumerate().map(|(row, pair)| {
            for (axis, value) in ["x", "y"].into_iter().zip(pair) {
                if !value.is_finite() {
                    return Err(Error::Data(format!(
                        "connection template row {row}, {axis}-axis: expected a finite coefficient; got {value}"
                    ).into()));
                }
            }
            Ok(pair)
        });
        let columns = crate::data::source::collect_source(rows)?;
        if columns.is_empty() {
            return Err(Error::Data(
                "connection template requires at least one [u, v] coefficient row".into(),
            ));
        }
        Ok(Self {
            kind: ConnectionKind::Columns(columns),
        })
    }

    /// Canonical named template spelling, or `None` for an explicit template.
    #[must_use]
    pub const fn name(&self) -> Option<&'static str> {
        match &self.kind {
            ConnectionKind::Named(named) => Some(named.name()),
            ConnectionKind::Columns(_) => None,
        }
    }

    /// Explicit finite coefficients, or `None` for continuous `smoothstep`.
    ///
    /// Built-in `linear`, `hv`, `vh` and `mid` templates expose the same
    /// finite table applied by their factories.
    #[must_use]
    pub fn columns(&self) -> Option<&[[f64; 2]]> {
        match &self.kind {
            ConnectionKind::Named(named) => named.columns(),
            ConnectionKind::Columns(columns) => Some(columns),
        }
    }
}

/// Only extrema beyond the original endpoints can change a trained axis.
/// Retain the caller's template rows for diagnostics before automatic limits.
pub(crate) struct Extrapolation {
    axis: &'static str,
    ends: [Option<(usize, f64)>; 2],
}

impl ConnectionTemplate {
    pub(crate) fn extrapolation(
        &self,
        order: AxisOrder,
        side: usize,
    ) -> Result<Option<Extrapolation>> {
        let ConnectionKind::Columns(rows) = &self.kind else {
            return Ok(None);
        };
        let mut ends: [Option<(usize, f64)>; 2] = [None; 2];
        for (row, pair) in rows.iter().enumerate() {
            crate::operation::check()?;
            let value = order.pair(*pair)[side];
            if value < 0. && ends[0].is_none_or(|(_, lo)| value < lo) {
                ends[0] = Some((row, value));
            } else if value > 1. && ends[1].is_none_or(|(_, hi)| value > hi) {
                ends[1] = Some((row, value));
            }
        }
        Ok((ends != [None; 2]).then_some(Extrapolation {
            axis: ["x", "y"][side],
            ends,
        }))
    }
}

impl Extrapolation {
    pub(crate) fn include(
        &self,
        from: ConnectionCoordinate<'_>,
        to: ConnectionCoordinate<'_>,
        scale: Option<&crate::coordinates::AxisScale>,
        mut include: impl FnMut(f64),
    ) -> Result<()> {
        crate::operation::check()?;
        for (row, fraction) in self.ends.into_iter().flatten() {
            let value = from
                .interpolate(to, fraction, self.axis)
                .map_err(|error| error.with_prefix(&format!("connection template row {row}")))?;
            if let Some(scale) = scale {
                scale.evaluate_projection_value(value).map_err(|error| {
                    error.with_prefix(&format!(
                        "connection template row {row}, {}-axis",
                        self.axis
                    ))
                })?;
            }
            include(value);
        }
        Ok(())
    }
}

/// One original-axis coordinate used by the shared connection kernel.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ConnectionCoordinate<'a> {
    Numeric(f64),
    /// Numeric coordinate converted from a distinct source unit. Interior
    /// fractions interpolate in the original source coordinate and convert to
    /// the displayed coordinate, preserving scientific midpoints under
    /// decreasing or nonlinear unit conversions.
    ConvertedNumeric {
        display: f64,
        source: f64,
        converter: &'a crate::units::Converter,
    },
    Temporal {
        display: f64,
        exact: i128,
        divisor: u128,
    },
    /// A categorical axis is a display slot path, never a time or numeric measure.
    Categorical(f64),
}

impl<'a> ConnectionCoordinate<'a> {
    pub(crate) const fn numeric(value: f64) -> Self {
        Self::Numeric(value)
    }

    pub(crate) const fn converted_numeric(
        display: f64,
        source: f64,
        converter: &'a crate::units::Converter,
    ) -> Self {
        Self::ConvertedNumeric {
            display,
            source,
            converter,
        }
    }

    pub(crate) const fn categorical(value: f64) -> Self {
        Self::Categorical(value)
    }

    pub(crate) const fn temporal(display: f64, exact: i128, divisor: u128) -> Self {
        Self::Temporal {
            display,
            exact,
            divisor,
        }
    }

    pub(crate) const fn display(self) -> f64 {
        match self {
            Self::Numeric(value) | Self::Categorical(value) => value,
            Self::ConvertedNumeric { display, .. } | Self::Temporal { display, .. } => display,
        }
    }

    #[expect(
        clippy::float_cmp,
        reason = "exact endpoint coefficients and temporal/display endpoint identity are compared literally"
    )]
    pub(crate) fn interpolate(self, other: Self, fraction: f64, axis: &str) -> Result<f64> {
        if fraction == 0.0 {
            return Ok(self.display());
        }
        if fraction == 1.0 {
            return Ok(other.display());
        }
        let value = match (self, other) {
            (
                Self::ConvertedNumeric {
                    source: first,
                    converter,
                    ..
                },
                Self::ConvertedNumeric { source: second, .. },
            ) => {
                let raw = if first == second {
                    first
                } else {
                    crate::numeric::binary::linear_combination(first, second, fraction)
                        .map_err(|e| e.with_prefix(&format!("connection {axis}-axis")))?
                };
                converter
                    .convert(raw)
                    .map_err(|e| e.with_prefix(&format!("connection {axis}-axis")))?
            }
            (Self::ConvertedNumeric { .. }, _) | (_, Self::ConvertedNumeric { .. }) => {
                return Err(Error::Data(
                    format!(
                        "connection: {axis}-axis cannot interpolate between converted and unconverted coordinates"
                    )
                    .into(),
                ));
            }
            (
                Self::Temporal {
                    display: first,
                    exact: first_exact,
                    divisor: first_divisor,
                },
                Self::Temporal {
                    display: second,
                    exact: second_exact,
                    divisor: second_divisor,
                },
            ) => interpolate_temporal(
                (first, first_exact, first_divisor),
                (second, second_exact, second_divisor),
                fraction,
                axis,
            )?,
            (Self::Temporal { .. }, _) | (_, Self::Temporal { .. }) => {
                return Err(Error::Data(
                    format!(
                        "connection: {axis}-axis cannot interpolate between temporal and non-temporal coordinates"
                    )
                    .into(),
                ));
            }
            (first, second) => {
                if first.display() == second.display() {
                    return Ok(first.display());
                }
                crate::numeric::binary::linear_combination(
                    first.display(),
                    second.display(),
                    fraction,
                )
                .map_err(|e| e.with_prefix(&format!("connection {axis}-axis")))?
            }
        };
        if !value.is_finite() {
            return Err(Error::Data(
                format!(
                    "connection: {axis}-axis cannot interpolate to a finite coordinate at fraction {fraction}"
                )
                .into(),
            ));
        }
        Ok(value)
    }
}

fn interpolate_temporal(
    (first, first_exact, first_divisor): (f64, i128, u128),
    (second, second_exact, second_divisor): (f64, i128, u128),
    fraction: f64,
    axis: &str,
) -> Result<f64> {
    if first_divisor != second_divisor {
        return Err(Error::Data(
            format!("connection: {axis}-axis temporal coordinates use incompatible prepared axes")
                .into(),
        ));
    }
    let delta = second_exact.checked_sub(first_exact).ok_or_else(|| {
        Error::Data(format!("connection: {axis}-axis temporal difference overflowed").into())
    })?;
    let delta_display = temporal_delta_display(delta, first_divisor).map_err(|error| {
        Error::Data(
            format!("connection: {axis}-axis temporal interpolation failed: {error}").into(),
        )
    })?;
    if !delta_display.is_finite() {
        return Err(Error::Data(
            format!(
                "connection: {axis}-axis temporal difference is not representable in the display axis"
            )
            .into(),
        ));
    }
    let value = fraction.mul_add(delta_display, first);
    Ok(if (0.0..=1.0).contains(&fraction) {
        value.max(first.min(second)).min(first.max(second))
    } else {
        value
    })
}

/// One original endpoint coordinate pair for the connection kernel.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ConnectionPoint<'a> {
    pub(crate) x: ConnectionCoordinate<'a>,
    pub(crate) y: ConnectionCoordinate<'a>,
}

impl<'a> ConnectionPoint<'a> {
    pub(crate) const fn new(x: ConnectionCoordinate<'a>, y: ConnectionCoordinate<'a>) -> Self {
        Self { x, y }
    }

    pub(crate) fn display(self) -> (f64, f64) {
        (self.x.display(), self.y.display())
    }

    fn template_point(self, to: Self, u: f64, v: f64) -> Result<(f64, f64)> {
        Ok((
            self.x.interpolate(to.x, u, "x")?,
            self.y.interpolate(to.y, v, "y")?,
        ))
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "unscaled temporal differences are admitted f64 display differences"
)]
fn temporal_delta_display(delta: i128, divisor: u128) -> Result<f64> {
    if divisor <= 1 {
        Ok(delta as f64)
    } else {
        crate::numeric::binary::signed_ratio(
            num_bigint::BigInt::from(delta),
            num_bigint::BigUint::from(divisor),
        )
    }
}

type Point = (f64, f64);

#[derive(Clone, Copy)]
pub(crate) struct Projected {
    fit: Point,
    visible: Option<Point>,
}

impl Projected {
    pub(crate) fn continuous(point: Point) -> Self {
        Self {
            fit: point,
            visible: Some(point),
        }
    }

    pub(crate) fn primary(projection: &crate::layout::Projection, x: f64, y: f64) -> Result<Self> {
        use crate::layout::AxisSide;
        if projection.x_breaks().is_empty() && projection.y_breaks().is_empty() {
            return projection.try_project(x, y).map(Self::continuous);
        }
        let (u, px) = projection.connection_axis(AxisSide::Bottom, x)?;
        let (v, py) = projection.connection_axis(AxisSide::Left, y)?;
        Ok(Self {
            fit: (u, v),
            visible: px.zip(py),
        })
    }

    pub(crate) fn transform(self, map: impl Fn(Point) -> Result<Point>) -> Result<Self> {
        Ok(Self {
            fit: map(self.fit)?,
            visible: self.visible.map(map).transpose()?,
        })
    }
}

/// Cut only fitted edges. Use their projected endpoints again whenever
/// possible. Only new intersections need a projection after clipping.
pub(crate) fn clipped_edges(
    vertices: &[Sample],
    projection: &crate::layout::Projection,
    input: impl Fn(Point) -> Point,
    mut project: impl FnMut(Point) -> Result<Point>,
    connected: &mut bool,
    mut emit: impl FnMut(Point, Point, bool) -> Result<()>,
) -> Result<bool> {
    let mut retained = false;
    for pair in vertices.windows(2) {
        crate::operation::check()?;
        let split = crate::coordinates::scale::split_segment_by_breaks(
            input(pair[0].data),
            input(pair[1].data),
            projection.x_breaks(),
            projection.y_breaks(),
        )?;
        let previous = std::mem::take(connected);
        for piece in split {
            let [a, b] = piece.points;
            let start = pair[0]
                .visible
                .filter(|_| piece.from_start)
                .map_or_else(|| project(a), Ok)?;
            let end = pair[1]
                .visible
                .filter(|_| piece.to_end)
                .map_or_else(|| project(b), Ok)?;
            emit(start, end, previous && piece.from_start)?;
            *connected = piece.to_end;
            retained = true;
        }
    }
    Ok(retained)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Sample {
    t: f64,
    pub(crate) data: (f64, f64),
    pub(crate) css: Point,
    pub(crate) visible: Option<Point>,
}

fn project_sample(
    t: f64,
    data: (f64, f64),
    project: &mut impl FnMut(f64, f64) -> Result<Projected>,
) -> Result<Sample> {
    if !data.0.is_finite() || !data.1.is_finite() {
        return Err(Error::Data(
            "connection: interpolated coordinate is not finite".into(),
        ));
    }
    let Projected { fit: css, visible } = project(data.0, data.1)?;
    if !css.0.is_finite() || !css.1.is_finite() {
        return Err(Error::Data(
            "connection: an axis cannot project an interpolated coordinate into the panel".into(),
        ));
    }
    Ok(Sample {
        t,
        data,
        css,
        visible,
    })
}

fn point_segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-24 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len_sq).clamp(0.0, 1.0);
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

fn refine<F>(
    eval: &mut F,
    project: &mut impl FnMut(f64, f64) -> Result<Projected>,
    start: Sample,
    end: Sample,
    depth: u8,
    out: &mut Vec<Sample>,
) -> Result<()>
where
    F: FnMut(f64) -> Result<(f64, f64)>,
{
    crate::operation::check()?;
    let t0 = start.t;
    let t1 = end.t;
    let span = t1 - t0;
    let quarter = project_sample(t0 + span * 0.25, eval(t0 + span * 0.25)?, project)?;
    let middle = project_sample(t0 + span * 0.5, eval(t0 + span * 0.5)?, project)?;
    let three_quarter = project_sample(t0 + span * 0.75, eval(t0 + span * 0.75)?, project)?;
    let max_error = [
        point_segment_distance(quarter.css, start.css, end.css),
        point_segment_distance(middle.css, start.css, end.css),
        point_segment_distance(three_quarter.css, start.css, end.css),
    ]
    .into_iter()
    .fold(0.0_f64, f64::max);
    let flat = max_error <= CONNECTION_TOLERANCE_PX;
    if flat {
        if out.last().is_none_or(|last| last.data != end.data) {
            crate::data::source::push_source(out, end)?;
        }
        if out.len() > MAX_CONNECTION_VERTICES {
            return Err(Error::Data(format!(
                "connection segment exceeded the {MAX_CONNECTION_VERTICES}-vertex geometric budget at {CONNECTION_TOLERANCE_PX} CSS px tolerance"
            ).into()));
        }
        return Ok(());
    }
    if depth == 0 {
        return Err(Error::Data(format!(
            "connection segment cannot meet the {CONNECTION_TOLERANCE_PX} CSS px geometric tolerance within {MAX_CONNECTION_DEPTH} subdivision levels"
        ).into()));
    }
    refine(eval, project, start, middle, depth - 1, out)?;
    refine(eval, project, middle, end, depth - 1, out)?;
    Ok(())
}

/// Sample a parametric data-space path using the same projected error
/// criterion, interruption points and total vertex budget as connections.
pub(crate) fn parametric_path(
    projection: &crate::layout::Projection,
    mut evaluate: impl FnMut(f64) -> Result<Point>,
    pieces: u32,
) -> Result<Vec<Sample>> {
    let mut project = |x, y| Projected::primary(projection, x, y);
    let mut start = project_sample(0., evaluate(0.)?, &mut project)?;
    let mut out = vec![start];
    for index in 1..=pieces {
        let t = f64::from(index) / f64::from(pieces);
        let end = project_sample(t, evaluate(t)?, &mut project)?;
        refine(
            &mut evaluate,
            &mut project,
            start,
            end,
            MAX_CONNECTION_DEPTH,
            &mut out,
        )?;
        start = end;
    }
    Ok(out)
}

fn smoothstep_value(t: f64) -> f64 {
    let value = t * t * (3.0 - 2.0 * t);
    value.clamp(0.0, 1.0)
}

/// Expand one adjacent endpoint pair with a connection template.
///
/// Retain both scientific and fitted coordinates. A caller drawing on the
/// fitting projection can use these vertices without projecting them again.
#[expect(
    clippy::float_cmp,
    reason = "identical adjacent template rows, including signed zeros, are redundant"
)]
pub(crate) fn connection_piece(
    template: &ConnectionTemplate,
    order: AxisOrder,
    from: ConnectionPoint<'_>,
    to: ConnectionPoint<'_>,
    previous: Option<Sample>,
    project: &mut impl FnMut(f64, f64) -> Result<Projected>,
) -> Result<Vec<Sample>> {
    let start = match previous {
        Some(vertex) => Sample { t: 0., ..vertex },
        None => project_sample(0., from.display(), project)?,
    };
    let mut out = vec![start];
    let interpolate = |u, v| {
        let [x, y] = order.pair([u, v]);
        from.template_point(to, x, y)
    };
    let Some(rows) = template.columns() else {
        let end = project_sample(1., to.display(), project)?;
        refine(
            &mut |t| interpolate(t, smoothstep_value(t)),
            project,
            start,
            end,
            MAX_CONNECTION_DEPTH,
            &mut out,
        )?;
        return Ok(out);
    };
    // Keep the caller's original row number, even for repeated endpoint rows.
    let mut current = start;
    let mut prior = [0., 0.];
    for (row, next) in rows
        .iter()
        .copied()
        .chain(std::iter::once([1., 1.]))
        .enumerate()
    {
        crate::operation::check()?;
        if prior == next {
            continue;
        }
        let mut sample = |s| {
            let [u, v] =
                std::array::from_fn(|i| crate::numeric::binary::lerp(prior[i], next[i], s));
            interpolate(u, v)
        };
        let mut step = || {
            let data = interpolate(next[0], next[1])?;
            let end = project_sample(1., data, project)?;
            refine(
                &mut sample,
                project,
                current,
                end,
                MAX_CONNECTION_DEPTH,
                &mut out,
            )?;
            Ok::<_, Error>(end)
        };
        let end = step().map_err(|error| {
            if row == rows.len() {
                error.with_prefix("connection end")
            } else {
                error.with_prefix(&format!("connection template row {row}"))
            }
        })?;
        current = Sample { t: 0., ..end };
        prior = next;
    }
    Ok(out)
}
