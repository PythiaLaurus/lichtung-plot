//! Multi-scale sharing declarations (`ScaleChannel`, `ScaleRef`, `ScaleShare`) and active
//! numeric aesthetic channel scales (`SizeScale`, `WidthScale`, `ColorChannel`).

use crate::elements::LayerSlot;
use crate::layout::PanelPath;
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

    /// Parse canonical snake_case name.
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

/// Whether [`SizeScale`] maps values linearly to marker area (`r ∝ sqrt(v)`) or marker radius (`r ∝ v`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SizeMode {
    /// Perceptually accurate area scaling (`range` specifies `(min_radius_px, max_radius_px)` interpolated in `r^2`).
    Area,
    /// Direct linear radius scaling (`range` specifies `(min_radius_px, max_radius_px)`).
    Radius,
}

/// Continuous point-marker size scale for `Plot::point_size`.
#[derive(Debug, Clone, PartialEq)]
pub struct SizeScale {
    mode: SizeMode,
    radius_range: (f64, f64),
    domain: Option<(f64, f64)>,
}

impl Default for SizeScale {
    fn default() -> Self {
        Self {
            mode: SizeMode::Area,
            radius_range: (2.0, 9.0),
            domain: None,
        }
    }
}

impl SizeScale {
    /// Map values linearly to marker area between `min_radius` and `max_radius` CSS px (`0 < min <= max`).
    pub fn area(min_radius: f64, max_radius: f64) -> Result<Self> {
        validate_positive_range(min_radius, max_radius, "size scale radius range")?;
        Ok(Self {
            mode: SizeMode::Area,
            radius_range: (min_radius, max_radius),
            domain: None,
        })
    }

    /// Map values linearly to marker radius between `min_radius` and `max_radius` CSS px (`0 < min <= max`).
    pub fn radius(min_radius: f64, max_radius: f64) -> Result<Self> {
        validate_positive_range(min_radius, max_radius, "size scale radius range")?;
        Ok(Self {
            mode: SizeMode::Radius,
            radius_range: (min_radius, max_radius),
            domain: None,
        })
    }

    /// Set an explicit strictly ascending numeric training domain.
    pub fn domain(mut self, min: f64, max: f64) -> Result<Self> {
        if !min.is_finite() || !max.is_finite() || min >= max {
            return Err(Error::Data(
                format!("size scale domain must be finite with min < max; got ({min}, {max})")
                    .into(),
            ));
        }
        self.domain = Some((min, max));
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
}

impl Default for WidthScale {
    fn default() -> Self {
        Self {
            width_range: (1.0, 5.0),
            domain: None,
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
        })
    }

    /// Set an explicit strictly ascending numeric training domain.
    pub fn domain(mut self, min: f64, max: f64) -> Result<Self> {
        if !min.is_finite() || !max.is_finite() || min >= max {
            return Err(Error::Data(
                format!("width scale domain must be finite with min < max; got ({min}, {max})")
                    .into(),
            ));
        }
        self.domain = Some((min, max));
        Ok(self)
    }

    /// Output CSS pixel width range `(min, max)`.
    #[must_use]
    pub const fn width_range(&self) -> (f64, f64) {
        self.width_range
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
        /// Optional literal unit label annotation (`B08` metadata).
        unit: Option<String>,
    },
    /// Per-observation categorical keys mapped via `CategoricalColorScale`.
    Categorical(CategoryValues),
    /// Multi-component numeric observations mapped via [`super::ComponentColorScale`] (`22a`).
    Components {
        /// Ordered numeric component columns (all aligned to the same observation count).
        values: Vec<NumericValues>,
        /// Bivariate lookup table or multivariate combination scale.
        scale: super::ComponentColorScale,
        /// Optional per-component literal display unit annotations (`B08` metadata).
        units: Vec<Option<String>>,
    },
}

impl ColorChannel {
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
        scale: super::ComponentColorScale,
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
        let units = vec![None; cols.len()];
        Ok(Self::Components {
            values: cols,
            scale,
            units,
        })
    }

    /// Attach per-component literal display unit labels to a [`Self::Components`] channel.
    pub fn component_units(
        mut self,
        units: impl IntoIterator<Item = Option<String>>,
    ) -> Result<Self> {
        let vec: Vec<Option<String>> = units.into_iter().collect();
        let Self::Components {
            values,
            units: slot,
            ..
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
        *slot = vec;
        Ok(self)
    }

    /// Attach a display unit label annotation to a numeric color channel.
    #[must_use]
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        if let Self::Numeric { unit: slot, .. } = &mut self {
            *slot = Some(unit.into());
        }
        self
    }

    /// Inspect the optional literal display unit on a numeric color channel.
    #[must_use]
    pub fn get_unit(&self) -> Option<&str> {
        match self {
            Self::Numeric { unit, .. } => unit.as_deref(),
            _ => None,
        }
    }

    /// Inspect optional literal display units on a multi-component color channel.
    #[must_use]
    pub fn get_component_units(&self) -> Option<&[Option<String>]> {
        match self {
            Self::Components { units, .. } => Some(units.as_slice()),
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
    use super::{ScaleChannel, SizeScale, WidthScale};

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
}
