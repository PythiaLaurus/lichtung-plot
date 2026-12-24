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

/// Built-in polygonal marker shapes (filled or hollow) with compact center-indexed
/// canonical geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuiltinPolygonShape {
    Square,
    Diamond,
    TriangleUp,
    TriangleDown,
    HollowSquare,
    HollowDiamond,
    HollowTriangleUp,
}

impl BuiltinPolygonShape {
    pub(crate) const fn is_hollow(self) -> bool {
        matches!(
            self,
            Self::HollowSquare | Self::HollowDiamond | Self::HollowTriangleUp
        )
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::Diamond => "diamond",
            Self::TriangleUp => "triangle_up",
            Self::TriangleDown => "triangle_down",
            Self::HollowSquare => "hollow_square",
            Self::HollowDiamond => "hollow_diamond",
            Self::HollowTriangleUp => "hollow_triangle_up",
        }
    }

    #[cfg(test)]
    pub(crate) const fn into_point_shape(self) -> PointShape {
        match self {
            Self::Square => PointShape::Square,
            Self::Diamond => PointShape::Diamond,
            Self::TriangleUp => PointShape::TriangleUp,
            Self::TriangleDown => PointShape::TriangleDown,
            Self::HollowSquare => PointShape::HollowSquare,
            Self::HollowDiamond => PointShape::HollowDiamond,
            Self::HollowTriangleUp => PointShape::HollowTriangleUp,
        }
    }

    /// Optical outer-radius scale factor for filled built-in polygonal markers
    /// relative to nominal radius `r`, matching their hollow counterparts.
    pub(crate) const fn filled_radius_scale(self) -> f64 {
        match self {
            Self::Square | Self::HollowSquare => PointShape::FILLED_SQUARE_HALF_SIDE_SCALE,
            Self::Diamond | Self::HollowDiamond => PointShape::FILLED_DIAMOND_AXIAL_SCALE,
            Self::TriangleUp | Self::TriangleDown | Self::HollowTriangleUp => {
                PointShape::FILLED_TRIANGLE_CIRCUMRADIUS_SCALE
            }
        }
    }

    /// Unit polygon vertices for filled built-in polygonal markers in math-style
    /// canvas coordinates (Y upward).
    pub(crate) const fn unit_vertices(self) -> &'static [(f64, f64)] {
        const HALF_SQRT_3: f64 = 0.866_025_403_784_438_6;
        const SQUARE: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        const DIAMOND: [(f64, f64); 4] = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)];
        const TRIANGLE_UP: [(f64, f64); 3] =
            [(0.0, 1.0), (-HALF_SQRT_3, -0.5), (HALF_SQRT_3, -0.5)];
        const TRIANGLE_DOWN: [(f64, f64); 3] =
            [(0.0, -1.0), (-HALF_SQRT_3, 0.5), (HALF_SQRT_3, 0.5)];
        match self {
            Self::Square | Self::HollowSquare => &SQUARE,
            Self::Diamond | Self::HollowDiamond => &DIAMOND,
            Self::TriangleUp | Self::HollowTriangleUp => &TRIANGLE_UP,
            Self::TriangleDown => &TRIANGLE_DOWN,
        }
    }
}

/// Built-in open-stroke marker shapes with compact center-indexed canonical geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuiltinOpenStrokeShape {
    Plus,
    Cross,
    Asterisk,
}

impl BuiltinOpenStrokeShape {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Plus => "plus",
            Self::Cross => "cross",
            Self::Asterisk => "asterisk",
        }
    }

    #[cfg(test)]
    pub(crate) const fn into_point_shape(self) -> PointShape {
        match self {
            Self::Plus => PointShape::Plus,
            Self::Cross => PointShape::Cross,
            Self::Asterisk => PointShape::Asterisk,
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
    /// Open stroke plus (`+`) marker with horizontal and vertical arms.
    Plus,
    /// Open stroke diagonal cross (`×`) marker at 45° and 135°.
    Cross,
    /// Open stroke six-spoke asterisk (`*`) marker at 90°, 30°, and 150°.
    Asterisk,
    /// Hollow circular ring marker (`○`).
    HollowCircle,
    /// Hollow axis-aligned square marker (`□`).
    HollowSquare,
    /// Hollow upward-pointing triangular marker (`△`).
    HollowTriangleUp,
    /// Hollow diamond marker (`◇`).
    HollowDiamond,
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

    /// Whether this built-in marker is rendered purely as a category-colored
    /// stroke (no interior fill and no backdrop-colored `PointOutline` halo).
    pub(crate) const fn is_stroke_only(&self) -> bool {
        matches!(
            self,
            Self::Plus
                | Self::Cross
                | Self::Asterisk
                | Self::HollowCircle
                | Self::HollowSquare
                | Self::HollowTriangleUp
                | Self::HollowDiamond
        )
    }

    /// Whether this built-in marker consists of open line strokes.
    pub(crate) const fn is_open_stroke(&self) -> bool {
        matches!(self, Self::Plus | Self::Cross | Self::Asterisk)
    }

    /// Optical half-side scale (`0.90 r`) for `Square` and `HollowSquare`
    /// outer extent, matching `Circle` area (`3.24 r²` vs `3.14 r²`).
    pub(crate) const FILLED_SQUARE_HALF_SIDE_SCALE: f64 = 0.90;

    /// Optical axial half-extent scale (`1.20 r`) for `Diamond` and
    /// `HollowDiamond` outer extent (`2.88 r²` filled area).
    pub(crate) const FILLED_DIAMOND_AXIAL_SCALE: f64 = 1.20;

    /// Optical circumradius scale (`1.35 r`) for `TriangleUp`, `TriangleDown`,
    /// and `HollowTriangleUp` outer extent (height `2.025 r` matching circle
    /// diameter `2.0 r`).
    pub(crate) const FILLED_TRIANGLE_CIRCUMRADIUS_SCALE: f64 = 1.35;

    /// Canonical stroke width (CSS px) for built-in open and hollow markers.
    /// Returns `0.0` when `radius <= 0.0` or non-finite.
    pub(crate) fn builtin_stroke_width(radius: f64) -> f64 {
        if !radius.is_finite() || radius <= 0.0 {
            0.0
        } else {
            (0.30 * radius).max(1.5)
        }
    }

    /// Centerline radius (CSS px) for `HollowCircle`, inset so its outer
    /// contour matches `Circle` at radius `r` while remaining visibly hollow.
    pub(crate) fn hollow_circle_centerline_radius(radius: f64) -> f64 {
        if !radius.is_finite() || radius <= 0.0 {
            return 0.0;
        }
        let w = Self::builtin_stroke_width(radius);
        (radius - 0.5 * w).max(0.5 * radius)
    }

    /// Centerline half-side (CSS px) for `HollowSquare`, inset so its mitered
    /// outer contour matches `Square` at half-side `0.90 r`.
    pub(crate) fn hollow_square_half_side(radius: f64) -> f64 {
        if !radius.is_finite() || radius <= 0.0 {
            return 0.0;
        }
        let w = Self::builtin_stroke_width(radius);
        (Self::FILLED_SQUARE_HALF_SIDE_SCALE * radius - 0.5 * w).max(0.5 * radius)
    }

    /// Centerline axial half-extent (CSS px) for `HollowDiamond`, inset so its
    /// mitered outer contour matches `Diamond` at axial extent `1.20 r`.
    pub(crate) fn hollow_diamond_axial(radius: f64) -> f64 {
        if !radius.is_finite() || radius <= 0.0 {
            return 0.0;
        }
        let w = Self::builtin_stroke_width(radius);
        (Self::FILLED_DIAMOND_AXIAL_SCALE * radius - w * std::f64::consts::FRAC_1_SQRT_2)
            .max(0.5 * radius)
    }

    /// Centerline circumradius (CSS px) for `HollowTriangleUp`, inset so its
    /// mitered outer contour matches `TriangleUp` at circumradius `1.35 r` and
    /// stays visibly hollow at `r = 3..4 px`.
    pub(crate) fn hollow_triangle_up_circumradius(radius: f64) -> f64 {
        if !radius.is_finite() || radius <= 0.0 {
            return 0.0;
        }
        let w = Self::builtin_stroke_width(radius);
        (Self::FILLED_TRIANGLE_CIRCUMRADIUS_SCALE * radius - w).max(0.55 * radius)
    }

    pub(crate) const fn builtin_polygon_shape(&self) -> Option<BuiltinPolygonShape> {
        match self {
            Self::Square => Some(BuiltinPolygonShape::Square),
            Self::Diamond => Some(BuiltinPolygonShape::Diamond),
            Self::TriangleUp => Some(BuiltinPolygonShape::TriangleUp),
            Self::TriangleDown => Some(BuiltinPolygonShape::TriangleDown),
            Self::HollowSquare => Some(BuiltinPolygonShape::HollowSquare),
            Self::HollowDiamond => Some(BuiltinPolygonShape::HollowDiamond),
            Self::HollowTriangleUp => Some(BuiltinPolygonShape::HollowTriangleUp),
            Self::Circle
            | Self::HollowCircle
            | Self::Plus
            | Self::Cross
            | Self::Asterisk
            | Self::Path(_) => None,
        }
    }

    pub(crate) const fn builtin_open_stroke_shape(&self) -> Option<BuiltinOpenStrokeShape> {
        match self {
            Self::Plus => Some(BuiltinOpenStrokeShape::Plus),
            Self::Cross => Some(BuiltinOpenStrokeShape::Cross),
            Self::Asterisk => Some(BuiltinOpenStrokeShape::Asterisk),
            Self::Circle
            | Self::Square
            | Self::Diamond
            | Self::TriangleUp
            | Self::TriangleDown
            | Self::HollowCircle
            | Self::HollowSquare
            | Self::HollowTriangleUp
            | Self::HollowDiamond
            | Self::Path(_) => None,
        }
    }

    /// Construct the canonical vector `Stroke` for a stroke-only built-in shape.
    pub(crate) fn builtin_vector_stroke(
        &self,
        color: crate::Color,
        radius: f64,
    ) -> Result<crate::style::Stroke, Error> {
        let width = Self::builtin_stroke_width(radius);
        let cap = if self.is_open_stroke() {
            crate::style::LineCap::Round
        } else {
            crate::style::LineCap::Butt
        };
        let join = if self.is_open_stroke() || matches!(self, Self::HollowCircle) {
            crate::style::LineJoin::Round
        } else {
            crate::style::LineJoin::Miter
        };
        crate::style::Stroke::new(color, width)?
            .cap(cap)
            .join(join)
            .miter_limit(crate::render::backend::POLYGON_MITER_LIMIT)
    }

    /// Complete CSS-space path for a built-in marker, or `None` for a custom path.
    pub(crate) fn builtin_path(
        &self,
        cx: f64,
        cy: f64,
        radius: f64,
    ) -> Result<Option<crate::elements::Path2D>, Error> {
        const HALF_SQRT_3: f64 = 0.866_025_403_784_438_6;
        match self {
            Self::Circle => crate::elements::Path2D::circle(cx, cy, radius).map(Some),
            Self::HollowCircle => {
                let rc = Self::hollow_circle_centerline_radius(radius);
                crate::elements::Path2D::circle(cx, cy, rc).map(Some)
            }
            Self::Square | Self::Diamond | Self::TriangleUp | Self::TriangleDown => {
                let shape = self.builtin_polygon_shape().expect("filled polygon shape");
                let scale = radius * shape.filled_radius_scale();
                let vertices = shape.unit_vertices();
                crate::elements::Path2D::from_points(
                    vertices
                        .iter()
                        .map(|&(x, y)| (cx + x * scale, cy - y * scale)),
                    true,
                )
                .map(Some)
            }
            Self::HollowSquare => {
                let h = Self::hollow_square_half_side(radius);
                crate::elements::Path2D::from_points(
                    [
                        (cx - h, cy + h),
                        (cx + h, cy + h),
                        (cx + h, cy - h),
                        (cx - h, cy - h),
                    ],
                    true,
                )
                .map(Some)
            }
            Self::HollowDiamond => {
                let a = Self::hollow_diamond_axial(radius);
                crate::elements::Path2D::from_points(
                    [(cx, cy - a), (cx + a, cy), (cx, cy + a), (cx - a, cy)],
                    true,
                )
                .map(Some)
            }
            Self::HollowTriangleUp => {
                let rc = Self::hollow_triangle_up_circumradius(radius);
                let dx = HALF_SQRT_3 * rc;
                let hy = 0.5 * rc;
                crate::elements::Path2D::from_points(
                    [(cx, cy - rc), (cx - dx, cy + hy), (cx + dx, cy + hy)],
                    true,
                )
                .map(Some)
            }
            Self::Plus => crate::elements::Path2D::new()
                .move_to(cx - radius, cy)?
                .line_to(cx + radius, cy)?
                .move_to(cx, cy - radius)?
                .line_to(cx, cy + radius)
                .map(Some),
            Self::Cross => {
                let d = radius * std::f64::consts::FRAC_1_SQRT_2;
                crate::elements::Path2D::new()
                    .move_to(cx - d, cy - d)?
                    .line_to(cx + d, cy + d)?
                    .move_to(cx - d, cy + d)?
                    .line_to(cx + d, cy - d)
                    .map(Some)
            }
            Self::Asterisk => {
                let dx = radius * HALF_SQRT_3;
                let hy = 0.5 * radius;
                crate::elements::Path2D::new()
                    .move_to(cx, cy - radius)?
                    .line_to(cx, cy + radius)?
                    .move_to(cx - dx, cy - hy)?
                    .line_to(cx + dx, cy + hy)?
                    .move_to(cx - dx, cy + hy)?
                    .line_to(cx + dx, cy - hy)
                    .map(Some)
            }
            Self::Path(_) => Ok(None),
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
