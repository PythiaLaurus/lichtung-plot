//! Complete vector stroke, fill paint, custom dash pattern, W3C blend mode,
//! multi-pass `PathEffect`, and `ArrowStyle` types.

use std::fmt::Write as _;

use crate::composition::ImageAsset;
use crate::coordinates::{Affine2D, Transform2D};
use crate::elements::path::{canon_bits, check_finite_pair};
use crate::elements::Element;
use crate::theme::paint::{Color, OpaqueColor};
use crate::{Error, Result};

/// Unit of lengths in a custom [`crate::style::LinePattern::Dashes`] declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum DashUnit {
    /// Absolute CSS pixels (default).
    #[default]
    Px,
    /// Multiples of the stroke width.
    LineWidth,
}

impl DashUnit {
    /// Canonical portable string name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::LineWidth => "line_width",
        }
    }

    /// Parse canonical `"px"` or `"line_width"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "px" => Ok(Self::Px),
            "line_width" => Ok(Self::LineWidth),
            _ => Err(Error::Data(
                format!("unknown dash unit {value:?}; expected \"px\" or \"line_width\"").into(),
            )),
        }
    }
}

/// Validated even-length custom dash cycle, normalized phase, unit, and optional gap paint.
#[derive(Debug, Clone)]
pub struct DashPattern {
    lengths: Vec<f64>,
    offset: f64,
    unit: DashUnit,
    gap_paint: Option<Box<Paint>>,
}

impl PartialEq for DashPattern {
    fn eq(&self, other: &Self) -> bool {
        self.lengths.len() == other.lengths.len()
            && self
                .lengths
                .iter()
                .zip(&other.lengths)
                .all(|(a, b)| canon_bits(*a) == canon_bits(*b))
            && canon_bits(self.offset) == canon_bits(other.offset)
            && self.unit == other.unit
            && self.gap_paint == other.gap_paint
    }
}
impl Eq for DashPattern {}

impl DashPattern {
    /// Validate a custom dash sequence and phase offset.
    ///
    /// Returns `Ok(None)` for an empty sequence (which normalizes to solid).
    /// Rejects negative/non-finite entries or non-empty all-zero cycles.
    /// Odd-length cycles are duplicated once; `offset` is wrapped into `[0, period)`.
    pub(crate) fn new(lengths: impl IntoIterator<Item = f64>, offset: f64) -> Result<Option<Self>> {
        if !offset.is_finite() {
            return Err(Error::Data(
                format!("dash offset must be finite; got {offset}").into(),
            ));
        }
        let mut raw = Vec::new();
        for len in lengths {
            if !len.is_finite() || len < 0.0 {
                return Err(Error::Data(
                    format!("dash length must be finite and non-negative; got {len}").into(),
                ));
            }
            raw.push(if len == 0.0 { 0.0 } else { len });
        }
        if raw.is_empty() {
            return Ok(None);
        }
        if raw.iter().all(|&v| v == 0.0) {
            return Err(Error::Data(
                "dash sequence cannot be all zero; pass an empty sequence for solid".into(),
            ));
        }
        if raw.len() % 2 != 0 {
            raw.extend_from_within(..);
        }
        let period: f64 = raw.iter().sum();
        if !period.is_finite() || period <= 0.0 {
            return Err(Error::Data(
                "dash pattern period must be positive and finite".into(),
            ));
        }
        let mut norm = offset.rem_euclid(period);
        if norm == 0.0 || (norm - period).abs() <= 1e-15 * period {
            norm = 0.0;
        }
        Ok(Some(Self {
            lengths: raw,
            offset: norm,
            unit: DashUnit::Px,
            gap_paint: None,
        }))
    }

    /// Even-length dash/gap sequence.
    #[must_use]
    pub fn lengths(&self) -> &[f64] {
        &self.lengths
    }

    /// Normalized phase offset in `[0, period)`.
    #[must_use]
    pub const fn offset(&self) -> f64 {
        self.offset
    }

    /// Unit of dash lengths and phase offset.
    #[must_use]
    pub const fn unit(&self) -> DashUnit {
        self.unit
    }

    /// Optional paint filling the dash gaps.
    #[must_use]
    pub fn gap_paint(&self) -> Option<&Paint> {
        self.gap_paint.as_deref()
    }

    /// Update the dash unit.
    #[must_use]
    pub const fn with_unit(mut self, unit: DashUnit) -> Self {
        self.unit = unit;
        self
    }

    /// Update the gap paint.
    #[must_use]
    pub fn with_gap_paint(mut self, paint: Paint) -> Self {
        self.gap_paint = Some(Box::new(paint));
        self
    }

    /// Sum of all entries in the even-length cycle.
    #[must_use]
    pub fn period(&self) -> f64 {
        self.lengths.iter().sum()
    }

    pub(crate) fn scaled(&self, stroke_width: f64) -> (impl Iterator<Item = f64> + '_, f64) {
        let scale = match self.unit {
            DashUnit::Px => 1.0,
            DashUnit::LineWidth => stroke_width.max(0.0),
        };
        (
            self.lengths.iter().map(move |&len| len * scale),
            self.offset * scale,
        )
    }

    /// Format SVG `stroke-dasharray` and `stroke-dashoffset` in CSS pixels for `stroke_width`.
    #[must_use]
    pub fn svg_for_width(&self, stroke_width: f64) -> (String, f64) {
        let (lengths, offset) = self.scaled(stroke_width);
        let mut s = String::new();
        for (i, scaled) in lengths.enumerate() {
            if i > 0 {
                s.push(' ');
            }
            let rounded = (scaled * 1e6).round() / 1e6;
            let _ = write!(s, "{rounded}");
        }
        (s, offset)
    }
}

/// Stroke endpoint cap style (`03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum LineCap {
    /// Flat cap ending exactly at the endpoint (default).
    #[default]
    Butt,
    /// Semicircular cap projecting by half the stroke width.
    Round,
    /// Square cap projecting by half the stroke width.
    Square,
}

impl LineCap {
    /// SVG `stroke-linecap` attribute value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Butt => "butt",
            Self::Round => "round",
            Self::Square => "square",
        }
    }

    /// Parse `"butt"`, `"round"`, or `"square"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "butt" => Ok(Self::Butt),
            "round" => Ok(Self::Round),
            "square" => Ok(Self::Square),
            _ => Err(Error::Data(
                format!("unknown line cap {value:?}; expected butt, round, or square").into(),
            )),
        }
    }
}

/// Stroke corner join style (`03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum LineJoin {
    /// Pointed corner clipped by `miter_limit` (default).
    #[default]
    Miter,
    /// Rounded corner.
    Round,
    /// Flattened bevel corner.
    Bevel,
}

impl LineJoin {
    /// SVG `stroke-linejoin` attribute value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Miter => "miter",
            Self::Round => "round",
            Self::Bevel => "bevel",
        }
    }

    /// Parse `"miter"`, `"round"`, or `"bevel"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "miter" => Ok(Self::Miter),
            "round" => Ok(Self::Round),
            "bevel" => Ok(Self::Bevel),
            _ => Err(Error::Data(
                format!("unknown line join {value:?}; expected miter, round, or bevel").into(),
            )),
        }
    }
}

/// Polygon and multi-contour path fill rule (`03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum FillRule {
    /// Non-zero winding rule (default).
    #[default]
    NonZero,
    /// Parity even-odd rule.
    EvenOdd,
}

impl FillRule {
    /// SVG `fill-rule` / `clip-rule` attribute value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NonZero => "nonzero",
            Self::EvenOdd => "evenodd",
        }
    }

    /// Parse `"nonzero"` or `"evenodd"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "nonzero" => Ok(Self::NonZero),
            "evenodd" => Ok(Self::EvenOdd),
            _ => Err(Error::Data(
                format!("unknown fill rule {value:?}; expected nonzero or evenodd").into(),
            )),
        }
    }
}

/// Gradient spread method outside `[0, 1]` (`03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum SpreadMode {
    /// Clamp to terminal stop colors (default).
    #[default]
    Pad,
    /// Tile periodically from `0` to `1`.
    Repeat,
    /// Mirror smoothly across boundaries.
    Reflect,
}

impl SpreadMode {
    /// SVG `spreadMethod` attribute value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pad => "pad",
            Self::Repeat => "repeat",
            Self::Reflect => "reflect",
        }
    }

    /// Parse `"pad"`, `"repeat"`, or `"reflect"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "pad" => Ok(Self::Pad),
            "repeat" => Ok(Self::Repeat),
            "reflect" => Ok(Self::Reflect),
            _ => Err(Error::Data(
                format!("unknown spread mode {value:?}; expected pad, repeat, or reflect").into(),
            )),
        }
    }
}

/// All 16 W3C Compositing and Blending Level 1 blend modes (`03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum BlendMode {
    /// Standard source-over blending (default).
    #[default]
    Normal,
    /// Multiply (`Cb * Cs`).
    Multiply,
    /// Screen (`Cb + Cs - Cb * Cs`).
    Screen,
    /// Overlay (`HardLight(Cs, Cb)`).
    Overlay,
    /// Darken (`min(Cb, Cs)`).
    Darken,
    /// Lighten (`max(Cb, Cs)`).
    Lighten,
    /// Color dodge.
    ColorDodge,
    /// Color burn.
    ColorBurn,
    /// Hard light.
    HardLight,
    /// Soft light.
    SoftLight,
    /// Difference (`|Cb - Cs|`).
    Difference,
    /// Exclusion (`Cb + Cs - 2 * Cb * Cs`).
    Exclusion,
    /// Non-separable Hue blend.
    Hue,
    /// Non-separable Saturation blend.
    Saturation,
    /// Non-separable Color blend.
    Color,
    /// Non-separable Luminosity blend.
    Luminosity,
}

impl BlendMode {
    /// CSS/SVG `mix-blend-mode` spelling (hyphenated).
    #[must_use]
    pub const fn svg_name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
            Self::Overlay => "overlay",
            Self::Darken => "darken",
            Self::Lighten => "lighten",
            Self::ColorDodge => "color-dodge",
            Self::ColorBurn => "color-burn",
            Self::HardLight => "hard-light",
            Self::SoftLight => "soft-light",
            Self::Difference => "difference",
            Self::Exclusion => "exclusion",
            Self::Hue => "hue",
            Self::Saturation => "saturation",
            Self::Color => "color",
            Self::Luminosity => "luminosity",
        }
    }

    /// Canonical snake_case API spelling.
    #[must_use]
    pub const fn api_name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
            Self::Overlay => "overlay",
            Self::Darken => "darken",
            Self::Lighten => "lighten",
            Self::ColorDodge => "color_dodge",
            Self::ColorBurn => "color_burn",
            Self::HardLight => "hard_light",
            Self::SoftLight => "soft_light",
            Self::Difference => "difference",
            Self::Exclusion => "exclusion",
            Self::Hue => "hue",
            Self::Saturation => "saturation",
            Self::Color => "color",
            Self::Luminosity => "luminosity",
        }
    }

    /// Parse canonical snake_case API spelling (strict — rejects hyphenated names unless via `parse_svg`).
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "normal" => Ok(Self::Normal),
            "multiply" => Ok(Self::Multiply),
            "screen" => Ok(Self::Screen),
            "overlay" => Ok(Self::Overlay),
            "darken" => Ok(Self::Darken),
            "lighten" => Ok(Self::Lighten),
            "color_dodge" => Ok(Self::ColorDodge),
            "color_burn" => Ok(Self::ColorBurn),
            "hard_light" => Ok(Self::HardLight),
            "soft_light" => Ok(Self::SoftLight),
            "difference" => Ok(Self::Difference),
            "exclusion" => Ok(Self::Exclusion),
            "hue" => Ok(Self::Hue),
            "saturation" => Ok(Self::Saturation),
            "color" => Ok(Self::Color),
            "luminosity" => Ok(Self::Luminosity),
            _ => Err(Error::Data(format!("unknown blend mode {value:?}").into())),
        }
    }
}

/// Group compositing isolation policy (`03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum Isolation {
    /// Isolate automatically when group opacity `< 1` or blend mode is non-normal.
    #[default]
    Auto,
    /// Always create an isolated offscreen compositing group.
    Isolate,
}

impl Isolation {
    /// Canonical string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Isolate => "isolate",
        }
    }

    /// Parse `"auto"` or `"isolate"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "auto" => Ok(Self::Auto),
            "isolate" => Ok(Self::Isolate),
            _ => Err(Error::Data(
                format!("unknown isolation {value:?}; expected auto or isolate").into(),
            )),
        }
    }
}

/// Tri-state fixed style directive distinguishing inheritance/unset, explicit
/// structural removal (`Disabled` / Python `False`), and an explicit value (`02` / `03`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StyleOverride<T> {
    /// Inherit from parent declaration or theme (Python `None`).
    #[default]
    Inherited,
    /// Explicitly disable an optional stroke or fill (Python `False`).
    Disabled,
    /// Apply an explicit value.
    Set(T),
}

impl<T> From<T> for StyleOverride<T> {
    fn from(value: T) -> Self {
        Self::Set(value)
    }
}

/// Coordinate space in which a [`Stroke`] width and dash lengths are measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum StrokeSpace {
    /// Final CSS-pixel screen space (default).
    #[default]
    Screen,
    /// Element's local coordinate space before non-uniform affine scaling.
    Local,
}

/// One validated color stop inside a linear or radial gradient [`Paint`].
#[derive(Debug, Clone, Copy)]
pub struct ColorStop {
    offset: f64,
    color: Color,
}

impl PartialEq for ColorStop {
    fn eq(&self, other: &Self) -> bool {
        canon_bits(self.offset) == canon_bits(other.offset) && self.color == other.color
    }
}
impl Eq for ColorStop {}

impl ColorStop {
    /// Construct a gradient stop with finite `offset` in `[0.0, 1.0]`.
    pub fn new(offset: f64, color: Color) -> Result<Self> {
        if !offset.is_finite() || !(0.0..=1.0).contains(&offset) {
            return Err(Error::Data(
                format!("gradient stop offset must be finite and in [0, 1]; got {offset}").into(),
            ));
        }
        Ok(Self {
            offset: if offset == 0.0 { 0.0 } else { offset },
            color,
        })
    }

    pub(crate) fn scale_alpha(&mut self, factor: f64) {
        self.color = self
            .color
            .with_alpha((self.color.get_alpha() * factor).clamp(0.0, 1.0));
    }

    /// Stop position in `[0, 1]`.
    #[must_use]
    pub const fn offset(self) -> f64 {
        self.offset
    }

    /// Stop RGBA color (retaining alpha).
    #[must_use]
    pub const fn color(self) -> Color {
        self.color
    }
}

fn validate_stops(stops: impl IntoIterator<Item = ColorStop>) -> Result<Vec<ColorStop>> {
    let list: Vec<ColorStop> = stops.into_iter().collect();
    if list.is_empty() {
        return Err(Error::Data(
            "gradient paint requires at least one color stop".into(),
        ));
    }
    for pair in list.windows(2) {
        if pair[1].offset < pair[0].offset {
            return Err(Error::Data(
                format!(
                    "gradient stop offsets must be non-decreasing; got {} after {}",
                    pair[1].offset, pair[0].offset
                )
                .into(),
            ));
        }
    }
    Ok(list)
}

/// Coordinate space of gradient control points (`03`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PaintSpace {
    /// Normalized `[0, 1] × [0, 1]` object bounding box (default).
    #[default]
    ObjectBoundingBox,
    /// Explicit coordinate mapping resolved in CSS pixels.
    Coordinates(Box<Transform2D>),
}

/// Linear gradient paint parameters.
#[derive(Debug, Clone)]
pub struct LinearPaint {
    /// Start point `(x1, y1)`.
    pub start: (f64, f64),
    /// End point `(x2, y2)`.
    pub end: (f64, f64),
    /// Ordered non-decreasing stops in `[0, 1]` (duplicates allow hard edges).
    pub stops: Vec<ColorStop>,
    /// Spread mode beyond `[0, 1]`.
    pub spread: SpreadMode,
    /// Gradient coordinate space.
    pub space: PaintSpace,
    /// Optional affine material transform.
    pub transform: Option<Affine2D>,
}

impl PartialEq for LinearPaint {
    fn eq(&self, other: &Self) -> bool {
        canon_bits(self.start.0) == canon_bits(other.start.0)
            && canon_bits(self.start.1) == canon_bits(other.start.1)
            && canon_bits(self.end.0) == canon_bits(other.end.0)
            && canon_bits(self.end.1) == canon_bits(other.end.1)
            && self.stops == other.stops
            && self.spread == other.spread
            && self.space == other.space
            && self.transform == other.transform
    }
}
impl Eq for LinearPaint {}

/// Radial gradient paint parameters.
#[derive(Debug, Clone)]
pub struct RadialPaint {
    /// Outer circle center `(cx, cy)`.
    pub center: (f64, f64),
    /// Positive outer radius.
    pub radius: f64,
    /// Optional focal point `(fx, fy)`.
    pub focal: Option<(f64, f64)>,
    /// Ordered non-decreasing stops in `[0, 1]`.
    pub stops: Vec<ColorStop>,
    /// Spread mode beyond `radius`.
    pub spread: SpreadMode,
    /// Gradient coordinate space.
    pub space: PaintSpace,
    /// Optional affine material transform.
    pub transform: Option<Affine2D>,
}

impl PartialEq for RadialPaint {
    fn eq(&self, other: &Self) -> bool {
        canon_bits(self.center.0) == canon_bits(other.center.0)
            && canon_bits(self.center.1) == canon_bits(other.center.1)
            && canon_bits(self.radius) == canon_bits(other.radius)
            && self.focal.map(|(x, y)| (canon_bits(x), canon_bits(y)))
                == other.focal.map(|(x, y)| (canon_bits(x), canon_bits(y)))
            && self.stops == other.stops
            && self.spread == other.spread
            && self.space == other.space
            && self.transform == other.transform
    }
}
impl Eq for RadialPaint {}

/// Parallel-line hatch pattern paint parameters (`03`).
#[derive(Debug, Clone)]
pub struct HatchPaint {
    /// Hatch line angle in degrees.
    pub angle: f64,
    /// Positive line spacing in CSS pixels.
    pub spacing: f64,
    /// Positive hatch line width in CSS pixels.
    pub width: f64,
    /// Hatch line color.
    pub color: Color,
    /// Optional background color filling spaces between hatch lines.
    pub background: Option<Color>,
    /// Pattern origin `(x, y)` in CSS pixels.
    pub origin: (f64, f64),
}

impl PartialEq for HatchPaint {
    fn eq(&self, other: &Self) -> bool {
        canon_bits(self.angle) == canon_bits(other.angle)
            && canon_bits(self.spacing) == canon_bits(other.spacing)
            && canon_bits(self.width) == canon_bits(other.width)
            && self.color == other.color
            && self.background == other.background
            && canon_bits(self.origin.0) == canon_bits(other.origin.0)
            && canon_bits(self.origin.1) == canon_bits(other.origin.1)
    }
}
impl Eq for HatchPaint {}

/// Source content repeated inside a [`TilePaint`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum TileSource {
    /// Fixed local image asset.
    Image(ImageAsset),
    /// Local vector geometry, subject to the limits of [`Paint::tile_element`].
    Element(Box<Element>),
}

impl PartialEq for TileSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Image(a), Self::Image(b)) => a.same_asset(b),
            (Self::Element(a), Self::Element(b)) => a.content_eq(b),
            _ => false,
        }
    }
}
impl Eq for TileSource {}

/// Tiling image or vector element pattern paint (`03`).
#[derive(Debug, Clone)]
pub struct TilePaint {
    /// Repeated cell content.
    pub source: TileSource,
    /// Positive tile cell `(width, height)` in CSS pixels.
    pub size: (f64, f64),
    /// Pattern origin `(x, y)` in CSS pixels.
    pub origin: (f64, f64),
    /// Optional affine material transform.
    pub transform: Option<Affine2D>,
}

impl PartialEq for TilePaint {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
            && canon_bits(self.size.0) == canon_bits(other.size.0)
            && canon_bits(self.size.1) == canon_bits(other.size.1)
            && canon_bits(self.origin.0) == canon_bits(other.origin.0)
            && canon_bits(self.origin.1) == canon_bits(other.origin.1)
            && self.transform == other.transform
    }
}
impl Eq for TilePaint {}

/// Unified vector fill and stroke paint (`03`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Paint {
    /// Solid RGBA color.
    Solid(Color),
    /// Linear color gradient.
    Linear(LinearPaint),
    /// Radial color gradient.
    Radial(RadialPaint),
    /// Repeating line hatch pattern.
    Hatch(HatchPaint),
    /// Repeating image or element tile pattern.
    Tile(TilePaint),
}

impl From<Color> for Paint {
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

impl From<OpaqueColor> for Paint {
    fn from(color: OpaqueColor) -> Self {
        Self::Solid(color.into())
    }
}

impl Paint {
    /// Solid RGBA paint.
    #[must_use]
    pub const fn solid(color: Color) -> Self {
        Self::Solid(color)
    }

    /// Linear gradient paint with ordered stops in `[0, 1]`.
    pub fn linear(
        start: (f64, f64),
        end: (f64, f64),
        stops: impl IntoIterator<Item = ColorStop>,
    ) -> Result<Self> {
        let start = check_finite_pair(start, "linear gradient start")?;
        let end = check_finite_pair(end, "linear gradient end")?;
        let stops = validate_stops(stops)?;
        Ok(Self::Linear(LinearPaint {
            start,
            end,
            stops,
            spread: SpreadMode::Pad,
            space: PaintSpace::ObjectBoundingBox,
            transform: None,
        }))
    }

    /// Radial gradient paint with positive radius and ordered stops in `[0, 1]`.
    pub fn radial(
        center: (f64, f64),
        radius: f64,
        stops: impl IntoIterator<Item = ColorStop>,
    ) -> Result<Self> {
        let center = check_finite_pair(center, "radial gradient center")?;
        if !radius.is_finite() || radius <= 0.0 {
            return Err(Error::Data(
                format!("radial gradient radius must be positive and finite; got {radius}").into(),
            ));
        }
        let stops = validate_stops(stops)?;
        Ok(Self::Radial(RadialPaint {
            center,
            radius,
            focal: None,
            stops,
            spread: SpreadMode::Pad,
            space: PaintSpace::ObjectBoundingBox,
            transform: None,
        }))
    }

    /// Parallel-line hatch pattern paint (`spacing > 0`, `width > 0`).
    pub fn hatch(angle: f64, spacing: f64, width: f64, color: Color) -> Result<Self> {
        if !angle.is_finite() {
            return Err(Error::Data(
                format!("hatch angle must be finite; got {angle}").into(),
            ));
        }
        if !spacing.is_finite() || spacing <= 0.0 {
            return Err(Error::Data(
                format!("hatch spacing must be positive and finite; got {spacing}").into(),
            ));
        }
        if !width.is_finite() || width <= 0.0 {
            return Err(Error::Data(
                format!("hatch width must be positive and finite; got {width}").into(),
            ));
        }
        Ok(Self::Hatch(HatchPaint {
            angle,
            spacing,
            width,
            color,
            background: None,
            origin: (0.0, 0.0),
        }))
    }

    /// Repeating tile pattern from a fixed [`ImageAsset`].
    pub fn tile_image(asset: ImageAsset, size: (f64, f64)) -> Result<Self> {
        let size = check_tile_size(size)?;
        Ok(Self::Tile(TilePaint {
            source: TileSource::Image(asset),
            size,
            origin: (0.0, 0.0),
            transform: None,
        }))
    }

    /// Repeating tile pattern from local vector geometry.
    ///
    /// Cells support paths, rectangles, polygons, explicit points, lines,
    /// segments, arcs, curves, ribbons and groups of these shapes. Use local
    /// transforms for group placement. The cell clips the resulting paths.
    /// Rendering fails if a visible child needs unsupported content such as
    /// live text, images, child clips, non-normal blends, arrows or effects.
    /// Element and group opacity apply once to their combined ink.
    /// For lettering, position a [`crate::Text::outline`] path in the cell.
    /// For an image cell, use [`Self::tile_image`].
    pub fn tile_element(element: Element, size: (f64, f64)) -> Result<Self> {
        let size = check_tile_size(size)?;
        Ok(Self::Tile(TilePaint {
            source: TileSource::Element(Box::new(element)),
            size,
            origin: (0.0, 0.0),
            transform: None,
        }))
    }

    /// Set the spread mode on a linear or radial gradient paint.
    pub fn spread(self, spread: SpreadMode) -> Result<Self> {
        match self {
            Self::Linear(mut g) => {
                g.spread = spread;
                Ok(Self::Linear(g))
            }
            Self::Radial(mut g) => {
                g.spread = spread;
                Ok(Self::Radial(g))
            }
            _ => Err(Error::Data(
                "spread mode is only valid on linear or radial gradient Paint".into(),
            )),
        }
    }

    /// Set the coordinate space on a linear or radial gradient paint.
    pub fn space(self, space: PaintSpace) -> Result<Self> {
        match self {
            Self::Linear(mut g) => {
                g.space = space;
                Ok(Self::Linear(g))
            }
            Self::Radial(mut g) => {
                g.space = space;
                Ok(Self::Radial(g))
            }
            _ => Err(Error::Data(
                "paint space is only valid on linear or radial gradient Paint".into(),
            )),
        }
    }

    /// Attach an affine material transform on gradient or tile paint.
    pub fn transform(self, affine: Affine2D) -> Result<Self> {
        match self {
            Self::Linear(mut g) => {
                g.transform = Some(affine);
                Ok(Self::Linear(g))
            }
            Self::Radial(mut g) => {
                g.transform = Some(affine);
                Ok(Self::Radial(g))
            }
            Self::Tile(mut t) => {
                t.transform = Some(affine);
                Ok(Self::Tile(t))
            }
            _ => Err(Error::Data(
                "paint transform is only valid on linear, radial, or tile Paint".into(),
            )),
        }
    }

    /// Set background fill color on a [`Paint::Hatch`].
    pub fn background(self, color: Color) -> Result<Self> {
        match self {
            Self::Hatch(mut h) => {
                h.background = Some(color);
                Ok(Self::Hatch(h))
            }
            _ => Err(Error::Data(
                "background color is only valid on Paint::Hatch".into(),
            )),
        }
    }

    /// Set pattern origin `(x, y)` on a hatch or tile paint.
    pub fn origin(self, origin: (f64, f64)) -> Result<Self> {
        let origin = check_finite_pair(origin, "pattern origin")?;
        match self {
            Self::Hatch(mut h) => {
                h.origin = origin;
                Ok(Self::Hatch(h))
            }
            Self::Tile(mut t) => {
                t.origin = origin;
                Ok(Self::Tile(t))
            }
            _ => Err(Error::Data(
                "pattern origin is only valid on hatch or tile Paint".into(),
            )),
        }
    }

    /// Set the spacing on a [`Paint::Hatch`].
    pub fn hatch_spacing(self, spacing: f64) -> Result<Self> {
        if !spacing.is_finite() || spacing <= 0.0 {
            return Err(Error::Data(
                format!("hatch spacing must be positive and finite; got {spacing}").into(),
            ));
        }
        match self {
            Self::Hatch(mut h) => {
                h.spacing = spacing;
                Ok(Self::Hatch(h))
            }
            _ => Err(Error::Data(
                "hatch spacing is only valid on Paint::Hatch".into(),
            )),
        }
    }

    /// True if this paint is a [`Paint::Hatch`].
    #[must_use]
    pub const fn is_hatch(&self) -> bool {
        matches!(self, Self::Hatch(_))
    }

    /// Extract solid color when `self` is [`Paint::Solid`].
    #[must_use]
    pub const fn as_solid(&self) -> Option<Color> {
        match self {
            Self::Solid(c) => Some(*c),
            _ => None,
        }
    }

    /// True if this paint references a non-portable element callback or normalization function.
    #[must_use]
    pub(crate) fn has_custom_callback(&self) -> bool {
        match self {
            Self::Tile(tile) => match &tile.source {
                TileSource::Element(el) => el.has_custom_callback(),
                TileSource::Image(_) => false,
            },
            _ => false,
        }
    }

    /// True if this paint produces strictly zero ink everywhere.
    #[must_use]
    pub fn is_fully_transparent(&self) -> bool {
        match self {
            Self::Solid(c) => c.get_alpha() <= 0.0,
            Self::Linear(g) => g.stops.iter().all(|s| s.color.get_alpha() <= 0.0),
            Self::Radial(g) => g.stops.iter().all(|s| s.color.get_alpha() <= 0.0),
            Self::Hatch(h) => {
                h.color.get_alpha() <= 0.0 && h.background.is_none_or(|b| b.get_alpha() <= 0.0)
            }
            Self::Tile(_) => false,
        }
    }
}

fn check_tile_size(size: (f64, f64)) -> Result<(f64, f64)> {
    if size.0.is_finite() && size.1.is_finite() && size.0 > 0.0 && size.1 > 0.0 {
        Ok(size)
    } else {
        Err(Error::Data(
            format!(
                "tile size must be positive and finite; got ({}, {})",
                size.0, size.1
            )
            .into(),
        ))
    }
}

/// Complete vector stroke specification (`03`).
#[derive(Debug, Clone)]
pub struct Stroke {
    paint: Paint,
    width: f64,
    pattern: crate::style::LinePattern,
    cap: LineCap,
    join: LineJoin,
    miter_limit: f64,
    space: StrokeSpace,
}

impl Stroke {
    pub(crate) fn has_custom_callback(&self) -> bool {
        self.paint.has_custom_callback()
            || self
                .pattern
                .get_gap_paint()
                .is_some_and(Paint::has_custom_callback)
    }
}

impl PartialEq for Stroke {
    fn eq(&self, other: &Self) -> bool {
        self.paint == other.paint
            && canon_bits(self.width) == canon_bits(other.width)
            && self.pattern == other.pattern
            && self.cap == other.cap
            && self.join == other.join
            && canon_bits(self.miter_limit) == canon_bits(other.miter_limit)
            && self.space == other.space
    }
}
impl Eq for Stroke {}

impl Stroke {
    /// Construct a validated solid stroke (`cap = Butt`, `join = Miter`, `miter_limit = 4.0`).
    pub fn new(paint: impl Into<Paint>, width: f64) -> Result<Self> {
        if !width.is_finite() || width < 0.0 {
            return Err(Error::Data(
                format!("stroke width must be finite and non-negative; got {width}").into(),
            ));
        }
        Ok(Self {
            paint: paint.into(),
            width: if width == 0.0 { 0.0 } else { width },
            pattern: crate::style::LinePattern::Solid,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            space: StrokeSpace::Screen,
        })
    }

    /// Replace the stroke paint.
    #[must_use]
    pub fn paint(mut self, paint: impl Into<Paint>) -> Self {
        self.paint = paint.into();
        self
    }

    /// Replace the stroke width (`>= 0`, finite).
    pub fn width(mut self, width: f64) -> Result<Self> {
        if !width.is_finite() || width < 0.0 {
            return Err(Error::Data(
                format!("stroke width must be finite and non-negative; got {width}").into(),
            ));
        }
        self.width = if width == 0.0 { 0.0 } else { width };
        Ok(self)
    }

    /// Set the stroke dash pattern.
    #[must_use]
    pub fn pattern(mut self, pattern: crate::style::LinePattern) -> Self {
        self.pattern = pattern;
        self
    }

    /// Set the stroke line cap.
    #[must_use]
    pub const fn cap(mut self, cap: LineCap) -> Self {
        self.cap = cap;
        self
    }

    /// Set the stroke line join.
    #[must_use]
    pub const fn join(mut self, join: LineJoin) -> Self {
        self.join = join;
        self
    }

    /// Set the miter limit (finite and `>= 1.0`).
    pub fn miter_limit(mut self, limit: f64) -> Result<Self> {
        if !limit.is_finite() || limit < 1.0 {
            return Err(Error::Data(
                format!("stroke miter_limit must be finite and >= 1.0; got {limit}").into(),
            ));
        }
        self.miter_limit = limit;
        Ok(self)
    }

    /// Set the stroke width measurement space (`Screen` or `Local`).
    #[must_use]
    pub const fn space(mut self, space: StrokeSpace) -> Self {
        self.space = space;
        self
    }

    /// Inspect stroke paint.
    #[must_use]
    pub const fn get_paint(&self) -> &Paint {
        &self.paint
    }

    /// Inspect stroke width.
    #[must_use]
    pub const fn get_width(&self) -> f64 {
        self.width
    }

    /// Inspect line pattern.
    #[must_use]
    pub const fn get_pattern(&self) -> &crate::style::LinePattern {
        &self.pattern
    }

    /// Inspect line cap.
    #[must_use]
    pub const fn get_cap(&self) -> LineCap {
        self.cap
    }

    /// Inspect line join.
    #[must_use]
    pub const fn get_join(&self) -> LineJoin {
        self.join
    }

    /// Inspect miter limit.
    #[must_use]
    pub const fn get_miter_limit(&self) -> f64 {
        self.miter_limit
    }

    /// Inspect stroke width space.
    #[must_use]
    pub const fn get_space(&self) -> StrokeSpace {
        self.space
    }

    /// True if width is zero or neither dash paint contributes ink.
    #[must_use]
    pub fn is_invisible(&self) -> bool {
        self.width <= 0.0
            || (self.paint.is_fully_transparent()
                && self
                    .pattern
                    .get_gap_paint()
                    .is_none_or(Paint::is_fully_transparent))
    }
}

/// One ordered drawing pass applied to a source element or collection (`03a`).
///
/// Collections execute effects in **pass-major** order: every member runs pass
/// 0 (e.g. shadow), then every member runs pass 1 (e.g. halo stroke), then
/// every member runs pass 2 (e.g. normal). Offsets are in CSS pixels (right/down positive).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum PathEffect {
    /// Draw the element with its own original fill and stroke.
    Normal,
    /// Hard-edge offset shadow matching the element's visible filled/stroked silhouette.
    Shadow {
        /// Shadow RGBA color.
        color: Color,
        /// Screen offset `(dx, dy)` in CSS pixels (right and down positive).
        offset: (f64, f64),
    },
    /// Extra stroke pass drawn along the source path (for halos / outlines).
    Stroke {
        /// Complete stroke style for this pass.
        stroke: Stroke,
        /// Screen offset `(dx, dy)` in CSS pixels (default `(0, 0)`).
        offset: (f64, f64),
    },
    /// Custom fill and/or stroke pass at an optional screen offset.
    Paint {
        /// Optional fill paint for this pass.
        fill: Option<Paint>,
        /// Optional stroke style for this pass.
        stroke: Option<Stroke>,
        /// Screen offset `(dx, dy)` in CSS pixels (default `(0, 0)`).
        offset: (f64, f64),
    },
}

impl PartialEq for PathEffect {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Normal, Self::Normal) => true,
            (
                Self::Shadow {
                    color: c1,
                    offset: o1,
                },
                Self::Shadow {
                    color: c2,
                    offset: o2,
                },
            ) => {
                c1 == c2
                    && canon_bits(o1.0) == canon_bits(o2.0)
                    && canon_bits(o1.1) == canon_bits(o2.1)
            }
            (
                Self::Stroke {
                    stroke: s1,
                    offset: o1,
                },
                Self::Stroke {
                    stroke: s2,
                    offset: o2,
                },
            ) => {
                s1 == s2
                    && canon_bits(o1.0) == canon_bits(o2.0)
                    && canon_bits(o1.1) == canon_bits(o2.1)
            }
            (
                Self::Paint {
                    fill: f1,
                    stroke: s1,
                    offset: o1,
                },
                Self::Paint {
                    fill: f2,
                    stroke: s2,
                    offset: o2,
                },
            ) => {
                f1 == f2
                    && s1 == s2
                    && canon_bits(o1.0) == canon_bits(o2.0)
                    && canon_bits(o1.1) == canon_bits(o2.1)
            }
            _ => false,
        }
    }
}
impl Eq for PathEffect {}

impl PathEffect {
    /// Normal pass using the source element's original paint.
    #[must_use]
    pub const fn normal() -> Self {
        Self::Normal
    }

    /// Hard-edge shadow pass at finite CSS-pixel offset `(dx, dy)` (right/down positive).
    pub fn shadow(color: Color, offset: (f64, f64)) -> Result<Self> {
        let offset = check_finite_pair(offset, "path effect shadow offset")?;
        Ok(Self::Shadow { color, offset })
    }

    /// Stroke pass with zero offset.
    #[must_use]
    pub const fn stroke(stroke: Stroke) -> Self {
        Self::Stroke {
            stroke,
            offset: (0.0, 0.0),
        }
    }

    /// Combined fill/stroke pass with zero offset.
    pub fn paint(fill: Option<Paint>, stroke: Option<Stroke>) -> Result<Self> {
        if fill.is_none() && stroke.is_none() {
            return Err(Error::Data(
                "PathEffect::paint requires at least one of fill or stroke".into(),
            ));
        }
        Ok(Self::Paint {
            fill,
            stroke,
            offset: (0.0, 0.0),
        })
    }

    /// Set a finite CSS-pixel offset `(dx, dy)` on `Shadow`, `Stroke`, or `Paint`.
    pub fn offset(self, offset: (f64, f64)) -> Result<Self> {
        let offset = check_finite_pair(offset, "path effect offset")?;
        match self {
            Self::Normal => Err(Error::Data(
                "PathEffect::Normal cannot carry a screen offset; use PathEffect::paint or shadow"
                    .into(),
            )),
            Self::Shadow { color, .. } => Ok(Self::Shadow { color, offset }),
            Self::Stroke { stroke, .. } => Ok(Self::Stroke { stroke, offset }),
            Self::Paint { fill, stroke, .. } => Ok(Self::Paint {
                fill,
                stroke,
                offset,
            }),
        }
    }

    /// Screen offset `(dx, dy)` in CSS pixels for this pass.
    #[must_use]
    pub const fn get_offset(&self) -> (f64, f64) {
        match *self {
            Self::Normal => (0.0, 0.0),
            Self::Shadow { offset, .. }
            | Self::Stroke { offset, .. }
            | Self::Paint { offset, .. } => offset,
        }
    }
}

/// Arrowhead geometry style (`03` / `27cb`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ArrowHead {
    /// No arrowhead.
    None,
    /// Open two-stroke chevron arrowhead.
    Open,
    /// Filled triangular arrowhead (default).
    #[default]
    Filled,
}

impl ArrowHead {
    /// Canonical string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Open => "open",
            Self::Filled => "filled",
        }
    }

    /// Parse `"none"`, `"open"`, or `"filled"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "none" => Ok(Self::None),
            "open" => Ok(Self::Open),
            "filled" => Ok(Self::Filled),
            _ => Err(Error::Data(
                format!("unknown arrow head {value:?}; expected none, open, or filled").into(),
            )),
        }
    }
}

/// Which declared endpoint(s) receive arrowheads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ArrowEnds {
    /// Declared terminal endpoint only (default).
    #[default]
    End,
    /// Declared starting endpoint only.
    Start,
    /// Both declared endpoints.
    Both,
}

impl ArrowEnds {
    /// Canonical string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::End => "end",
            Self::Start => "start",
            Self::Both => "both",
        }
    }

    /// Parse `"end"`, `"start"`, or `"both"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "end" => Ok(Self::End),
            "start" => Ok(Self::Start),
            "both" => Ok(Self::Both),
            _ => Err(Error::Data(
                format!("unknown arrow ends {value:?}; expected end, start, or both").into(),
            )),
        }
    }
}

/// Arrowhead dimensions and placement on open segments, paths, and curves (`27cb`).
#[derive(Debug, Clone, Copy)]
pub struct ArrowStyle {
    head: ArrowHead,
    ends: ArrowEnds,
    length_px: f64,
    width_px: f64,
}

impl Default for ArrowStyle {
    fn default() -> Self {
        Self {
            head: ArrowHead::Filled,
            ends: ArrowEnds::End,
            length_px: 8.0,
            width_px: 6.0,
        }
    }
}

impl PartialEq for ArrowStyle {
    fn eq(&self, other: &Self) -> bool {
        self.head == other.head
            && self.ends == other.ends
            && canon_bits(self.length_px) == canon_bits(other.length_px)
            && canon_bits(self.width_px) == canon_bits(other.width_px)
    }
}
impl Eq for ArrowStyle {}

impl ArrowStyle {
    /// Construct a validated arrow style (positive finite `length_px` and `width_px`).
    pub fn new(head: ArrowHead, ends: ArrowEnds, length_px: f64, width_px: f64) -> Result<Self> {
        if !length_px.is_finite() || length_px <= 0.0 {
            return Err(Error::Data(
                format!("arrow length_px must be positive and finite; got {length_px}").into(),
            ));
        }
        if !width_px.is_finite() || width_px <= 0.0 {
            return Err(Error::Data(
                format!("arrow width_px must be positive and finite; got {width_px}").into(),
            ));
        }
        Ok(Self {
            head,
            ends,
            length_px,
            width_px,
        })
    }

    /// Open chevron arrowhead at the declared end.
    #[must_use]
    pub fn open() -> Self {
        Self {
            head: ArrowHead::Open,
            ..Self::default()
        }
    }

    /// Filled triangular arrowhead at the declared end.
    #[must_use]
    pub fn filled() -> Self {
        Self::default()
    }

    /// Select arrowhead ends (`End`, `Start`, or `Both`).
    #[must_use]
    pub const fn ends(mut self, ends: ArrowEnds) -> Self {
        self.ends = ends;
        self
    }

    /// Arrowhead head kind.
    #[must_use]
    pub const fn get_head(self) -> ArrowHead {
        self.head
    }

    /// Arrowhead ends selector.
    #[must_use]
    pub const fn get_ends(self) -> ArrowEnds {
        self.ends
    }

    /// Arrowhead length in CSS pixels.
    #[must_use]
    pub const fn get_length_px(self) -> f64 {
        self.length_px
    }

    /// Arrowhead full base width in CSS pixels.
    #[must_use]
    pub const fn get_width_px(self) -> f64 {
        self.width_px
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::LinePattern;

    #[test]
    fn dash_pattern_normalizes_odd_cycles_negative_offset_and_rejects_zeros() {
        assert_eq!(LinePattern::dashes([], 0.0).unwrap(), LinePattern::Solid);
        assert!(LinePattern::dashes([0.0, 0.0], 0.0).is_err());
        assert!(LinePattern::dashes([-1.0, 2.0], 0.0).is_err());

        let odd = LinePattern::dashes([6.0, 2.0, 1.0], -1.0).unwrap();
        let dp = odd.dash_pattern().expect("custom dashes");
        assert_eq!(dp.lengths(), &[6.0, 2.0, 1.0, 6.0, 2.0, 1.0]);
        assert!((dp.offset() - 17.0).abs() < 1e-12);

        let lw = LinePattern::dashes([2.0, 1.0], 0.5)
            .unwrap()
            .dash_unit(DashUnit::LineWidth);
        let (arr, off) = lw.svg_dasharray_for_width(3.0).unwrap();
        assert_eq!(arr, "6 3");
        assert!((off - 1.5).abs() < 1e-12);
    }

    #[test]
    fn blend_modes_cover_all_16_w3c_names() {
        for (mode, name) in [
            (BlendMode::Normal, "normal"),
            (BlendMode::Multiply, "multiply"),
            (BlendMode::Screen, "screen"),
            (BlendMode::Overlay, "overlay"),
            (BlendMode::Darken, "darken"),
            (BlendMode::Lighten, "lighten"),
            (BlendMode::ColorDodge, "color_dodge"),
            (BlendMode::ColorBurn, "color_burn"),
            (BlendMode::HardLight, "hard_light"),
            (BlendMode::SoftLight, "soft_light"),
            (BlendMode::Difference, "difference"),
            (BlendMode::Exclusion, "exclusion"),
            (BlendMode::Hue, "hue"),
            (BlendMode::Saturation, "saturation"),
            (BlendMode::Color, "color"),
            (BlendMode::Luminosity, "luminosity"),
        ] {
            assert_eq!(mode.api_name(), name);
            assert_eq!(BlendMode::parse_str(name).unwrap(), mode);
            assert_eq!(mode.svg_name(), name.replace('_', "-"));
        }
    }
}
