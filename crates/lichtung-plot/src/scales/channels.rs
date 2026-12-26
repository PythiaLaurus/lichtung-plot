//! Multi-scale sharing declarations (`ScaleChannel`, `ScaleRef`, `ScaleShare`) and active
//! numeric aesthetic channel scales (`SizeScale`, `WidthScale`, `ColorChannel`).

use crate::elements::LayerSlot;
use crate::layout::PanelPath;
use crate::units::{IntoUnit, Unit};
use crate::{CategoryValues, Color, Error, NumericValues, Result};

/// Sharing scope for a [`crate::Canvas`] axis `range_group_with`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum RangeShare {
    /// Share only the raw scientific data domain; each axis keeps its own
    /// scale, direction, ticks and formatting, while the shared domain must
    /// remain valid for every member scale.
    #[default]
    Domain,
    /// Share the domain, tick positions and formatting. Explicit policies take
    /// precedence over automatic ones and must agree across members.
    Ticks,
}

impl RangeShare {
    /// Canonical lowercase spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Domain => "domain",
            Self::Ticks => "ticks",
        }
    }

    /// Parse `"domain"` or `"ticks"`.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "domain" => Ok(Self::Domain),
            "ticks" => Ok(Self::Ticks),
            other => Err(Error::Data(
                format!("range group share mode must be 'domain' or 'ticks'; got {other:?}").into(),
            )),
        }
    }
}

/// Active `0.4.0` aesthetic mapping channels addressable by [`ScaleRef`] and `scale_group`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScaleChannel {
    /// Unique compatible color scale within scope (fails if ambiguous across point/line/fill).
    Color,
    /// Point marker color scale.
    PointColor,
    /// Line / path stroke color scale.
    LineColor,
    /// Area / cell / bar fill color scale.
    FillColor,
    /// Outline / edge color scale.
    EdgeColor,
    /// Text color scale.
    TextColor,
    /// Unique compatible size scale within scope.
    Size,
    /// Point marker size (area or radius) scale.
    PointSize,
    /// Unique compatible width scale within scope.
    Width,
    /// Line / path stroke width scale.
    LineWidth,
    /// Point opacity scale.
    PointAlpha,
    /// Line opacity scale.
    LineAlpha,
    /// Fill opacity scale.
    FillAlpha,
}

impl ScaleChannel {
    /// Canonical lowercase snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Color => "color",
            Self::PointColor => "point_color",
            Self::LineColor => "line_color",
            Self::FillColor => "fill_color",
            Self::EdgeColor => "edge_color",
            Self::TextColor => "text_color",
            Self::Size => "size",
            Self::PointSize => "point_size",
            Self::Width => "width",
            Self::LineWidth => "line_width",
            Self::PointAlpha => "point_alpha",
            Self::LineAlpha => "line_alpha",
            Self::FillAlpha => "fill_alpha",
        }
    }

    /// Parse canonical `snake_case` name (`"color"`, `"point_color"`, `"line_color"`,
    /// `"fill_color"`, `"edge_color"`, `"text_color"`, `"size"`, `"point_size"`,
    /// `"width"`, `"line_width"`, `"point_alpha"`, `"line_alpha"`, `"fill_alpha"`;
    /// see [`Self::as_str`]).
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "color" => Ok(Self::Color),
            "point_color" => Ok(Self::PointColor),
            "line_color" => Ok(Self::LineColor),
            "fill_color" => Ok(Self::FillColor),
            "edge_color" => Ok(Self::EdgeColor),
            "text_color" => Ok(Self::TextColor),
            "size" => Ok(Self::Size),
            "point_size" => Ok(Self::PointSize),
            "width" => Ok(Self::Width),
            "line_width" => Ok(Self::LineWidth),
            "point_alpha" => Ok(Self::PointAlpha),
            "line_alpha" => Ok(Self::LineAlpha),
            "fill_alpha" => Ok(Self::FillAlpha),
            other => Err(Error::Data(
                format!("unknown scale channel {other:?}").into(),
            )),
        }
    }

    /// Whether two channels belong to the same output family for [`ScaleShare::Full`].
    #[must_use]
    pub const fn same_family(self, other: Self) -> bool {
        const fn family(c: ScaleChannel) -> u8 {
            match c {
                ScaleChannel::Color
                | ScaleChannel::PointColor
                | ScaleChannel::LineColor
                | ScaleChannel::FillColor
                | ScaleChannel::EdgeColor
                | ScaleChannel::TextColor => 0,
                ScaleChannel::Size | ScaleChannel::PointSize => 1,
                ScaleChannel::Width | ScaleChannel::LineWidth => 2,
                ScaleChannel::PointAlpha | ScaleChannel::LineAlpha | ScaleChannel::FillAlpha => 3,
            }
        }
        family(self) == family(other)
    }
}

/// Stable declaration address for one actual aesthetic scale (and optional component index).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ScaleRef {
    panel: PanelPath,
    slot: LayerSlot,
    channel: ScaleChannel,
    component: Option<usize>,
}

impl From<ScaleChannel> for ScaleRef {
    fn from(channel: ScaleChannel) -> Self {
        Self::at(PanelPath::root(), LayerSlot::Primary, channel)
    }
}

impl From<&ScaleRef> for ScaleRef {
    fn from(reference: &ScaleRef) -> Self {
        reference.clone()
    }
}

impl ScaleRef {
    /// Address a scale at `(panel, slot, channel)`.
    #[must_use]
    pub const fn at(panel: PanelPath, slot: LayerSlot, channel: ScaleChannel) -> Self {
        Self {
            panel,
            slot,
            channel,
            component: None,
        }
    }

    /// Narrow this address to the `index`-th component of a multi-component color scale (`22a`).
    #[must_use]
    pub const fn component(mut self, index: usize) -> Self {
        self.component = Some(index);
        self
    }

    pub(crate) fn relocated(&self, panel: PanelPath, slot: LayerSlot) -> Self {
        Self {
            panel,
            slot,
            channel: self.channel,
            component: self.component,
        }
    }

    /// Owning panel path.
    #[must_use]
    pub const fn panel(&self) -> &PanelPath {
        &self.panel
    }

    /// Owning layer slot.
    #[must_use]
    pub const fn slot(&self) -> LayerSlot {
        self.slot
    }

    /// Addressed logical channel.
    #[must_use]
    pub const fn channel(&self) -> ScaleChannel {
        self.channel
    }

    /// Optional component index inside a multi-component scale.
    #[must_use]
    pub const fn component_index(&self) -> Option<usize> {
        self.component
    }
}

/// Sharing mode for [`ScaleGroup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum ScaleShare {
    /// Share the complete trained scale (domain, normalization, output mapping).
    #[default]
    Full,
    /// Share only the numeric training domain (allows e.g. color and point area sharing `[0, 100]`).
    Domain,
}

impl ScaleShare {
    /// Canonical lowercase spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Domain => "domain",
        }
    }

    /// Parse `"full"` or `"domain"`.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "full" => Ok(Self::Full),
            "domain" => Ok(Self::Domain),
            other => Err(Error::Data(
                format!("scale share mode must be 'full' or 'domain'; got {other:?}").into(),
            )),
        }
    }
}

/// Declared scale sharing group across panels or layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaleGroup {
    /// Sharing mode (`Full` or `Domain`).
    pub share: ScaleShare,
    /// Unique participating scale references in declaration order.
    pub members: Vec<ScaleRef>,
}

/// Input for [`crate::Plot::point_size_legend`]: bare numeric iterables
/// (arrays, slices, `&Vec<f64>`, etc.) or a [`crate::NumericValues`] column
/// (preserving and converting any attached physical unit).
pub trait PointSizeLegendInput {
    /// Collect finite sample values and any declared physical unit.
    fn collect_size_legend_values(self) -> Result<(Vec<f64>, Option<Unit>)>;
}

impl<I, T> PointSizeLegendInput for I
where
    I: IntoIterator<Item = T>,
    T: std::borrow::Borrow<f64>,
{
    fn collect_size_legend_values(self) -> Result<(Vec<f64>, Option<Unit>)> {
        let iter = self.into_iter();
        let mut samples = Vec::new();
        let (lower, _) = iter.size_hint();
        if lower > 0 {
            crate::data::source::reserve_source(&mut samples, lower)?;
        }
        for item in iter {
            crate::operation::check()?;
            let v = *item.borrow();
            if !v.is_finite() {
                return Err(Error::Data(
                    format!("point_size_legend values must be finite; got {v}").into(),
                ));
            }
            crate::data::source::push_source(&mut samples, if v == 0.0 { 0.0 } else { v })?;
        }
        Ok((samples, None))
    }
}

impl PointSizeLegendInput for &NumericValues {
    fn collect_size_legend_values(self) -> Result<(Vec<f64>, Option<Unit>)> {
        let mut samples = Vec::new();
        crate::data::source::reserve_source(&mut samples, self.len())?;
        for slot in self.iter() {
            crate::operation::check()?;
            let Some(v) = slot else {
                return Err(Error::Data(
                    "point_size_legend values must not contain nulls".into(),
                ));
            };
            if !v.is_finite() {
                return Err(Error::Data(
                    format!("point_size_legend values must be finite; got {v}").into(),
                ));
            }
            samples.push(if v == 0.0 { 0.0 } else { v });
        }
        Ok((samples, self.get_unit().cloned()))
    }
}

impl PointSizeLegendInput for NumericValues {
    fn collect_size_legend_values(self) -> Result<(Vec<f64>, Option<Unit>)> {
        (&self).collect_size_legend_values()
    }
}

/// Whether [`SizeScale`] maps values linearly to marker area (`r ∝ sqrt(v)`) or marker radius (`r ∝ v`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SizeMode {
    /// Perceptually accurate area scaling (`range` specifies `(min_radius_px, max_radius_px)` interpolated in `r^2`).
    Area,
    /// Direct linear radius scaling (`range` specifies `(min_radius_px, max_radius_px)`).
    Radius,
}

/// Scale parameters can be supplied as bare numbers or as explicit quantities.
/// Store one reference for the pair; no display policy is consulted here.
pub(crate) fn physical_domain<B: Into<crate::coordinates::AxisBound>>(
    min: B,
    max: B,
) -> Result<(f64, f64, Option<Unit>)> {
    let min = min.into();
    let max = max.into();
    let numeric = |bound: &crate::coordinates::AxisBound| {
        bound.value().as_numeric().ok_or_else(|| {
            Error::Data("a numeric scale domain requires numbers or quantities".into())
        })
    };
    let lo = numeric(&min)?;
    let mut hi = numeric(&max)?;
    let reference = match (min.unit(), max.unit()) {
        (Some(from), Some(to)) => {
            hi = to.converter_to(from)?.convert(hi)?;
            Some(from.clone())
        }
        (None, None) => None,
        _ => {
            return Err(Error::Data(
                "scale endpoints must both be quantities or both be bare".into(),
            ))
        }
    };
    Ok((lo, hi, reference))
}

/// Continuous point-marker size scale for `Plot::point_size`.
#[derive(Debug, Clone, PartialEq)]
pub struct SizeScale {
    mode: SizeMode,
    radius_range: (f64, f64),
    domain: Option<(f64, f64)>,
    pub(crate) domain_unit: Option<Unit>,
    pub(crate) domain_relation: Option<crate::units::Equivalency>,
}

impl Default for SizeScale {
    fn default() -> Self {
        Self {
            mode: SizeMode::Area,
            radius_range: (2.0, 9.0),
            domain: None,
            domain_unit: None,
            domain_relation: None,
        }
    }
}

impl SizeScale {
    /// Coincident point counts represent zero mass by zero area.
    pub(crate) fn point_mass() -> Self {
        let mut scale = Self::default();
        scale.radius_range.0 = 0.;
        scale
    }

    /// Map values linearly to marker area between the given CSS pixel radii.
    /// The minimum may be zero (no ink); the maximum must be positive.
    pub fn area(min_radius: f64, max_radius: f64) -> Result<Self> {
        if !min_radius.is_finite()
            || !max_radius.is_finite()
            || min_radius < 0.
            || max_radius <= 0.
            || min_radius > max_radius
        {
            return Err(Error::Data(format!("area scale radii require finite 0 <= min <= max and max > 0; got ({min_radius}, {max_radius})").into()));
        }
        Ok(Self {
            mode: SizeMode::Area,
            radius_range: (min_radius, max_radius),
            domain: None,
            domain_unit: None,
            domain_relation: None,
        })
    }

    /// Map values linearly to marker radius between `min_radius` and `max_radius` CSS px (`0 < min <= max`).
    pub fn radius(min_radius: f64, max_radius: f64) -> Result<Self> {
        validate_positive_range(min_radius, max_radius, "size scale radius range")?;
        Ok(Self {
            mode: SizeMode::Radius,
            radius_range: (min_radius, max_radius),
            domain: None,
            domain_unit: None,
            domain_relation: None,
        })
    }

    /// Set an explicit strictly ascending numeric training domain.
    pub fn domain<B: Into<crate::coordinates::AxisBound>>(
        mut self,
        min: B,
        max: B,
    ) -> Result<Self> {
        let (min, max, reference) = physical_domain(min, max)?;
        if !min.is_finite() || !max.is_finite() || min >= max {
            return Err(Error::Data(
                format!("size scale domain must be finite with min < max; got ({min}, {max})")
                    .into(),
            ));
        }
        self.domain = Some((min, max));
        self.domain_unit = reference;
        self.domain_relation = None;
        Ok(self)
    }

    /// Size interpolation mode (`Area` or `Radius`).
    #[must_use]
    pub const fn mode(&self) -> SizeMode {
        self.mode
    }

    /// Output radius range `(min_px, max_px)`.
    #[must_use]
    pub const fn radius_range(&self) -> (f64, f64) {
        self.radius_range
    }

    /// Give an exact domain its own physical reference before attaching it.
    pub fn domain_unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        if self.domain.is_none() {
            return Err(Error::Data(
                "domain_unit requires an explicit scale domain".into(),
            ));
        }
        let unit = unit.into_unit()?;
        if self
            .domain_unit
            .as_ref()
            .is_some_and(|existing| !existing.same_representation(&unit))
        {
            return Err(Error::Data(
                "scale domain already has a different reference".into(),
            ));
        }
        self.domain_unit = Some(unit);
        Ok(self)
    }

    /// Physical reference of the exact training domain.
    #[must_use]
    pub const fn get_domain_unit(&self) -> Option<&Unit> {
        self.domain_unit.as_ref()
    }

    /// Explicit training domain, if set.
    #[must_use]
    pub const fn get_domain(&self) -> Option<(f64, f64)> {
        self.domain
    }

    /// Resolve a CSS pixel radius for `value` within trained `domain`.
    #[must_use]
    pub fn map(&self, value: f64, domain: (f64, f64)) -> f64 {
        let span = domain.1 - domain.0;
        let t = if span <= 0.0 || !span.is_finite() {
            0.5
        } else {
            ((value - domain.0) / span).clamp(0.0, 1.0)
        };
        let (r0, r1) = self.radius_range;
        match self.mode {
            SizeMode::Area => (r0 * r0 + t * (r1 * r1 - r0 * r0)).sqrt(),
            SizeMode::Radius => r0 + t * (r1 - r0),
        }
    }
}

/// Continuous stroke-width scale for `Plot::line_width`.
#[derive(Debug, Clone, PartialEq)]
pub struct WidthScale {
    width_range: (f64, f64),
    domain: Option<(f64, f64)>,
    pub(crate) domain_unit: Option<Unit>,
    pub(crate) domain_relation: Option<crate::units::Equivalency>,
}

impl Default for WidthScale {
    fn default() -> Self {
        Self {
            width_range: (1.0, 5.0),
            domain: None,
            domain_unit: None,
            domain_relation: None,
        }
    }
}

impl WidthScale {
    /// Construct a linear stroke-width scale in CSS pixels (`0 < min <= max`).
    pub fn linear(min_width: f64, max_width: f64) -> Result<Self> {
        validate_positive_range(min_width, max_width, "width scale range")?;
        Ok(Self {
            width_range: (min_width, max_width),
            domain: None,
            domain_unit: None,
            domain_relation: None,
        })
    }

    /// Set an explicit strictly ascending numeric training domain.
    pub fn domain<B: Into<crate::coordinates::AxisBound>>(
        mut self,
        min: B,
        max: B,
    ) -> Result<Self> {
        let (min, max, reference) = physical_domain(min, max)?;
        if !min.is_finite() || !max.is_finite() || min >= max {
            return Err(Error::Data(
                format!("width scale domain must be finite with min < max; got ({min}, {max})")
                    .into(),
            ));
        }
        self.domain = Some((min, max));
        self.domain_unit = reference;
        self.domain_relation = None;
        Ok(self)
    }

    /// Output CSS pixel width range `(min, max)`.
    #[must_use]
    pub const fn width_range(&self) -> (f64, f64) {
        self.width_range
    }

    /// Give an exact domain its own physical reference before attaching it.
    pub fn domain_unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        if self.domain.is_none() {
            return Err(Error::Data(
                "domain_unit requires an explicit scale domain".into(),
            ));
        }
        let unit = unit.into_unit()?;
        if self
            .domain_unit
            .as_ref()
            .is_some_and(|existing| !existing.same_representation(&unit))
        {
            return Err(Error::Data(
                "scale domain already has a different reference".into(),
            ));
        }
        self.domain_unit = Some(unit);
        Ok(self)
    }

    /// Physical reference of the exact training domain.
    #[must_use]
    pub const fn get_domain_unit(&self) -> Option<&Unit> {
        self.domain_unit.as_ref()
    }

    /// Explicit training domain, if set.
    #[must_use]
    pub const fn get_domain(&self) -> Option<(f64, f64)> {
        self.domain
    }

    /// Map `value` in trained `domain` to CSS pixel stroke width.
    #[must_use]
    pub fn map(&self, value: f64, domain: (f64, f64)) -> f64 {
        let span = domain.1 - domain.0;
        let t = if span <= 0.0 || !span.is_finite() {
            0.5
        } else {
            ((value - domain.0) / span).clamp(0.0, 1.0)
        };
        self.width_range.0 + t * (self.width_range.1 - self.width_range.0)
    }
}

fn validate_positive_range(lo: f64, hi: f64, label: &str) -> Result<()> {
    if !lo.is_finite() || !hi.is_finite() || lo <= 0.0 || lo > hi {
        return Err(Error::Data(
            format!("{label} must satisfy 0 < min <= max and be finite; got ({lo}, {hi})").into(),
        ));
    }
    Ok(())
}

/// Complete authored color channel encoding (`fixed`, per-row `literal`, `numeric`, or `categorical`).
///
/// `Fixed` and `Literal` never train a scale or generate a guide; `Numeric` and `Categorical`
/// train real scales and guides aligned with the observation rows.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ColorChannel {
    /// One fixed complete RGBA paint for all marks (no scale or guide).
    Fixed(Color),
    /// Per-observation literal complete RGBA paints (no scale or guide).
    Literal(Vec<Color>),
    /// Per-observation numeric values mapped via `ContinuousColorScale`.
    Numeric {
        /// Bound numeric observation values.
        values: NumericValues,
        /// Explicit source declaration, independent of inherited column metadata.
        unit: Option<Unit>,
    },
    /// Per-observation categorical keys mapped via `CategoricalColorScale`.
    Categorical(CategoryValues),
    /// Multi-component numeric observations mapped via [`super::ComponentColorScale`] (`22a`).
    Components {
        /// Ordered numeric component columns (all aligned to the same observation count).
        values: Vec<NumericValues>,
        /// Bivariate lookup table or multivariate combination scale.
        scale: super::ComponentColorScale,
        /// Explicit declarations, independent of inherited component metadata.
        units: Vec<Option<Unit>>,
    },
}

/// Alignment of a path's stroke channel. Segment values follow ascending
/// original start slots, independent of series or panel paint order.
#[derive(Clone, Debug)]
pub enum PathColor {
    /// One value per original observation, including gaps.
    Vertices(ColorChannel),
    /// One value per actual ordered endpoint pair.
    Segments(ColorChannel),
}
impl PathColor {
    /// The original color input, before scale training or projection.
    #[must_use]
    pub const fn channel(&self) -> &ColorChannel {
        match self {
            Self::Vertices(c) | Self::Segments(c) => c,
        }
    }
    pub(crate) const fn channel_mut(&mut self) -> &mut ColorChannel {
        match self {
            Self::Vertices(c) | Self::Segments(c) => c,
        }
    }
}
impl From<Color> for ColorChannel {
    fn from(color: Color) -> Self {
        Self::fixed(color)
    }
}

impl From<Vec<Color>> for ColorChannel {
    fn from(colors: Vec<Color>) -> Self {
        Self::literal(colors)
    }
}

impl From<NumericValues> for ColorChannel {
    fn from(values: NumericValues) -> Self {
        Self::numeric(values)
    }
}

impl From<CategoryValues> for ColorChannel {
    fn from(values: CategoryValues) -> Self {
        Self::categorical(values)
    }
}

impl ColorChannel {
    /// Paint from the previous connector midpoint to the next midpoint.
    #[must_use]
    pub fn vertices(values: impl Into<Self>) -> PathColor {
        PathColor::Vertices(values.into())
    }
    /// Paint each adjacent valid pair in original start-slot order.
    #[must_use]
    pub fn segments(values: impl Into<Self>) -> PathColor {
        PathColor::Segments(values.into())
    }

    /// Fixed complete RGBA paint (no scale or guide).
    #[must_use]
    pub const fn fixed(color: Color) -> Self {
        Self::Fixed(color)
    }

    /// Per-observation literal RGBA paints (no scale or guide).
    #[must_use]
    pub const fn literal(colors: Vec<Color>) -> Self {
        Self::Literal(colors)
    }

    /// Continuous numeric color mapping.
    #[must_use]
    pub const fn numeric(values: NumericValues) -> Self {
        Self::Numeric { values, unit: None }
    }

    /// Categorical color mapping.
    #[must_use]
    pub const fn categorical(values: CategoryValues) -> Self {
        Self::Categorical(values)
    }

    /// Multi-component numeric color mapping (`22a`).
    /// Validates that `values.len() == scale.arity()` and all columns share the same row length.
    pub fn components(
        values: impl IntoIterator<Item = NumericValues>,
        mut scale: super::ComponentColorScale,
    ) -> Result<Self> {
        let cols: Vec<NumericValues> = values.into_iter().collect();
        if cols.len() != scale.arity() {
            return Err(Error::Data(
                format!(
                    "ColorChannel::components expected {} variables matching scale arity; got {}",
                    scale.arity(),
                    cols.len()
                )
                .into(),
            ));
        }
        let len = cols[0].len();
        for (idx, col) in cols.iter().enumerate() {
            if col.len() != len {
                return Err(Error::Data(
                    format!(
                        "ColorChannel::components variable {idx} ({:?}) has length {}, expected {len}",
                        col.name(),
                        col.len()
                    )
                    .into(),
                ));
            }
        }
        scale.capture_references(&cols)?;
        let units = vec![None; cols.len()];
        Ok(Self::Components {
            values: cols,
            scale,
            units,
        })
    }

    /// Declare per-component measurements to a [`Self::Components`] channel.
    pub fn component_units<U: IntoUnit>(
        mut self,
        units: impl IntoIterator<Item = Option<U>>,
    ) -> Result<Self> {
        let vec: Vec<_> = units.into_iter().collect();
        let Self::Components {
            values,
            units: slot,
            scale,
        } = &mut self
        else {
            return Err(Error::Data(
                "component_units is only valid on a multi-component ColorChannel::components channel"
                    .into(),
            ));
        };
        if vec.len() != values.len() {
            return Err(Error::Data(
                format!(
                    "component_units length {} does not match {} components",
                    vec.len(),
                    values.len()
                )
                .into(),
            ));
        }
        for ((column, declared), supplied) in values.iter_mut().zip(slot).zip(vec) {
            if let Some(unit) = supplied {
                *column = column.clone().unit(unit)?;
                *declared = column.get_unit().cloned();
            }
        }
        scale.capture_references(values)?;
        Ok(self)
    }

    /// Declare the measurement of a numeric color column. Column metadata
    /// must agree. Use Plot::scale_target_unit to request a conversion.
    pub fn unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        let Self::Numeric { values, unit: slot } = &mut self else {
            return Err(Error::Data("unit requires a numeric color channel".into()));
        };
        let unit = unit.into_unit()?;
        *values = values.clone().unit(unit.clone())?;
        *slot = Some(unit);
        Ok(self)
    }

    /// The source measurement, including inherited column metadata.
    #[must_use]
    pub fn get_unit(&self) -> Option<&Unit> {
        match self {
            Self::Numeric { values, unit } => unit.as_ref().or_else(|| values.get_unit()),
            _ => None,
        }
    }

    /// Authored expression for the numeric measurement.
    #[must_use]
    pub fn get_unit_declaration(&self) -> Option<&str> {
        self.get_unit().map(Unit::expression)
    }

    /// Inspect source measurements on a multi-component color channel.
    #[must_use]
    pub fn get_component_units(&self) -> Option<Vec<Option<&Unit>>> {
        match self {
            Self::Components { values, .. } => {
                Some(values.iter().map(NumericValues::get_unit).collect())
            }
            _ => None,
        }
    }

    /// Whether this channel trains a continuous numeric scale.
    #[must_use]
    pub const fn is_numeric(&self) -> bool {
        matches!(self, Self::Numeric { .. })
    }

    /// Return the fixed RGBA color if this is [`Self::Fixed`].
    #[must_use]
    pub const fn fixed_color(&self) -> Option<Color> {
        match self {
            Self::Fixed(c) => Some(*c),
            _ => None,
        }
    }
}

/// Compute 3–4 readable representative legend values spanning `(lo, hi)`.
#[must_use]
pub(crate) fn representative_values(domain: (f64, f64)) -> Vec<f64> {
    let (lo, hi) = domain;
    if !lo.is_finite() || !hi.is_finite() {
        return Vec::new();
    }
    if (hi - lo).abs() == 0.0 {
        return vec![lo];
    }
    vec![lo, lo + (hi - lo) / 3.0, lo + 2.0 * (hi - lo) / 3.0, hi]
}

#[cfg(test)]
mod tests {
    use super::{ColorChannel, ScaleChannel, SizeScale, WidthScale};
    use crate::coordinates::{Axis, AxisOptions, AxisRef, AxisSide, MinorTicks, SecondaryAxis};
    use crate::elements::{ElementEdit, LayerKey, Overlay, ViewTarget};
    use crate::layout::{Insets, Length, PanelPath};
    use crate::output::{ExportRegion, FrameFormat, PngOptions};
    use crate::scales::{
        AlphaEncoding, AlphaValues, CategoricalColorMap, CategoricalColorScale, ColorDomain,
        ColorStop, ContinuousColorScale, QualitativePalette, SequentialGradient,
    };
    use crate::spec::{LegendPolicy, LegendPosition};
    use crate::style::{LinePattern, OpaqueColor, PointShape};
    use crate::{CategoryValues, Color, Element, NumericFormat, NumericValues, Plot};

    #[test]
    fn size_and_width_scales_map_area_and_radius_correctly() {
        let area = SizeScale::area(2.0, 10.0).expect("area");
        // Midpoint t=0.5 -> sqrt((4 + 100)/2) = sqrt(52)
        assert!((area.map(50.0, (0.0, 100.0)) - 52.0_f64.sqrt()).abs() < 1e-12);

        let rad = SizeScale::radius(2.0, 10.0).expect("radius");
        assert!((rad.map(50.0, (0.0, 100.0)) - 6.0).abs() < 1e-12);

        let width = WidthScale::linear(1.0, 5.0).expect("width");
        assert!((width.map(25.0, (0.0, 100.0)) - 2.0).abs() < 1e-12);

        assert!(ScaleChannel::PointColor.same_family(ScaleChannel::FillColor));
        assert!(!ScaleChannel::PointColor.same_family(ScaleChannel::PointSize));
    }

    #[test]
    fn ergonomic_from_and_into_conversions_match_explicit_constructors() -> crate::Result<()> {
        assert_eq!(
            LegendPolicy::from(LegendPosition::OutsideRight),
            LegendPolicy::Visible(LegendPosition::OutsideRight)
        );
        assert_eq!(QualitativePalette::named_ids().len(), 6);
        for &id in QualitativePalette::named_ids() {
            assert!(QualitativePalette::named(id).is_ok(), "named palette {id}");
        }
        let pal = QualitativePalette::named("okabe_ito")?;
        let map = CategoricalColorMap::new([("a".into(), OpaqueColor::rgb(1, 2, 3))])?;
        assert_eq!(
            CategoricalColorScale::from(pal.clone()),
            CategoricalColorScale::from_palette(pal.clone())
        );
        assert_eq!(
            CategoricalColorScale::from(map.clone()),
            CategoricalColorScale::from_map(map)
        );
        let grad = SequentialGradient::new([
            ColorStop::new(0.0, OpaqueColor::rgb(0, 0, 0))?,
            ColorStop::new(1.0, OpaqueColor::rgb(255, 255, 255))?,
        ])?;
        let dom = ColorDomain::exact(0.0, 10.0)?;
        assert_eq!(
            ContinuousColorScale::from(grad.clone()),
            ContinuousColorScale::sequential(grad.clone(), None)?
        );
        assert_eq!(
            ContinuousColorScale::sequential(grad.clone(), dom.clone())?.alpha_range((0.2, 0.9))?,
            ContinuousColorScale::sequential(Some(grad.clone()), Some(dom))?
                .alpha_range(Some((0.2, 0.9)))?
        );
        let xs = NumericValues::new("x", [0.0, 1.0]);
        let alphas = AlphaValues::new("a", [0.4, 0.8])?;
        assert_eq!(
            AlphaEncoding::from(alphas.clone()),
            AlphaEncoding::observations(alphas.clone())
        );
        let _plot = Plot::scatter(xs.clone(), NumericValues::new("y", [1.0, 2.0]))
            .legend(LegendPosition::OutsideRight)
            .categorical_color_scale(pal)
            .continuous_color_scale(grad)
            .point_color(Color::rgb(10, 20, 30))
            .point_color(vec![Color::rgb(1, 2, 3), Color::rgb(4, 5, 6)])
            .point_color(xs)
            .point_color(CategoryValues::new("g", ["a", "b"])?)
            .point_alpha(alphas)?
            .series_key("primary");
        let _edits = [
            ElementEdit::line_color(ColorChannel::fixed(Color::rgb(1, 2, 3))),
            ElementEdit::point_shape(PointShape::Square),
            ElementEdit::line_pattern(LinePattern::Dashed),
            ElementEdit::fill_alpha(AlphaEncoding::theme()),
            ElementEdit::text_alpha(None),
        ];
        let fmt = NumericFormat::from_specifier(".1f")?;
        let _ = (
            AxisOptions::new()
                .format(fmt.clone())
                .minor_format(fmt.clone()),
            SecondaryAxis::independent(AxisSide::Top).format(fmt.clone()),
            MinorTicks::automatic().format(fmt),
        );
        assert_eq!(LayerKey::from("fit"), LayerKey::Label("fit".into()));
        let _ = Overlay::target(ViewTarget::panel("main"))
            .source_panel((0, 1))
            .key("series");
        assert_eq!(
            Axis::from_panel("main", AxisSide::Top).get_source(),
            Some((
                &PanelPath::from("main"),
                &AxisRef::secondary(AxisSide::Top, 0)
            ))
        );
        let _ = FrameFormat::animated(PngOptions::default(), 1)?;
        let _ =
            Element::connector((0.0, 0.0), (10.0, 20.0))?.with_endpoints((1.0, 2.0), (3.0, 4.0))?;
        let pad_len = Length::px(4.0)?;
        assert_eq!(Insets::from(pad_len.clone()), Insets::all(pad_len.clone()));
        assert_eq!(
            ExportRegion::tight().pad(pad_len.clone()),
            ExportRegion::tight().pad(Insets::all(pad_len))
        );
        Ok(())
    }
}
