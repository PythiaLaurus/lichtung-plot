//! Line, interaction, and estimate-family display policies.

use crate::{style::LinePattern, Error, NumericValues};

/// Explicit drawable lower and upper bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bounds {
    pub(crate) lower: NumericValues,
    pub(crate) upper: NumericValues,
}

impl Bounds {
    /// Construct aligned drawable bounds.
    #[must_use]
    pub fn new(lower: NumericValues, upper: NumericValues) -> Self {
        Self { lower, upper }
    }

    /// Borrow the lower endpoints.
    #[must_use]
    pub const fn lower(&self) -> &NumericValues {
        &self.lower
    }

    /// Borrow the upper endpoints.
    #[must_use]
    pub const fn upper(&self) -> &NumericValues {
        &self.upper
    }
}

/// Closed owned input for a model-coefficient plot.
#[derive(Debug, Clone)]
pub struct CoefficientInput {
    pub(crate) values: NumericValues,
    pub(crate) bounds: Option<Bounds>,
}

impl CoefficientInput {
    /// Use one precomputed estimate per term without bounds.
    #[must_use]
    pub fn estimates(values: NumericValues) -> Self {
        Self {
            values,
            bounds: None,
        }
    }

    /// Use one precomputed estimate and explicit drawable bounds per term.
    #[must_use]
    pub fn estimates_with_intervals(values: NumericValues, bounds: Bounds) -> Self {
        Self {
            values,
            bounds: Some(bounds),
        }
    }

    pub(crate) const fn values(&self) -> &NumericValues {
        &self.values
    }

    pub(crate) const fn bounds(&self) -> Option<&Bounds> {
        self.bounds.as_ref()
    }
}

/// Closed text weights used by renderer-owned emphasis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextWeight {
    /// Ordinary body and axis text.
    #[default]
    Normal,
    /// Moderate emphasis.
    Semibold,
    /// Strong emphasis.
    Bold,
}

impl TextWeight {
    pub(crate) const fn svg_value(self) -> u16 {
        match self {
            Self::Normal => 400,
            Self::Semibold => 600,
            Self::Bold => 700,
        }
    }
}

/// Independent typography and clearance for exact significance marks.
///
/// An explicit default is 16 CSS pixels, Normal weight and an 8px gap. Omitting
/// the style lets the owning theme supply those properties instead.
/// ```
/// use lichtung_plot::{elements::SignificanceMarkStyle, text::TextWeight};
/// let style = SignificanceMarkStyle::default()
///     .font_size(18.0)?.weight(TextWeight::Semibold)?.gap(9.0)?;
/// assert_eq!(style.get_font_size(), 18.0);
/// assert_eq!(style.get_weight(), TextWeight::Semibold);
/// assert_eq!(style.get_gap(), 9.0);
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
///
/// Private fields prevent bypassing complete construction validation:
/// ```compile_fail
/// use lichtung_plot::elements::SignificanceMarkStyle;
/// let mut style = SignificanceMarkStyle::default();
/// style.gap = f64::NAN;
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignificanceMarkStyle {
    font_size: f64,
    weight: TextWeight,
    gap: f64,
}

impl SignificanceMarkStyle {
    /// Built-in values for an explicitly constructed default exact style.
    pub(crate) const DEFAULT: Self = Self {
        font_size: 16.0,
        weight: TextWeight::Normal,
        gap: 8.0,
    };

    /// Construct a validated mark style.
    pub fn new(font_size: f64, weight: TextWeight, gap: f64) -> Result<Self, Error> {
        Self {
            font_size,
            weight,
            gap,
        }
        .validate()
    }

    /// Replace the positive mark font size in CSS pixels.
    pub fn font_size(mut self, font_size: f64) -> Result<Self, Error> {
        self.font_size = font_size;
        self.validate()
    }

    /// Replace the mark font weight.
    pub fn weight(mut self, weight: TextWeight) -> Result<Self, Error> {
        self.weight = weight;
        self.validate()
    }

    /// Replace the finite nonnegative mark-to-data gap in CSS pixels.
    pub fn gap(mut self, gap: f64) -> Result<Self, Error> {
        self.gap = gap;
        self.validate()
    }

    fn validate(mut self) -> Result<Self, Error> {
        if !self.font_size.is_finite()
            || self.font_size <= 0.0
            || !self.gap.is_finite()
            || self.gap < 0.0
        {
            return Err(Error::Data(
                "significance mark style requires positive font size and finite nonnegative gap"
                    .into(),
            ));
        }
        if self.gap == 0.0 {
            self.gap = 0.0;
        }
        Ok(self)
    }

    /// Inspect the exact positive font size in CSS pixels.
    pub const fn get_font_size(&self) -> f64 {
        self.font_size
    }

    /// Inspect the exact font weight.
    pub const fn get_weight(&self) -> TextWeight {
        self.weight
    }

    /// Inspect the exact finite nonnegative gap in CSS pixels.
    pub const fn get_gap(&self) -> f64 {
        self.gap
    }
}

impl Default for SignificanceMarkStyle {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Confidence-band policy for a generated simple OLS regression plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RegressionBand {
    /// Draw the classical pointwise mean-response Student-t 95% confidence band.
    #[default]
    PointwiseMean95,
    /// Draw only the descriptive OLS fit and make no interval claim.
    Hidden,
}

impl RegressionBand {
    pub(crate) const fn legend_label(self) -> &'static str {
        match self {
            Self::PointwiseMean95 => "Pointwise 95% Student-t mean band",
            Self::Hidden => "Descriptive OLS fit (no band)",
        }
    }
}

/// Reference-line policy for a normal Q-Q plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QqLine {
    /// Draw the line through the theoretical and observed first and third quartiles.
    #[default]
    Quartiles,
    /// Draw the identity line `y = x`.
    Identity,
    /// Draw no reference line.
    Hidden,
}

/// Color and legend policy for source-ordered line paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinePathStyle {
    /// Retain neutral connectors and the existing observation-point behavior.
    #[default]
    Neutral,
    /// Color each complete path by its one categorical hue and emit line legend glyphs.
    Hue,
}

/// Built-in polygonal marker shapes with compact center-indexed canonical geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuiltinPolygonShape {
    Square,
    Diamond,
    TriangleUp,
    TriangleDown,
}

impl BuiltinPolygonShape {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::Diamond => "diamond",
            Self::TriangleUp => "triangle_up",
            Self::TriangleDown => "triangle_down",
        }
    }

    #[cfg(test)]
    pub(crate) const fn into_point_shape(self) -> PointShape {
        match self {
            Self::Square => PointShape::Square,
            Self::Diamond => PointShape::Diamond,
            Self::TriangleUp => PointShape::TriangleUp,
            Self::TriangleDown => PointShape::TriangleDown,
        }
    }

    /// Unit polygon vertices in math-style canvas coordinates (Y upward).
    pub(crate) const fn unit_vertices(self) -> &'static [(f64, f64)] {
        const HALF_SQRT_3: f64 = 0.866_025_403_784_438_6;
        const SQUARE: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        const DIAMOND: [(f64, f64); 4] = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)];
        const TRIANGLE_UP: [(f64, f64); 3] =
            [(0.0, 1.0), (-HALF_SQRT_3, -0.5), (HALF_SQRT_3, -0.5)];
        const TRIANGLE_DOWN: [(f64, f64); 3] =
            [(0.0, -1.0), (-HALF_SQRT_3, 0.5), (HALF_SQRT_3, 0.5)];
        match self {
            Self::Square => &SQUARE,
            Self::Diamond => &DIAMOND,
            Self::TriangleUp => &TRIANGLE_UP,
            Self::TriangleDown => &TRIANGLE_DOWN,
        }
    }
}

/// Closed or open point marker shapes (`03`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PointShape {
    /// Filled circular marker.
    #[default]
    Circle,
    /// Filled axis-aligned square marker.
    Square,
    /// Filled diamond marker with vertices at the four axial extents.
    Diamond,
    /// Filled upward-pointing triangular marker.
    TriangleUp,
    /// Filled downward-pointing triangular marker.
    TriangleDown,
    /// Custom vector path marker (multi-contour, holes, or open strokes).
    Path(Box<crate::elements::Path2D>),
}

impl PointShape {
    /// Construct a custom marker shape from a non-empty finite [`crate::elements::Path2D`].
    pub fn path(path: crate::elements::Path2D) -> Result<Self, Error> {
        if path.is_empty() {
            return Err(Error::Data(
                "PointShape::path requires a non-empty Path2D".into(),
            ));
        }
        Ok(Self::Path(Box::new(path)))
    }

    pub(crate) const fn builtin_polygon_shape(&self) -> Option<BuiltinPolygonShape> {
        match self {
            Self::Square => Some(BuiltinPolygonShape::Square),
            Self::Diamond => Some(BuiltinPolygonShape::Diamond),
            Self::TriangleUp => Some(BuiltinPolygonShape::TriangleUp),
            Self::TriangleDown => Some(BuiltinPolygonShape::TriangleDown),
            Self::Circle | Self::Path(_) => None,
        }
    }

    /// Unit polygon vertices for built-in polygonal markers in math-style
    /// canvas coordinates (Y upward), or `None` for circles and paths.
    pub(crate) fn builtin_polygon(&self) -> Option<&'static [(f64, f64)]> {
        self.builtin_polygon_shape()
            .map(BuiltinPolygonShape::unit_vertices)
    }

    /// Complete CSS-space path for a built-in marker, or `None` for a custom path.
    pub(crate) fn builtin_path(
        &self,
        cx: f64,
        cy: f64,
        radius: f64,
    ) -> Result<Option<crate::elements::Path2D>, Error> {
        if let Some(vertices) = self.builtin_polygon() {
            return crate::elements::Path2D::from_points(
                vertices
                    .iter()
                    .map(|&(x, y)| (cx + x * radius, cy - y * radius)),
                true,
            )
            .map(Some);
        }
        match self {
            Self::Circle => crate::elements::Path2D::circle(cx, cy, radius).map(Some),
            Self::Path(_) => Ok(None),
            Self::Square | Self::Diamond | Self::TriangleUp | Self::TriangleDown => {
                unreachable!("built-in polygon shapes are handled above")
            }
        }
    }
}

/// One exact point and connector style owned by an interaction group.
///
/// ```
/// use lichtung_plot::{plots::InteractionStyle, style::{LinePattern, PointShape}};
/// let style = InteractionStyle::new("Control")?
///     .point_shape(PointShape::TriangleUp)?
///     .line_pattern(LinePattern::Dashed)?;
/// assert_eq!(style.group(), "Control");
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{plots::InteractionStyle, style::PointShape};
/// let _ = InteractionStyle::new("Control").unwrap().shape(PointShape::TriangleUp);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractionStyle {
    group: String,
    shape: PointShape,
    pattern: LinePattern,
}

impl InteractionStyle {
    /// Construct a circle-and-solid style for one exact graphical group label.
    ///
    /// The raw selector must be nonempty, already trimmed and control-free.
    /// Its bytes, including interior whitespace, are retained for exact lookup.
    pub fn new(group: impl Into<String>) -> Result<Self, Error> {
        Self {
            group: group.into(),
            shape: PointShape::default(),
            pattern: LinePattern::default(),
        }
        .validate()
    }

    /// Select the point shape for this group.
    pub fn point_shape(mut self, shape: PointShape) -> Result<Self, Error> {
        self.shape = shape;
        self.validate()
    }

    /// Select the connector pattern for this group.
    pub fn line_pattern(mut self, pattern: LinePattern) -> Result<Self, Error> {
        self.pattern = pattern;
        self.validate()
    }

    fn validate(self) -> Result<Self, Error> {
        if self.group.is_empty()
            || self.group.trim() != self.group
            || self.group.chars().any(char::is_control)
        {
            return Err(Error::Data(
                "interaction style group must be nonempty, already trimmed, and contain no control characters".into(),
            ));
        }
        Ok(self)
    }

    /// Exact graphical group label that owns this style.
    #[must_use]
    pub fn group(&self) -> &str {
        &self.group
    }

    /// Configured point shape.
    #[must_use]
    pub const fn get_point_shape(&self) -> &PointShape {
        &self.shape
    }

    /// Configured connector pattern.
    #[must_use]
    pub const fn get_line_pattern(&self) -> &LinePattern {
        &self.pattern
    }
}

/// Typed availability of one aligned estimate row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstimateStatus {
    /// The row owns a complete finite estimate tuple.
    Estimated,
    /// The row owns no numeric estimate tuple and is displayed explicitly.
    NotEstimable,
}

pub use crate::coordinates::AxisScale;
