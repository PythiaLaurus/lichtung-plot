//! Canonical top-down CSS-pixel vector path, paint, and stroke operands shared
//! between `orchestrator`, `SvgSerializer`, and exact picking/extraction.

use crate::coordinates::Affine2D;
use crate::style::{ColorStop, FillRule, LineCap, LineJoin, SpreadMode};
use crate::Color;

/// Resolved top-down SVG paint operand.
#[derive(Debug, Clone)]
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
    },
    /// Repeating tile pattern carrying either an inline image data URI or child vector paths.
    Tile {
        width: f64,
        height: f64,
        origin: (f64, f64),
        transform: Option<Affine2D>,
        image_uri: Option<String>,
        paths: Vec<CanonicalVectorPath>,
    },
}

/// Resolved top-down SVG stroke operand.
#[derive(Debug, Clone)]
pub(crate) struct CanonicalSvgStroke {
    pub(crate) paint: CanonicalSvgPaint,
    pub(crate) width: f64,
    pub(crate) dasharray: Option<String>,
    pub(crate) dashoffset: f64,
    pub(crate) gap_paint: Option<CanonicalSvgPaint>,
    pub(crate) cap: LineCap,
    pub(crate) join: LineJoin,
    pub(crate) miter_limit: f64,
}

/// One resolved top-down CSS-pixel vector path with optional fill and stroke.
#[derive(Debug, Clone)]
pub(crate) struct CanonicalVectorPath {
    pub(crate) svg_d: String,
    pub(crate) fill: Option<CanonicalSvgPaint>,
    pub(crate) fill_rule: FillRule,
    pub(crate) stroke: Option<CanonicalSvgStroke>,
}

/// Inline top-down raster/SVG image placed by an authored `Element::image`.
#[derive(Debug, Clone)]
pub(crate) struct CanonicalInlineImage {
    pub(crate) data_uri: String,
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
