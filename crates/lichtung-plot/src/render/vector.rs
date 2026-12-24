//! Canonical top-down CSS-pixel vector path, paint, and stroke operands shared
//! between `orchestrator`, `SvgSerializer`, and exact picking/extraction.

use crate::coordinates::Affine2D;
use crate::elements::Path2D;
use crate::style::{ColorStop, FillRule, LineCap, LineJoin, SpreadMode};
use crate::Color;
use std::sync::Arc;

/// Flat, balanced cell scopes. Apply an isolated opacity once to all its
/// children, including the separate fill and stroke of a single path.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TileOp<T> {
    Begin(f64),
    Draw(Vec<T>),
    End,
}

impl<T> TileOp<T> {
    pub(crate) fn drawing(ops: &mut Vec<Self>) -> &mut Vec<T> {
        if !matches!(ops.last(), Some(Self::Draw(_))) {
            ops.push(Self::Draw(Vec::new()));
        }
        let Some(Self::Draw(batch)) = ops.last_mut() else {
            unreachable!()
        };
        batch
    }
}

/// Resolved top-down SVG paint operand.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CanonicalSvgPaint {
    /// Solid RGBA paint.
    Solid(Color),
    /// Linear gradient (`user_space == false` -> `objectBoundingBox`).
    Linear {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        user_space: bool,
        spread: SpreadMode,
        stops: Vec<ColorStop>,
        transform: Option<Affine2D>,
    },
    /// Radial gradient (`user_space == false` -> `objectBoundingBox`).
    Radial {
        cx: f64,
        cy: f64,
        r: f64,
        fx: Option<f64>,
        fy: Option<f64>,
        user_space: bool,
        spread: SpreadMode,
        stops: Vec<ColorStop>,
        transform: Option<Affine2D>,
    },
    /// Repeating parallel-line hatch pattern in CSS pixels.
    Hatch {
        angle: f64,
        spacing: f64,
        width: f64,
        color: Color,
        background: Option<Color>,
        origin: (f64, f64),
        /// Optional affine applied outside the origin/angle pattern frame.
        transform: Option<Affine2D>,
    },
    /// Repeating tile pattern carrying either a sealed image or child vector paths.
    Tile {
        width: f64,
        height: f64,
        origin: (f64, f64),
        transform: Option<Affine2D>,
        image_resource: Option<std::sync::Arc<crate::composition::AssetView>>,
        paths: Vec<TileOp<CanonicalVectorPath>>,
    },
}

impl CanonicalSvgPaint {
    pub(crate) fn visible(&self) -> bool {
        match self {
            Self::Solid(c) => c.get_alpha() > 0.,
            Self::Linear { stops, .. } | Self::Radial { stops, .. } => {
                stops.iter().any(|s| s.color().get_alpha() > 0.)
            }
            Self::Hatch {
                color, background, ..
            } => color.get_alpha() > 0. || background.is_some_and(|c| c.get_alpha() > 0.),
            Self::Tile { .. } => true,
        }
    }

    /// Whether positive alpha extends across the entire painted geometry.
    pub(crate) fn covers_shape(&self) -> bool {
        match self {
            Self::Solid(c) => c.get_alpha() > 0.,
            Self::Linear { stops, .. } | Self::Radial { stops, .. } => {
                stops.iter().all(|s| s.color().get_alpha() > 0.)
            }
            Self::Hatch { background, .. } => background.is_some_and(|c| c.get_alpha() > 0.),
            Self::Tile { .. } => false,
        }
    }
}

/// Native dash lengths remain unrounded even when the SVG spelling
/// collapses two adjacent stations.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FrozenDashes {
    pub(crate) lengths: Arc<[f64]>,
    svg: Arc<str>,
}

impl FrozenDashes {
    pub(crate) fn resolve(pattern: &crate::style::LinePattern, width: f64) -> (Option<Self>, f64) {
        let Some((svg, offset)) = pattern.svg_dasharray_for_width(width) else {
            return (None, 0.);
        };
        let (lengths, _) = dash_cycle(pattern, width);
        (Some(Self::new(lengths, svg)), offset)
    }

    pub(crate) fn new(lengths: Vec<f64>, svg: String) -> Self {
        Self {
            lengths: lengths.into(),
            svg: svg.into(),
        }
    }
}

impl std::ops::Deref for FrozenDashes {
    type Target = str;
    fn deref(&self) -> &str {
        &self.svg
    }
}

impl std::fmt::Display for FrozenDashes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.svg)
    }
}

pub(crate) fn dash_cycle(pattern: &crate::style::LinePattern, width: f64) -> (Vec<f64>, f64) {
    use crate::style::LinePattern;
    match pattern {
        LinePattern::Solid => (Vec::new(), 0.),
        LinePattern::ShortDash => (vec![3., 2.], 0.),
        LinePattern::MediumDash => (vec![4., 3.], 0.),
        LinePattern::Dashed => (vec![5., 3.], 0.),
        LinePattern::Dashes(p) => {
            let (lengths, offset) = p.scaled(width);
            (lengths.collect(), offset)
        }
    }
}

/// Resolved top-down SVG stroke operand.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CanonicalSvgStroke {
    pub(crate) paint: CanonicalSvgPaint,
    pub(crate) width: f64,
    pub(crate) dasharray: Option<FrozenDashes>,
    pub(crate) dashoffset: f64,
    pub(crate) gap_paint: Option<CanonicalSvgPaint>,
    pub(crate) cap: LineCap,
    pub(crate) join: LineJoin,
    pub(crate) miter_limit: f64,
}

pub(crate) mod effect;
mod gap;
pub(crate) use gap::GapStroke;

/// Projected geometry is the source of truth. Keep the existing SVG spelling
/// for the writer and its device-specific rounding for ink and hit testing.
/// Clones across draw ops, clips and the final command stream share the data.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FrozenPath {
    pub(crate) native: Arc<Path2D>,
    pub(crate) svg: Arc<str>,
    printed: Printed,
    // Only the marker itself carries this identity, never its shadow or halo.
    pub(crate) is_marker: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Printed {
    Exact,
    SixDecimals,
    // A translated fragment rounds before and after translation.
    Positioned(Arc<Path2D>),
}

impl From<Path2D> for FrozenPath {
    fn from(path: Path2D) -> Self {
        Self {
            svg: path.to_svg_d().into(),
            native: Arc::new(path),
            is_marker: false,
            printed: Printed::SixDecimals,
        }
    }
}

impl FrozenPath {
    pub(crate) fn marker(path: Path2D) -> Self {
        Self {
            is_marker: true,
            ..path.into()
        }
    }

    pub(crate) fn exact(path: Path2D, svg: String) -> Self {
        Self {
            native: Arc::new(path),
            svg: svg.into(),
            is_marker: false,
            printed: Printed::Exact,
        }
    }

    pub(crate) fn positioned(path: Path2D, printed: Path2D, svg: String) -> Self {
        Self {
            native: Arc::new(path),
            svg: svg.into(),
            is_marker: false,
            printed: Printed::Positioned(Arc::new(printed)),
        }
    }

    pub(crate) fn printed(&self) -> std::borrow::Cow<'_, Path2D> {
        use std::borrow::Cow;
        match &self.printed {
            Printed::Exact => Cow::Borrowed(&self.native),
            Printed::SixDecimals => Cow::Owned(rounded(&self.native)),
            Printed::Positioned(p) => Cow::Borrowed(p),
        }
    }

    pub(crate) fn translated(&self, dx: f64, dy: f64) -> Self {
        if dx == 0. && dy == 0. {
            return self.clone();
        }
        let shift = |(x, y)| (x + dx, y + dy);
        let native = self.native.map_affine(shift);
        let printed = self.printed().map_affine(shift);
        Self {
            is_marker: self.is_marker,
            ..Self::positioned(native, rounded(&printed), printed.to_svg_d())
        }
    }
}

fn rounded(path: &Path2D) -> Path2D {
    use crate::elements::path::fmt_coord;
    path.map_affine(|(x, y)| (fmt_coord(x), fmt_coord(y)))
}

/// One resolved top-down CSS-pixel vector path with optional fill and stroke.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CanonicalVectorPath {
    pub(crate) contour: FrozenPath,
    pub(crate) fill: Option<CanonicalSvgPaint>,
    pub(crate) fill_rule: FillRule,
    pub(crate) stroke: Option<CanonicalSvgStroke>,
}

/// Inline top-down raster/SVG image placed by an authored `Element::image`.
#[derive(Debug, Clone)]
pub(crate) struct CanonicalInlineImage {
    pub(crate) resource: std::sync::Arc<crate::composition::AssetView>,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) pixelated: bool,
    /// Optional exact 2D affine mapping image-local `(0..width, 0..height)` to root CSS px
    /// (set for rotated/sheared/axis-swapped placements; `None` emits plain `<image x y width height/>`).
    pub(crate) transform: Option<Affine2D>,
    /// Optional immutable, callback-free pixel field enabling exact single-stage binary64
    /// sampling at arbitrary device resolution (`pixels()`, `encode("png")`, picking).
    pub(crate) deferred: Option<std::sync::Arc<super::pixel_field::FrozenPixelImage>>,
}

/// Parse an SVG `stroke-dasharray` string into a normalized even-length dash/gap cycle.
///
/// Follows SVG 1.1/2 rules: whitespace or comma delimited finite non-negative lengths;
/// odd-length sequences are duplicated once; empty, negative, non-finite, or zero-period
/// lists yield an empty `Vec` (rendered as a solid stroke).
pub(crate) fn parse_svg_dasharray(arr: &str) -> Vec<f64> {
    let mut parsed: Vec<f64> = arr
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|tok| !tok.is_empty())
        .filter_map(|tok| tok.parse::<f64>().ok())
        .collect();
    if parsed.is_empty() || parsed.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return Vec::new();
    }
    if !parsed.len().is_multiple_of(2) {
        let copy = parsed.clone();
        parsed.extend(copy);
    }
    let period: f64 = parsed.iter().sum();
    if period > 0.0 && period.is_finite() {
        parsed
    } else {
        Vec::new()
    }
}

/// tiny-skia-path 0.12 `dash_impl` limits the estimated number of
/// dash pairs in one native stroke, not the number of path elements.
pub(crate) const MAX_RASTER_DASHES: u32 = 1_000_000;

pub(crate) fn dash_demand(length: f64, cycle: &[f64]) -> f64 {
    let Ok(pairs) = u32::try_from(cycle.len() / 2) else {
        return f64::INFINITY;
    };
    (length * f64::from(pairs) / cycle.iter().sum::<f64>()).ceil()
}

pub(crate) fn check_dash_capacity(required: f64) -> crate::Result<()> {
    use crate::errors::{BudgetResource, Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
    use crate::Error;
    if required <= f64::from(MAX_RASTER_DASHES) {
        return Ok(());
    }
    if !required.is_finite() || required >= 2_f64.powi(128) {
        return Err(Error::Render("dash count is not representable".into()));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "finite nonnegative ceiling below 2^128"
    )]
    let required = required as u128;
    let kind = DiagnosticKind::BudgetExceeded {
        resource: BudgetResource::RasterDashes,
        required,
        limit: u128::from(MAX_RASTER_DASHES),
    };
    let diagnostic = Diagnostic::new(
        kind,
        format!("dash demand {required} exceeds raster capacity {MAX_RASTER_DASHES}"),
    );
    let phase = crate::operation::current_phase().unwrap_or(OperationPhase::Layout);
    Err(Error::Render(
        diagnostic.with_context(ErrorContext::new().with_operation(phase)),
    ))
}

/// Zero-width butt dashes carry no ink. Combine their adjacent spaces
/// before curve inversion: a zero-length subsegment reconstructed from
/// two successive Bézier evaluations can otherwise acquire a spurious
/// nonzero tangent and a full-width outline. Leave the leading pair in
/// place to keep the original origin and offset.
pub(crate) fn butt_dashes(array: &str) -> Vec<f64> {
    compact_butt_dashes(parse_svg_dasharray(array))
}

pub(crate) fn compact_butt_dashes(mut entries: Vec<f64>) -> Vec<f64> {
    let mut end = 0;
    for i in (0..entries.len()).step_by(2) {
        if end > 0 && entries[i] == 0. {
            entries[end - 1] += entries[i + 1];
        } else {
            entries[end] = entries[i];
            entries[end + 1] = entries[i + 1];
            end += 2;
        }
    }
    entries.truncate(end);
    entries
}

/// Compute the rotated `(gap_dasharray, gap_dashoffset)` matching `SvgSerializer`
/// `gap_paint` emission so SVG output and exact picking share the identical dash split.
pub(crate) fn compute_gap_dash(arr: &str, dashoffset: f64) -> Option<(Vec<f64>, f64)> {
    gap_cycle(&parse_svg_dasharray(arr), dashoffset)
}

pub(crate) fn gap_cycle(parsed: &[f64], dashoffset: f64) -> Option<(Vec<f64>, f64)> {
    if parsed.len() < 2 || !parsed.len().is_multiple_of(2) {
        return None;
    }
    let period: f64 = parsed.iter().sum();
    if period <= 0.0 || !period.is_finite() {
        return None;
    }
    let mut rotated = Vec::with_capacity(parsed.len());
    rotated.extend_from_slice(&parsed[1..]);
    rotated.push(parsed[0]);
    let gap_off = (dashoffset - parsed[0]).rem_euclid(period);
    Some((rotated, gap_off))
}

pub(crate) fn gap_dash_svg(arr: &str, offset: f64) -> Option<(String, f64)> {
    let (rotated, phase) = compute_gap_dash(arr, offset)?;
    Some((
        rotated
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" "),
        phase,
    ))
}
