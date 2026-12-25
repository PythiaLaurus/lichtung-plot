//! `lichtung-plot::render::backend` — the `Backend` trait.
//!
//! A `Backend` implementation draws a chart onto some 2D surface
//! (SVG file, PNG bitmap, in-memory image). The sole Backend impl
//! lives in `svg_backend.rs` and emits SVG directly. PNG output is
//! produced by rasterizing the SVG through `resvg` (see the `png`
//! Cargo feature). Future backends (skia, vello) can drop in behind
//! the same trait.

#![deny(missing_docs)]

#[cfg(test)]
use crate::theme::color_from_rgb;
use crate::Error;
use crate::{style::LinePattern, Color};

use super::primitives::{
    CanonicalFillStyle, CanonicalGradientFill, CanonicalLineStyle, CanonicalPlannedBracket,
    CanonicalPlannedText, CanonicalScatter,
};
use crate::layout::{
    DeferredAnnotationTextPlan, PhysicalTextAlignment, PixelRect, ResolvedTextPlan,
};
use crate::render::coordinates::{
    self, CanonicalBracket, CanonicalGradient, CanonicalPoint, CanonicalRect, CanonicalRoundedRect,
    CanonicalText,
};
use crate::style::PointShape;

/// A 2D point in math-style canvas coordinates after data projection.
///
/// X increases rightward and Y increases upward from the canvas bottom. A
/// backend converts this canonical canvas space to its native coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point2D {
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
}

impl Point2D {
    /// Construct a point.
    #[must_use]
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// Visual style for a scatter point.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PointStyle {
    /// Complete point fill paint.
    pub(crate) color: Color,
    /// Radius in pixels.
    pub(crate) radius: u32,
    /// Optional outline stroke.
    pub(crate) outline: Option<PointOutline>,
    /// Marker geometry.
    pub(crate) shape: PointShape,
}

impl PointStyle {
    /// Construct a backend fixture with the default publication point outline.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new(color: (u8, u8, u8), radius: u32) -> Self {
        Self {
            color: color_from_rgb(color),
            radius,
            outline: Some(PointOutline::publication().unwrap()),
            shape: PointShape::Circle,
        }
    }

    /// Set the marker geometry.
    #[must_use]
    pub fn with_shape(mut self, shape: PointShape) -> Self {
        self.shape = shape;
        self
    }
}

/// Outline stroke for scatter-like point marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PointOutline {
    /// Independent complete outline paint.
    pub(crate) color: Color,
    /// Stroke width as a proportion of the point radius.
    pub(crate) width_ratio: crate::theme::RelativeSpacing,
}

impl PointOutline {
    /// Construct the validated publication outline.
    #[cfg(test)]
    pub(crate) fn publication() -> Result<Self, Error> {
        Ok(crate::theme::PointOutlineTheme::publication()?.backend_style())
    }

    /// Resolve the outline stroke width for the given point radius.
    pub(crate) fn width_for_radius(
        &self,
        radius: u32,
    ) -> Result<coordinates::CanonicalCoordinate, Error> {
        let width = self
            .width_ratio
            .product(crate::theme::LocalMetric::css_pixels(f64::from(radius))?)
            .round(crate::layout::kernel::SpatialRounding::NearestEven)?
            .quanta();
        if width > (1_i64 << 53) - 1 || (width == 0 && !self.width_ratio.is_zero()) {
            return Err(Error::Render("point outline width exceeds canonical coordinates or its positive extent collapses".into()));
        }
        Ok(coordinates::CanonicalCoordinate::from_quanta(width))
    }
}

/// Visual style for a line (used by regression fits, axis lines).
#[derive(Debug, Clone, PartialEq)]
pub struct LineStyle {
    /// Complete stroke paint.
    pub(crate) color: Color,
    /// Stroke width in pixels (supports sub-pixel, e.g. 0.8).
    pub width: f32,
    /// Closed stroke pattern.
    pub pattern: LinePattern,
}

impl LineStyle {
    /// Create a solid line style.
    #[must_use]
    #[cfg(test)]
    pub(crate) fn solid(color: Color, width: f32) -> Self {
        Self {
            color,
            width,
            pattern: LinePattern::Solid,
        }
    }
}

/// Independent complete fill and stroke paints for a polygon or rectangle.
#[derive(Debug, Clone)]
pub(crate) struct FillStyle {
    pub(crate) color: Color,
    pub(crate) hatch: Option<crate::style::HatchPaint>,
    pub(crate) stroke: Color,
    /// Stroke width in pixels (0.0 for no outline).
    pub(crate) stroke_width: f32,
    pub(crate) crisp_edges: bool,
    /// Paint the complete stroke inward from the polygon boundary instead of
    /// centering it on the boundary. Supported for axis-aligned rectangles.
    pub(crate) stroke_inside: bool,
}

impl FillStyle {
    pub(crate) const fn new(color: Color, stroke: Color, stroke_width: f32) -> Self {
        // Width zero is the operational encoding of structural absence. Its
        // unused paint cannot become guide/cache/feedback identity.
        let (stroke, stroke_width) = if stroke_width == 0.0 {
            (Color::TRANSPARENT, 0.0)
        } else {
            (stroke, stroke_width)
        };
        Self {
            color,
            hatch: None,
            stroke,
            stroke_width,
            crisp_edges: false,
            stroke_inside: false,
        }
    }

    /// Attach an optional repeating line hatch fill pattern.
    #[must_use]
    pub(crate) fn with_hatch(mut self, hatch: Option<crate::style::HatchPaint>) -> Self {
        self.hatch = hatch;
        self
    }

    /// Whether the fill pass (solid color or hatch paint) has any visible ink.
    pub(crate) fn fill_is_visible(&self) -> bool {
        self.color.get_alpha() > 0.0
            || self.hatch.as_ref().is_some_and(|hatch| {
                hatch.color.get_alpha() > 0.0
                    || hatch.background.is_some_and(|bg| bg.get_alpha() > 0.0)
            })
    }

    /// Resolve the fill pass to a canonical SVG paint operand.
    pub(crate) fn canonical_fill_paint(&self) -> crate::render::vector::CanonicalSvgPaint {
        match &self.hatch {
            Some(hatch) => crate::render::vector::CanonicalSvgPaint::Hatch {
                angle: hatch.angle,
                spacing: hatch.spacing,
                width: hatch.width,
                color: hatch.color,
                background: hatch.background,
                origin: hatch.origin,
                transform: None,
            },
            None => crate::render::vector::CanonicalSvgPaint::Solid(self.color),
        }
    }

    /// Keep the complete stroke within the polygon boundary.
    #[must_use]
    pub(crate) const fn inner_stroke(mut self) -> Self {
        self.stroke_inside = true;
        self
    }

    /// One axis-aligned cell in a contiguous tiling. Sample the shared
    /// edge once instead of compositing two partial coverages over the page.
    pub(crate) const fn tile(color: Color) -> Self {
        Self {
            crisp_edges: true,
            ..Self::new(color, Color::TRANSPARENT, 0.0)
        }
    }
}

// Native gradients and vector paints retain the same validated RGBA stops.
pub(crate) use crate::style::ColorStop as GradientStop;

/// Text anchor alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAnchor {
    /// Left-aligned (SVG default).
    #[default]
    Start,
    /// Center-aligned.
    Middle,
    /// Right-aligned.
    End,
}

/// Visual style for a text label.
#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    /// Complete text paint.
    pub(crate) color: Color,
    /// Font family.
    pub(crate) font_family: crate::font::canonical::FontStack,
    /// Font size in actual CSS pixels.
    pub font_size: f64,
    /// Closed font-weight policy.
    pub weight: crate::text::TextWeight,
    /// Horizontal alignment anchor. Default: `Start`.
    pub anchor: TextAnchor,
    /// Rotation angle in degrees (clockwise). Default: `0.0`.
    pub rotation: f64,
}

/// A significance bracket drawn inside the plot panel: a horizontal
/// line spanning two x-positions, with a vertical tick at each end
/// and a glyph (e.g. "***") above the midpoint.
#[derive(Debug, Clone)]
pub struct SignificanceBracket {
    /// X position of the left tick.
    pub x_left: f64,
    /// X position of the right tick.
    pub x_right: f64,
    /// Y position of the bracket.
    pub y: f64,
    /// Glyph string ("ns", "*", "**", "***", "****").
    pub label: String,
    /// Whether the span runs along x above marks or along y to their right.
    pub orientation: BracketOrientation,
}

/// Semantic role of a named backend layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayerRole {
    /// Ordinary layer emitted in call order.
    #[default]
    Generic,
    /// Grid layer that must render behind data marks.
    Grid,
}

/// Ownership role for an ordered painted surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceRole {
    /// Canvas-owned root surface.
    CanvasRoot,
    /// Plot-owned panel surface emitted in the shared panel-surface buffer.
    PlotPanel,
    /// Plot-owned panel surface emitted inline in the active body/clip scope.
    InlinePanel,
}

/// Orientation of a pairwise significance bracket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BracketOrientation {
    /// Span two x anchors at a fixed y position.
    Vertical,
    /// Span two y anchors at a fixed x position. In this orientation,
    /// `x_left`/`x_right` store bottom/top y anchors and `y` stores x.
    Horizontal,
}

pub(crate) const POLYGON_MITER_LIMIT: f64 = 4.0;

/// Visual style for a significance bracket.
#[derive(Debug, Clone)]
pub struct BracketStyle {
    /// Complete bracket-path stroke paint.
    pub(crate) color: Color,
    /// Complete bracket-label text paint.
    pub(crate) label_color: Color,
    /// Stroke width in pixels.
    pub width: f32,
    /// Label font family.
    pub(crate) font_family: crate::font::canonical::FontStack,
    /// Label font size in pixels.
    pub font_size: f64,
    /// Label line height in pixels.
    pub(crate) line_height: f64,
    /// Label font weight.
    pub weight: crate::text::TextWeight,
    /// Gap between the bracket line and its label.
    pub label_gap: f64,
    /// Retained selected tick height; canonical validation has no default.
    pub(crate) tick_height: f64,
    pub(crate) reversed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlannedTextOrigin {
    Middle,
    Baseline,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlannedTextPlacement {
    pub(crate) position: Point2D,
    pub(crate) anchor: TextAnchor,
    pub(crate) rotation: f64,
    pub(crate) origin: PlannedTextOrigin,
    /// Physical column order for existing outward-stacked rotated axis titles.
    pub(crate) reverse_lines: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct PlacedText {
    pub(crate) plan: ResolvedTextPlan,
    pub(crate) placement: PlannedTextPlacement,
}

pub(crate) fn reserve_text_records<T>(
    records: &mut Vec<T>,
    additional: usize,
) -> Result<(), Error> {
    if additional > records.capacity() - records.len() {
        let capacity = records
            .len()
            .checked_add(additional)
            .zip(records.capacity().checked_mul(2))
            .map(|(required, doubled)| required.max(doubled).max(4))
            .ok_or_else(|| Error::Render("producer text capacity overflow".into()))?;

        crate::operation::check()?;
        records
            .try_reserve_exact(capacity - records.len())
            .map_err(|_| Error::Render("producer text allocation failed".into()))?;
    }
    Ok(())
}

impl PlacedText {
    pub(crate) fn middle(
        plan: ResolvedTextPlan,
        position: Point2D,
        anchor: TextAnchor,
        rotation: f64,
    ) -> Result<Self, Error> {
        Ok(Self {
            placement: crate::layout::text::placement::resolve(
                PlannedTextPlacement::middle(position, anchor, rotation),
                &plan,
                None,
            )?,
            plan,
        })
    }
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        // Hidden occurrences retain their source for layout feedback but
        // have no admitted paint. A present empty label still has one line.
        if self.plan.lines.is_empty() {
            return Ok(());
        }
        backend.draw_planned_text(self.placement, &self.plan)
    }

    pub(crate) fn shifted(&self, dx: f64, dy_up: f64) -> Self {
        let mut placement = self.placement;
        placement.position.x += dx;
        placement.position.y += dy_up;
        Self {
            plan: self.plan.with_shifted_paint_region(dx, dy_up),
            placement,
        }
    }
}

impl PlannedTextPlacement {
    pub(crate) fn reference_x(self, plan: &ResolvedTextPlan) -> Result<i64, Error> {
        match self.anchor {
            TextAnchor::Start => Ok(0),
            TextAnchor::Middle => nearest_even_text_half(plan.width_quanta)
                .ok_or_else(|| Error::Render("planned text extent cannot be negative".into())),
            TextAnchor::End => Ok(plan.width_quanta),
        }
    }

    pub(crate) fn reference_y(self, plan: &ResolvedTextPlan) -> Result<i64, Error> {
        match self.origin {
            PlannedTextOrigin::Middle => nearest_even_text_half(plan.height_quanta)
                .ok_or_else(|| Error::Render("planned text extent cannot be negative".into())),
            PlannedTextOrigin::Baseline => Ok(plan.first_baseline_quanta.unwrap_or(0)),
        }
    }

    /// Upward-positive first-line origin, using the same reference, line
    /// order and canonical coordinates as the frozen text command.
    #[expect(
        clippy::cast_precision_loss,
        reason = "text line offsets are bounded spatial quanta"
    )]
    pub(crate) fn horizontal_baseline(self, plan: &ResolvedTextPlan) -> Result<Option<f64>, Error> {
        let Some(first) = plan.lines.first() else {
            return Ok(None);
        };
        let canonical = coordinates::canonical_text(
            self.position,
            self.rotation,
            coordinates::CoordinatePrecision::CssQuantum,
        )?;
        let rotation = canonical.rotation.value();
        if plan.first_baseline_quanta.is_none() || rotation % 180. != 0. || !plan.paths.is_empty() {
            return Ok(None);
        }
        let offset = self
            .reference_y(plan)?
            .checked_sub(self.line_y(plan, first.translation_y_quanta)?)
            .ok_or_else(|| Error::Render("text baseline offset overflowed".into()))?;
        let up = if rotation % 360. == 0. {
            offset as f64
        } else {
            -(offset as f64)
        };
        Ok(Some(canonical.position.value().y + up / 1024.))
    }

    pub(crate) fn line_y(self, plan: &ResolvedTextPlan, y: i64) -> Result<i64, Error> {
        if !self.reverse_lines {
            return Ok(y);
        }
        plan.last_baseline_quanta
            .unwrap_or(0)
            .checked_sub(y)
            .and_then(|offset| plan.first_baseline_quanta.unwrap_or(0).checked_add(offset))
            .ok_or_else(|| Error::Render("reversed text line placement overflowed".into()))
    }
    pub(crate) const fn middle(position: Point2D, anchor: TextAnchor, rotation: f64) -> Self {
        Self {
            position,
            anchor,
            rotation,
            origin: PlannedTextOrigin::Middle,
            reverse_lines: false,
        }
    }

    pub(crate) const fn baseline(position: Point2D, anchor: TextAnchor, rotation: f64) -> Self {
        Self {
            position,
            anchor,
            rotation,
            origin: PlannedTextOrigin::Baseline,
            reverse_lines: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PlannedSignificanceCall<'a> {
    pub(crate) bracket: &'a SignificanceBracket,
    pub(crate) style: &'a BracketStyle,
    pub(crate) label: &'a DeferredAnnotationTextPlan,
    pub(crate) capture: Option<&'a crate::text::target::TextCapture>,
}

/// The `Backend` trait. Every concrete renderer (Plotters,
/// future Skia, future Vello) implements this.
///
/// All draw methods take a mutable `&mut self` and return
/// `Result<(), Error>`. Backends may buffer internally and
/// only emit output on `end()` (or `finalize()`).
///
/// Geometry passed to raw draw methods is already projected into math-style
/// canvas coordinates: X increases rightward and Y increases upward. Data
/// scaling and panel placement are renderer responsibilities, not backend
/// responsibilities. Canonical methods consume retained top-down operands for
/// the selected canvas and must not delegate back through raw draw methods.
pub trait Backend {
    /// Draw a fixed image or frozen scene in its admitted top-down frame.
    fn draw_fixed_content(
        &mut self,
        _content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support fixed image content".into(),
        ))
    }

    /// Reserve a placement position in the current paint batch.
    #[doc(hidden)]
    fn defer_placement(&mut self) -> Result<usize, Error> {
        Err(Error::Render(
            "backend does not support deferred placement".into(),
        ))
    }

    /// Complete a deferred placement with fixed content.
    #[doc(hidden)]
    fn complete_fixed_content(
        &mut self,
        _token: usize,
        _content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support deferred placement".into(),
        ))
    }

    /// Complete a live native placement and return its effective page clip.
    #[doc(hidden)]
    fn complete_view(
        &mut self,
        _token: usize,
        _view: crate::composition::NativeViewport,
        _verifier: Option<&crate::font::canonical::SealedTextVerifier<'_>>,
        _paint: &mut dyn FnMut(&mut dyn Backend) -> Result<(), Error>,
    ) -> Result<crate::composition::ClippedView, Error> {
        Err(Error::Render(
            "backend does not capture native placements".into(),
        ))
    }

    /// Open a top-down local viewport transform; closed by `end_layer`.
    #[doc(hidden)]
    fn begin_native_view(
        &mut self,
        _view: crate::composition::NativeViewport,
    ) -> Result<(), Error> {
        self.begin_layer("native-viewport")
    }

    /// Discard a placement position reserved by [`Self::defer_placement`].
    #[doc(hidden)]
    fn cancel_placement(&mut self, _token: usize) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support deferred placement".into(),
        ))
    }

    /// Draw fixed content whose stored frame uses the legend's y-up flip around zero.
    #[doc(hidden)]
    fn draw_fixed_content_math(
        &mut self,
        _content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support fixed image content".into(),
        ))
    }

    /// Replay callback-built legend draw ops stored top-down around zero.
    #[doc(hidden)]
    fn draw_legend_ops_math(
        &mut self,
        _ops: &[crate::orchestrator::elements_draw::DrawOp],
    ) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support legend build draw ops".into(),
        ))
    }

    /// Begin a compositing `<g>` scope with opacity, W3C blend mode, and isolation (`03`).
    #[doc(hidden)]
    fn begin_composite_group(
        &mut self,
        _opacity: f64,
        _blend: crate::style::BlendMode,
        _isolation: crate::style::Isolation,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// End the active compositing `<g>` scope (`03`).
    #[doc(hidden)]
    fn end_composite_group(&mut self) -> Result<(), Error> {
        Ok(())
    }

    /// Begin an arbitrary top-down vector path clip scope (`04` / `B04`), closed by `end_clip`.
    #[doc(hidden)]
    fn begin_path_clip(
        &mut self,
        _contour: &crate::render::vector::FrozenPath,
        _fill_rule: crate::style::FillRule,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// Draw a resolved top-down CSS-pixel vector path (`01` / `03` / `03a`).
    #[doc(hidden)]
    #[allow(
        private_interfaces,
        reason = "canonical vector paths are internal renderer operands"
    )]
    fn draw_vector_path(
        &mut self,
        _path: &super::vector::CanonicalVectorPath,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// Active canvas height passed to [`Self::begin`], when available, so
    /// top-down vector marks prepared before final content-height sizing can
    /// align with the selected canvas frame.
    #[doc(hidden)]
    fn canvas_height(&self) -> Option<f64> {
        None
    }

    /// Draw an inline top-down raster/SVG image encoded as a data URI (`01a` / `04`).
    #[doc(hidden)]
    #[allow(
        private_interfaces,
        reason = "canonical inline images are internal renderer operands"
    )]
    fn draw_inline_image(
        &mut self,
        _image: &super::vector::CanonicalInlineImage,
    ) -> Result<(), Error> {
        Ok(())
    }
    /// Begin tagging subsequent primitives with their primary scientific role/member identity (`02`).
    #[doc(hidden)]
    #[allow(
        private_interfaces,
        reason = "primary mark tags are crate-private renderer metadata"
    )]
    fn begin_mark_tag(&mut self, _tag: &crate::elements::primary_emit::PrimaryMarkTag) {}

    /// Publish decisions only during capture of an accepted mark plan.
    fn report_repels(
        &mut self,
        _labels: &crate::plots::point_labels::PlacedLabels,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// Retain the identity of a suppressed label without opening a paint
    /// scope, a pick owner or a text command.
    fn hidden_label(
        &mut self,
        _tag: &crate::elements::primary_emit::PrimaryMarkTag,
        _size: f64,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// Finish the active primary mark tag scope (`02`).
    #[doc(hidden)]
    fn end_mark_tag(&mut self) {}

    /// Emit a single batched scatter call paired with per-point identity metadata so
    /// capture wrappers can index arbitrary point counts in one pass while ordinary
    /// backends emit a single byte-identical scatter batch without extra `<g>` groups.
    #[doc(hidden)]
    #[allow(
        private_interfaces,
        reason = "scatter point metadata is crate-private renderer capture state"
    )]
    fn draw_scatter_tagged(
        &mut self,
        points: &[Point2D],
        style: &PointStyle,
        _meta: &[crate::elements::drawn_store::ScatterPointMeta],
    ) -> Result<(), Error> {
        self.draw_scatter(points, style)
    }

    /// Retain a named declaration boundary without changing default paint.
    #[doc(hidden)]
    #[allow(private_interfaces, reason = "internal declaration capture")]
    fn declaration(
        &mut self,
        _owner: Option<&std::sync::Arc<crate::render::backend::Declaration>>,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// Begin a pick-owner metadata scope (active only during `render_for_picking()`).
    #[doc(hidden)]
    fn begin_pick_owner(&mut self, _owner: u32) {}

    /// End the active pick-owner metadata scope.
    #[doc(hidden)]
    fn end_pick_owner(&mut self) {}

    /// Emit a single batched scatter call paired with per-point pick owner IDs
    /// (SVG output remains a single identical scatter batch; pick replay assigns per-point owners).
    #[doc(hidden)]
    fn draw_scatter_with_pick_owners(
        &mut self,
        points: &[Point2D],
        style: &PointStyle,
        _owners: &[u32],
    ) -> Result<(), Error> {
        self.draw_scatter(points, style)
    }

    /// Replay a canonical scatter batch paired with per-point pick owner IDs.
    #[doc(hidden)]
    fn draw_canonical_scatter_with_pick_owners(
        &mut self,
        scatter: &CanonicalScatter,
        _owners: &[u32],
    ) -> Result<(), Error> {
        self.draw_canonical_scatter(scatter)
    }

    /// Record an enclosing mount clip, independent of the local drawing
    /// scopes opened and closed inside each batch.
    #[doc(hidden)]
    fn register_paint_clip(
        &mut self,
        _owner: &crate::layout::PanelPath,
        _clip: PixelRect,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// Open or close a logical owner within one closed paint batch.
    fn semantic_owner(
        &mut self,
        _owner: Option<crate::output::accessibility::capture::Owner>,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// Begin a semantic batch in the actual native capture.
    #[doc(hidden)]
    fn begin_paint_batch(
        &mut self,
        _reference: &crate::layout::PaintBatchRef,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// Finish the semantic batch after its drawing scopes have closed.
    #[doc(hidden)]
    fn end_paint_batch(&mut self) -> Result<(), Error> {
        Ok(())
    }
    /// Draw retained line, run and glyph placement without layout or conversion.
    fn draw_canonical_text(&mut self, _text: &CanonicalPlannedText) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support canonical text".into(),
        ))
    }

    /// Draw a retained bracket and its canonical label placement.
    fn draw_canonical_bracket(&mut self, _bracket: &CanonicalPlannedBracket) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support canonical bracket".into(),
        ))
    }

    /// Draw retained top-down markers without raw geometry conversion.
    fn draw_canonical_scatter(&mut self, _scatter: &CanonicalScatter) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support canonical scatter".into(),
        ))
    }

    /// Draw retained top-down line points and stroke operands.
    fn draw_canonical_line(
        &mut self,
        _points: &[CanonicalPoint],
        _style: &CanonicalLineStyle,
    ) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support canonical lines".into(),
        ))
    }

    /// Draw retained top-down polygon points and paint operands.
    fn draw_canonical_polygon(
        &mut self,
        _points: &[CanonicalPoint],
        _style: &CanonicalFillStyle,
    ) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support canonical polygons".into(),
        ))
    }

    /// Draw retained top-down gradient geometry and normalized stops.
    fn draw_canonical_gradient(&mut self, _gradient: &CanonicalGradientFill) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support canonical gradients".into(),
        ))
    }

    /// Begin a clip from retained, checked top-down spatial operands.
    fn begin_canonical_clip(&mut self, _region: coordinates::CanonicalBox) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support canonical clips".into(),
        ))
    }

    /// Paint a surface from retained, checked top-down spatial operands.
    fn draw_canonical_surface(
        &mut self,
        _bounds: coordinates::CanonicalBox,
        _paint: Color,
        _role: SurfaceRole,
    ) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support canonical surfaces".into(),
        ))
    }

    /// Draw a rectangle from retained top-down geometry, stroke, and paint.
    fn draw_canonical_rounded_rect(
        &mut self,
        _rounded: coordinates::CanonicalRoundedBox,
    ) -> Result<(), Error> {
        Err(Error::Render(
            "backend does not support canonical rectangles".into(),
        ))
    }

    /// Begin a chart of the given pixel size. Must be called before
    /// any draw method.
    fn begin(&mut self, width: f64, height: f64) -> Result<(), Error>;

    /// Begin a named SVG layer (`<g id="...">`). Draw calls between
    /// `begin_layer` and `end_layer` are grouped. Layers control
    /// z-order: earlier layers render behind later ones.
    fn begin_layer(&mut self, _name: &str) -> Result<(), Error> {
        Ok(())
    }

    /// Begin a named layer with an explicit semantic role.
    ///
    /// Backends that do not reorder layers may use the default delegation to
    /// [`Backend::begin_layer`].
    fn begin_layer_with_role(&mut self, name: &str, _role: LayerRole) -> Result<(), Error> {
        self.begin_layer(name)
    }

    /// End the current SVG layer.
    fn end_layer(&mut self) -> Result<(), Error> {
        Ok(())
    }

    /// Begin clipping subsequent draw calls to a math-style canvas rectangle.
    /// Clip scopes may nest with layers and must be closed in last-in-first-out
    /// order with [`Backend::end_clip`].
    fn begin_clip(&mut self, region: PixelRect) -> Result<(), Error>;

    /// End the current clip scope.
    fn end_clip(&mut self) -> Result<(), Error>;

    /// Paint a validated math-style rectangular surface in semantic surface
    /// order rather than ordinary draw-call order.
    fn draw_surface(
        &mut self,
        bounds: PixelRect,
        paint: Color,
        role: SurfaceRole,
    ) -> Result<(), Error>;

    /// Draw a scatter cloud.
    fn draw_scatter(&mut self, points: &[Point2D], style: &PointStyle) -> Result<(), Error>;

    /// Draw a line strip (e.g. a regression fit).
    fn draw_line(&mut self, points: &[Point2D], style: &LineStyle) -> Result<(), Error>;

    /// Draw a filled polygon (bar body, violin body).
    fn draw_polygon(&mut self, points: &[Point2D], style: &FillStyle) -> Result<(), Error>;

    /// Fill a rectangle with a native linear gradient.
    ///
    /// `bounds` and the gradient vector use math-style canvas coordinates.
    /// Stops must begin at 0, end at 1, and have strictly increasing offsets.
    fn draw_linear_gradient(
        &mut self,
        bounds: PixelRect,
        start: Point2D,
        end: Point2D,
        stops: &[GradientStop],
    ) -> Result<(), Error>;

    /// Draw a text label at finite signed math-style canvas coordinates with
    /// alignment and optional rotation.
    fn draw_text(&mut self, position: Point2D, text: &str, style: &TextStyle) -> Result<(), Error>;

    /// A slot within the active layout paint batch. Hidden roles
    /// have no paint but remain addressable during native capture.
    fn draw_layout_text(
        &mut self,
        _slot: crate::text::target::LayoutTextSlot,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
    ) -> Result<(), Error> {
        if plan.lines.is_empty() {
            return Ok(());
        }
        self.draw_planned_text(placement, plan)
    }

    /// A selected layout slot suppressed before a paint plan was needed.
    fn hidden_layout_text(
        &mut self,
        _slot: crate::text::target::LayoutTextSlot,
        _size: f64,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// Bind the final command to an existing native declaration's draw op.
    fn draw_element_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
        _capture: &crate::text::target::TextCapture,
        _annotation: Option<usize>,
    ) -> Result<(), Error> {
        self.draw_planned_text(placement, plan)
    }

    /// Draw one immutable operation-owned text plan.
    #[doc(hidden)]
    #[allow(
        private_interfaces,
        reason = "immutable text plans are a crate-private renderer transition"
    )]
    fn draw_planned_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
    ) -> Result<(), Error> {
        self.draw_text(
            placement.position,
            &plan.source,
            &planned_text_style(placement, plan)?,
        )
    }

    /// Draw one immutable text plan verified and backed by its source-owned sealed font registry.
    #[doc(hidden)]
    #[allow(
        private_interfaces,
        reason = "source-owned frozen font registries are a crate-private renderer contract"
    )]
    fn draw_frozen_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
        _fonts: &std::sync::Arc<crate::font::canonical::FrozenFontRegistry>,
    ) -> Result<(), Error> {
        self.draw_planned_text(placement, plan)
    }

    /// Draw a rounded rectangle. Coordinates are in math-coordinate space
    /// (y increases upward). `x` and `y` are the bottom-left corner,
    /// `w` and `h` are width and height, `r` is the corner radius.
    ///
    fn draw_rounded_rect(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        r: f64,
        style: &FillStyle,
    ) -> Result<(), Error>;

    /// Draw a significance bracket.
    fn draw_bracket(
        &mut self,
        bracket: &SignificanceBracket,
        style: &BracketStyle,
    ) -> Result<(), Error>;

    /// Draw one significance bracket with its immutable planned label.
    #[doc(hidden)]
    #[allow(
        private_interfaces,
        reason = "immutable significance plans are a crate-private renderer transition"
    )]
    fn draw_planned_bracket(&mut self, call: PlannedSignificanceCall<'_>) -> Result<(), Error> {
        self.draw_bracket(call.bracket, call.style)
    }

    /// End the chart. Flushes any buffered output. After `end()`,
    /// no more draw methods may be called until the next `begin()`.
    fn end(&mut self) -> Result<(), Error>;
}

pub(crate) fn validate_clip_region(region: PixelRect) -> Result<CanonicalRect, Error> {
    coordinates::canonical_clip(region)
}

pub(crate) fn validate_surface_bounds(bounds: PixelRect) -> Result<CanonicalRect, Error> {
    coordinates::canonical_clip(bounds)
}

pub(crate) fn points_share_canonical_position(
    first: Point2D,
    second: Point2D,
    context: &str,
) -> Result<bool, Error> {
    let points = coordinates::canonical_points(&[first, second], context)?;
    Ok(points[0].same_position(points[1]))
}

pub(crate) fn validate_line_points(points: &[Point2D]) -> Result<Vec<CanonicalPoint>, Error> {
    coordinates::canonical_line_points(points)
}

pub(crate) fn validate_polygon_points(points: &[Point2D]) -> Result<Vec<CanonicalPoint>, Error> {
    coordinates::canonical_polygon_points(points)
}

pub(crate) fn validate_point_style(style: &PointStyle) -> Result<(), Error> {
    if style.outline.is_some() && style.radius == 0 {
        return Err(Error::Render(
            "outlined point radius must be positive".into(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_line_style(style: &LineStyle) -> Result<(), Error> {
    if style.width.is_finite() && style.width >= 0.0 {
        Ok(())
    } else {
        Err(Error::Render(
            format!(
                "line width must be finite and non-negative; got {}",
                style.width
            )
            .into(),
        ))
    }
}

pub(crate) fn validate_fill_style(style: &FillStyle) -> Result<(), Error> {
    if !style.stroke_width.is_finite() || style.stroke_width < 0.0 {
        return Err(Error::Render(
            format!(
                "fill stroke width must be finite and non-negative; got {}",
                style.stroke_width
            )
            .into(),
        ));
    }
    if let Some(hatch) = &style.hatch {
        if !hatch.angle.is_finite() {
            return Err(Error::Render(
                format!("fill hatch angle must be finite; got {}", hatch.angle).into(),
            ));
        }
        if !hatch.spacing.is_finite() || hatch.spacing <= 0.0 {
            return Err(Error::Render(
                format!(
                    "fill hatch spacing must be finite and positive; got {}",
                    hatch.spacing
                )
                .into(),
            ));
        }
        if !hatch.width.is_finite() || hatch.width <= 0.0 {
            return Err(Error::Render(
                format!(
                    "fill hatch width must be finite and positive; got {}",
                    hatch.width
                )
                .into(),
            ));
        }
        if !hatch.origin.0.is_finite() || !hatch.origin.1.is_finite() {
            return Err(Error::Render(
                format!("fill hatch origin must be finite; got {:?}", hatch.origin).into(),
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate_linear_gradient(
    bounds: PixelRect,
    start: Point2D,
    end: Point2D,
    stops: &[GradientStop],
) -> Result<CanonicalGradient, Error> {
    coordinates::canonical_gradient(bounds, start, end, stops)
}

pub(crate) fn validate_text_style(style: &TextStyle) -> Result<(), Error> {
    if style.rotation.is_finite() {
        Ok(())
    } else {
        Err(Error::Render(
            format!("text rotation must be finite; got {}", style.rotation).into(),
        ))
    }
}

pub(crate) fn validate_text(position: Point2D, style: &TextStyle) -> Result<CanonicalText, Error> {
    validate_text_style(style)?;
    coordinates::canonical_text(
        position,
        style.rotation,
        coordinates::CoordinatePrecision::CssQuantum,
    )
}

pub(crate) fn planned_text_style(
    placement: PlannedTextPlacement,
    plan: &ResolvedTextPlan,
) -> Result<TextStyle, Error> {
    Ok(TextStyle {
        color: plan.style.paint,
        font_family: plan
            .copy_stack()
            .map_err(|error| Error::Render(error.to_string().into()))?,
        font_size: plan.style.font_size,
        weight: plan.style.weight,
        anchor: placement.anchor,
        rotation: placement.rotation,
    })
}

pub(crate) const fn nearest_even_text_half(value: i64) -> Option<i64> {
    if value < 0 {
        return None;
    }
    let quotient = value / 2;
    if value % 2 == 0 || quotient % 2 == 0 {
        Some(quotient)
    } else {
        quotient.checked_add(1)
    }
}

pub(crate) fn validate_planned_text(
    placement: PlannedTextPlacement,
    plan: &ResolvedTextPlan,
) -> Result<CanonicalText, Error> {
    let canonical = coordinates::canonical_text(
        placement.position,
        placement.rotation,
        coordinates::CoordinatePrecision::CssQuantum,
    )?;
    validate_text_plan(placement, plan)?;
    Ok(canonical)
}

pub(crate) fn validate_text_plan(
    placement: PlannedTextPlacement,
    plan: &ResolvedTextPlan,
) -> Result<(), Error> {
    let expected_alignment = match placement.anchor {
        TextAnchor::Start => PhysicalTextAlignment::Start,
        TextAnchor::Middle => PhysicalTextAlignment::Center,
        TextAnchor::End => PhysicalTextAlignment::End,
    };
    if plan.style.alignment != expected_alignment {
        return Err(Error::Render(
            "planned text alignment does not match its backend placement".into(),
        ));
    }
    if !plan.style.font_size.is_finite()
        || plan.style.font_size <= 0.0
        || plan.style.stack_source.is_empty()
        || plan.style.stack.is_empty()
        || plan.style.line_height_quanta <= 0
        || plan.line_pitch_quanta <= 0
        || plan.width_quanta < 0
        || plan.height_quanta < 0
    {
        return Err(Error::Render(
            "planned text has invalid resolved style or dimensions".into(),
        ));
    }
    let valid_span = |start: u32, end: u32| {
        let start = start as usize;
        let end = end as usize;
        start <= end
            && end <= plan.source.len()
            && plan.source.is_char_boundary(start)
            && plan.source.is_char_boundary(end)
    };
    let valid_ink = |left: i64, bottom: i64, right: i64, top: i64| left <= right && bottom <= top;
    match (plan.lines.first(), plan.lines.last()) {
        (Some(first), Some(last)) => {
            if plan.first_baseline_quanta != Some(first.translation_y_quanta)
                || plan.last_baseline_quanta != Some(last.translation_y_quanta)
                || plan.height_quanta == 0
            {
                return Err(Error::Render(
                    "planned text baselines do not match its stored lines".into(),
                ));
            }
        }
        (None, None) => {
            if plan.first_baseline_quanta.is_some()
                || plan.last_baseline_quanta.is_some()
                || plan.width_quanta != 0
                || plan.height_quanta != 0
            {
                return Err(Error::Render(
                    "empty planned text has nonempty metrics".into(),
                ));
            }
        }
        _ => unreachable!("a slice cannot have only one of first/last"),
    }
    for (index, line) in plan.lines.iter().enumerate() {
        placement.line_y(plan, line.translation_y_quanta)?;
        if let Some(soft) = line.selected_soft_hyphen {
            if !valid_span(soft.start_byte, soft.end_byte)
                || soft.start_byte < line.source_span.start_byte
                || soft.end_byte != line.source_span.end_byte
                || &plan.source[soft.start_byte as usize..soft.end_byte as usize] != "\u{ad}"
                || !line.runs.iter().any(|run| {
                    run.source_span.start_byte <= soft.start_byte
                        && run.source_span.end_byte >= soft.end_byte
                })
            {
                return Err(Error::Render(
                    "planned text has an invalid selected soft-hyphen span or run".into(),
                ));
            }
        }
        let expected_y = plan
            .first_baseline_quanta
            .and_then(|first| {
                i64::try_from(index)
                    .ok()
                    .and_then(|index| plan.line_pitch_quanta.checked_mul(index))
                    .and_then(|offset| first.checked_add(offset))
            })
            .ok_or_else(|| Error::Render("planned text line offset overflow".into()))?;
        if line.translation_y_quanta != expected_y
            || !valid_span(line.source_span.start_byte, line.source_span.end_byte)
            || line
                .ink_quanta
                .is_some_and(|ink| !valid_ink(ink.left, ink.bottom, ink.right, ink.top))
        {
            return Err(Error::Render(
                "planned text has an invalid line span, translation, or ink box".into(),
            ));
        }
        validate_line_runs(line, &plan.source)?;
    }
    Ok(())
}

fn validate_line_runs(line: &crate::layout::text::TextLinePlan, source: &str) -> Result<(), Error> {
    use crate::layout::text::{ShapedTextRun, TextInkBounds, TextSourceSpan};
    let invalid =
        || Error::Render("planned text has an invalid shaped run, object or glyph ink box".into());
    let within = |span: TextSourceSpan| {
        span.start_byte >= line.source_span.start_byte && span.end_byte <= line.source_span.end_byte
    };
    let valid = |b: TextInkBounds| b.left <= b.right && b.bottom <= b.top;
    let validate = |run: &ShapedTextRun, display: &str| -> Result<(), Error> {
        let span = run.source_span.start_byte as usize..run.source_span.end_byte as usize;
        if run.units_per_em == 0
            || display.get(span.clone()).is_none()
            || !run.ink_quanta.is_none_or(valid)
            || !run.rules.iter().flatten().copied().all(valid)
            || run.glyphs.iter().any(|g| {
                let byte = g.cluster as usize;
                !span.contains(&byte)
                    || !display.is_char_boundary(byte)
                    || !g.ink_quanta.is_none_or(valid)
            })
        {
            return Err(invalid());
        }
        Ok(())
    };
    for run in &line.runs {
        if !within(run.source_span) {
            return Err(invalid());
        }
        validate(run, source)?;
    }
    let mut previous = 0;
    for object in &line.objects {
        crate::operation::check()?;
        let range = object.span.start_byte as usize..object.span.end_byte as usize;
        if !within(object.span)
            || source.get(range).is_none()
            || object.before_run < previous
            || object.before_run > line.runs.len()
            || !object.ink.is_none_or(valid)
        {
            return Err(invalid());
        }
        previous = object.before_run;
        let mut before = 0;
        for rule in &object.rules {
            if rule.before_run < before
                || rule.before_run > object.runs.len()
                || !valid(rule.bounds)
            {
                return Err(invalid());
            }
            before = rule.before_run;
        }
        for fragment in &object.runs {
            validate(&fragment.run, &fragment.source.display)?;
        }
    }
    Ok(())
}

pub(crate) fn validate_rounded_rect(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
) -> Result<CanonicalRoundedRect, Error> {
    coordinates::canonical_rounded_rect(x, y, width, height, radius)
}

pub(crate) fn validate_bracket(
    bracket: &SignificanceBracket,
    style: &BracketStyle,
) -> Result<CanonicalBracket, Error> {
    if !style.width.is_finite() || style.width < 0.0 {
        return Err(Error::Render(
            format!(
                "bracket width must be finite and non-negative; got {}",
                style.width
            )
            .into(),
        ));
    }
    if !style.font_size.is_finite()
        || style.font_size <= 0.0
        || !style.line_height.is_finite()
        || style.line_height <= 0.0
        || !style.label_gap.is_finite()
        || style.label_gap < 0.0
        || !style.tick_height.is_finite()
        || style.tick_height < 0.0
    {
        return Err(Error::Render(
            "bracket style requires positive font size and line height and finite nonnegative gap and tick height"
                .into(),
        ));
    }
    let direction = if style.reversed { -1.0 } else { 1.0 };
    coordinates::canonical_bracket(
        bracket,
        direction * style.tick_height,
        direction * style.label_gap,
    )
}

pub(crate) fn planned_bracket_placement(
    canonical: CanonicalBracket,
    plan: &ResolvedTextPlan,
) -> Result<PlannedTextPlacement, Error> {
    let position = canonical.label_position.value();
    let default = match canonical.orientation {
        BracketOrientation::Vertical => {
            PlannedTextPlacement::baseline(position, TextAnchor::Middle, 0.0)
        }
        BracketOrientation::Horizontal => {
            PlannedTextPlacement::middle(position, TextAnchor::Start, 0.0)
        }
    };
    crate::layout::text::placement::resolve(default, plan, None)
}

pub(crate) fn validate_planned_bracket(
    call: PlannedSignificanceCall<'_>,
) -> Result<CanonicalBracket, Error> {
    let canonical = validate_bracket(call.bracket, call.style)?;
    validate_bracket_label(canonical, call)?;
    Ok(canonical)
}

pub(crate) fn validate_bracket_label(
    canonical: CanonicalBracket,
    call: PlannedSignificanceCall<'_>,
) -> Result<(), Error> {
    let plan = &call.label.plan;
    validate_text_plan(planned_bracket_placement(canonical, plan)?, plan)?;
    if call.label.exact_override != plan.style.exact_override
        || call.bracket.label != plan.original_source()
        || call.style.label_color != plan.style.paint
        || !plan.same_stack(&call.style.font_family)
        || call.style.font_size.to_bits() != plan.style.font_size.to_bits()
        || call.style.weight != plan.style.weight
    {
        return Err(Error::Render(
            "planned significance label does not match its frozen source and style".into(),
        ));
    }
    Ok(())
}

pub(crate) fn with_clip<T>(
    backend: &mut dyn Backend,
    region: PixelRect,
    draw: impl FnOnce(&mut dyn Backend) -> Result<T, Error>,
) -> Result<T, Error> {
    backend.begin_clip(region)?;
    finish_scope(draw(backend), backend.end_clip(), "clip scope")
}

pub(crate) fn with_paint<T>(
    backend: &mut dyn Backend,
    owner: &crate::layout::PanelPath,
    role: crate::layout::PaintRole,
    layer: Option<crate::elements::LayerSlot>,
    draw: impl FnOnce(&mut dyn Backend) -> Result<T, Error>,
) -> Result<T, Error> {
    backend.begin_paint_batch(&crate::layout::PaintBatchRef::new(owner, role, layer))?;
    finish_scope(
        draw(backend),
        backend.end_paint_batch(),
        "semantic paint batch",
    )
}

pub(crate) fn with_layer<T>(
    backend: &mut dyn Backend,
    name: &str,
    draw: impl FnOnce(&mut dyn Backend) -> Result<T, Error>,
) -> Result<T, Error> {
    backend.begin_layer(name)?;
    finish_scope(
        draw(backend),
        backend.end_layer(),
        &format!("layer {name:?}"),
    )
}

pub(crate) fn with_layer_role<T>(
    backend: &mut dyn Backend,
    name: &str,
    role: LayerRole,
    draw: impl FnOnce(&mut dyn Backend) -> Result<T, Error>,
) -> Result<T, Error> {
    backend.begin_layer_with_role(name, role)?;
    finish_scope(
        draw(backend),
        backend.end_layer(),
        &format!("layer {name:?}"),
    )
}

pub(crate) fn finish_scope<T>(
    primary: Result<T, Error>,
    cleanup: Result<(), Error>,
    scope: &str,
) -> Result<T, Error> {
    match (primary, cleanup) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(primary), Ok(())) => Err(primary),
        (Ok(_), Err(Error::Cancelled)) => Err(Error::Cancelled),
        (Ok(_), Err(cleanup)) => Err(Error::Render(
            format!("failed to close {scope}: {cleanup}").into(),
        )),
        (Err(primary), Err(cleanup)) => match primary {
            Error::Render(diagnostic) => Err(Error::Render(diagnostic.map_message(|message| {
                format!("{message}; additionally failed to close {scope}: {cleanup}")
            }))),
            Error::Data(diagnostic) => Err(Error::Data(diagnostic.map_message(|message| {
                format!("{message}; additionally failed to close {scope}: {cleanup}")
            }))),
            error => Err(error),
        },
    }
}

/// Stable declaration coordinates at the actual drawing site. The ordinal
/// distinguishes identical local names in different nested groups.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Declaration {
    pub panel: crate::layout::PanelPath,
    pub layer: Option<crate::elements::LayerSlot>,
    pub ordinal: Option<usize>,
    pub name: std::sync::Arc<str>,
}
