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

impl CanonicalSvgStroke {
    /// Expand the uncut operation in device paint order. Both passes must
    /// be standalone: rotating a *cut* dash array would repaint the label.
    pub(crate) fn visit_gap_pens(
        &self,
        mut visit: impl FnMut(&Self, Color) -> crate::Result<()>,
    ) -> crate::Result<()> {
        let unsupported = || {
            crate::Error::Render(
                "pathtext gap requires solid colors for both stroke and dash gap paint".into(),
            )
        };
        let CanonicalSvgPaint::Solid(main) = self.paint else {
            return Err(unsupported());
        };
        let Some(gap) = &self.gap_paint else {
            if self.width > 0. && main.get_alpha() > 0. {
                visit(self, main)?;
            }
            return Ok(());
        };
        let CanonicalSvgPaint::Solid(color) = *gap else {
            return Err(unsupported());
        };
        if self.width == 0. {
            return Ok(());
        }
        if color.get_alpha() > 0. {
            let (array, phase) = self
                .dasharray
                .as_deref()
                .and_then(|a| gap_dash_svg(a, self.dashoffset))
                .ok_or_else(|| {
                    crate::Error::Render(
                        "pathtext gap cannot preserve the complementary dash cycle".into(),
                    )
                })?;
            let space = Self {
                paint: CanonicalSvgPaint::Solid(color),
                width: self.width,
                dasharray: Some(array),
                dashoffset: phase,
                gap_paint: None,
                cap: LineCap::Butt,
                join: self.join,
                miter_limit: self.miter_limit,
            };
            visit(&space, color)?;
        }
        if main.get_alpha() > 0. {
            let dash = Self {
                gap_paint: None,
                ..self.clone()
            };
            visit(&dash, main)?;
        }
        Ok(())
    }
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
    let mut entries = parse_svg_dasharray(array);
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
    let parsed = parse_svg_dasharray(arr);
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
