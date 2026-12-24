//! Device views of one immutable, full-size publication.

mod build;
pub(crate) mod capture;
mod paint;
mod resources;
#[cfg(test)]
mod tests;
mod text;
mod vector;
pub(super) use vector::validate_vector;

use std::ops::Range;
use std::sync::Arc;

use crate::composition::ImageRendering;
use crate::coordinates::Affine2D;
use crate::elements::Path2D;
use crate::layout::{PhysicalSize, Rect};
use crate::style::{BlendMode, FillRule, Isolation};
use crate::{Color, Output, Result};

pub use crate::elements::PathCommand as PathVerb;
pub use paint::{PublicationPaint, PublicationStroke, PublicationTile};
pub use resources::{PublicationFont, PublicationImage};
pub use text::PublicationGlyph;

/// An owning snapshot of the final marks and their referenced resources.
/// Coordinates are top-down CSS pixels with the origin at the top left.
/// Clip the initial drawing surface to the full page.
#[derive(Clone)]
pub struct PublicationPage(Arc<Page>);

struct Page {
    accessibility: super::AccessibilityReport,
    size: (f64, f64),
    physical: Option<PhysicalSize>,
    items: Vec<Mark>,
    fonts: Vec<PublicationFont>,
    images: Vec<PublicationImage>,
    description: String,
}

impl Output {
    /// Read the full frozen page without layout, shaping, or format conversion.
    /// The page can outlive this output and be shared between devices.
    pub fn publication_page(&self) -> Result<PublicationPage> {
        self.device_page(false)
    }

    pub(super) fn audit_device_page(
        &self,
        spec: super::audit::PublicationSpec,
    ) -> Result<(PublicationPage, super::audit::color::ColorScopeReview)> {
        build::Builder::default().finish_audit(self, spec)
    }

    pub(super) fn embedded_device_page(&self, transparent: bool) -> Result<PublicationPage> {
        let mut builder = build::Builder::default();
        builder.transparent = transparent;
        builder.text_order = build::TextOrder::Logical;
        builder.diagnostic_names = true;
        builder.finish(self)
    }

    pub(super) fn named_device_page(&self, transparent: bool) -> Result<PublicationPage> {
        let mut builder = build::Builder::default();
        builder.transparent = transparent;
        builder.diagnostic_names = true;
        builder.finish(self)
    }

    pub(super) fn device_page(&self, transparent: bool) -> Result<PublicationPage> {
        let mut builder = build::Builder::default();
        builder.transparent = transparent;
        builder.finish(self)
    }
}

impl PublicationPage {
    /// The same frozen semantic tree as `Output::accessibility`.
    pub fn accessibility(&self) -> &super::AccessibilityReport {
        &self.0.accessibility
    }

    /// Index into `accessibility().nodes()` for this zero-based position in
    /// `items()`. Scopes, decorative paint and out-of-range positions have none.
    pub fn item_node(&self, index: usize) -> Option<usize> {
        self.0.items.get(index)?.node
    }

    /// Original logical viewport, independent of device resolution.
    pub fn size_css_px(&self) -> (f64, f64) {
        self.0.size
    }

    /// Original absolute size request, when present.
    pub fn physical_size(&self) -> Option<PhysicalSize> {
        self.0.physical
    }

    /// Iterate the balanced stream in final paint order. All resources
    /// referenced by a mark can be read directly from that mark.
    pub fn items(&self) -> impl ExactSizeIterator<Item = PublicationItem<'_>> + '_ {
        self.0.items.iter().map(Mark::view)
    }

    pub(super) fn is_math_run(&self, index: usize) -> bool {
        matches!(&self.0.items[index].op, Op::GlyphRun(run) if run.math)
    }

    pub(in crate::output) fn text_run_meta(&self, index: usize) -> Option<(usize, bool, bool)> {
        match &self.0.items.get(index)?.op {
            Op::GlyphRun(run) => Some((run.text_id, run.math, run.panel_tag)),
            _ => None,
        }
    }

    pub(in crate::output) fn item_marker_size(&self, index: usize) -> Option<f64> {
        self.0.items.get(index)?.marker_size
    }

    pub(in crate::output) fn item_inner_stroke_width(&self, index: usize) -> Option<f64> {
        self.0.items.get(index)?.inner_stroke_width
    }

    pub(in crate::output) fn item_is_surface(&self, index: usize) -> bool {
        self.0.items.get(index).is_some_and(|mark| mark.surface)
    }

    /// Distinct native faces in order of first use.
    pub fn fonts(&self) -> &[PublicationFont] {
        &self.0.fonts
    }

    /// Referenced image resources, including pattern tiles and inline graphics.
    pub fn images(&self) -> &[PublicationImage] {
        &self.0.images
    }

    /// Available native text descriptions in paint order, separated by newlines.
    /// An unlabelled graphic contributes no invented description.
    pub fn description(&self) -> &str {
        &self.0.description
    }
}

impl std::fmt::Debug for PublicationPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicationPage")
            .field("size", &self.0.size)
            .field("items", &self.0.items.len())
            .field("fonts", &self.0.fonts.len())
            .field("images", &self.0.images.len())
            .finish_non_exhaustive()
    }
}

/// Immutable contours in the current coordinate system.
#[derive(Debug, Clone)]
pub struct PublicationPath(Arc<Path2D>);

impl PublicationPath {
    pub(super) fn curves(&self) -> kurbo::BezPath {
        self.0.to_kurbo()
    }

    /// Visit the component commands of all contours without flattening curves.
    pub fn verbs(&self) -> impl ExactSizeIterator<Item = PathVerb> + '_ {
        self.0.commands().iter().copied()
    }
}

impl From<Path2D> for PublicationPath {
    fn from(path: Path2D) -> Self {
        Self(Arc::new(path))
    }
}

/// One borrowed operation. Each push scopes subsequent operations until its
/// matching pop. `layer` is the nearest named native drawing layer, if any.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum PublicationItem<'a> {
    /// Concatenate the local-to-parent transform.
    PushTransform(Affine2D),
    /// Intersect the active clip with this filled path.
    PushClip {
        /// All contours in current coordinates.
        path: &'a PublicationPath,
        /// Winding test for the combined contours.
        rule: FillRule,
    },
    /// Composite the entire group once. Opacity below one and non-normal
    /// blending imply isolation even in automatic mode.
    PushGroup {
        /// Opacity applied once at group exit.
        opacity: f64,
        /// How to composite this group against its backdrop.
        blend: BlendMode,
        /// Isolation policy for operations inside the group.
        isolation: Isolation,
    },
    /// Restore the state saved by the corresponding push.
    Pop,
    /// Fill all contours in one operation. Crisp edges use binary coverage.
    Fill {
        /// All contours in current coordinates.
        path: &'a PublicationPath,
        /// Resolved ink of this operation.
        paint: &'a PublicationPaint,
        /// Winding test for the combined contours.
        rule: FillRule,
        /// Use binary edge coverage when true.
        crisp_edges: bool,
        /// Nearest native drawing layer name.
        layer: Option<&'a str>,
    },
    /// Apply a single pen. Complementary gap strokes precede the main stroke.
    Stroke {
        /// All contours in current coordinates.
        path: &'a PublicationPath,
        /// Resolved ink of this operation.
        paint: &'a PublicationPaint,
        /// Resolved pen including dash phase.
        style: &'a PublicationStroke,
        /// Nearest native drawing layer name.
        layer: Option<&'a str>,
    },
    /// Map the whole image to `rect` without another aspect-ratio adjustment.
    Image {
        /// Sealed image resource.
        image: &'a PublicationImage,
        /// Destination rectangle in current coordinates.
        rect: Rect,
        /// Sampling policy for the image.
        sampling: ImageRendering,
        /// Nearest native drawing layer name.
        layer: Option<&'a str>,
    },
    /// Visually ordered glyphs. `span` and clusters are UTF-8 byte positions
    /// in the selected `source`. A construction part can share source text
    /// with other parts; it is not independently selectable.
    GlyphRun {
        /// Face used for all glyphs in this run.
        font: &'a PublicationFont,
        /// Positioned occurrences in visual order.
        glyphs: &'a [PublicationGlyph],
        /// Selected source buffer for this run.
        source: &'a str,
        /// Logical range in `source` in UTF-8 bytes.
        span: Range<usize>,
        /// Em size in CSS pixels.
        font_size: f64,
        /// Resolved ink of this operation.
        paint: Color,
        /// Resolved bidirectional embedding level.
        bidi_level: u8,
        /// Whether these glyphs form part of an assembled symbol.
        construction_part: bool,
        /// Nearest native drawing layer name.
        layer: Option<&'a str>,
    },
}

struct Mark {
    node: Option<usize>,
    layer: Option<Arc<str>>,
    marker_size: Option<f64>,
    inner_stroke_width: Option<f64>,
    surface: bool,
    op: Op,
}

enum Op {
    Transform(Affine2D),
    // Native fragments override the root SVG's non-scaling stroke rule.
    FixedTransform(Affine2D),
    Clip(PublicationPath, FillRule),
    Group(f64, BlendMode, Isolation),
    Pop,
    Fill(PublicationPath, PublicationPaint, FillRule, bool),
    Stroke(PublicationPath, PublicationPaint, PublicationStroke),
    Image(PublicationImage, Rect, ImageRendering),
    GlyphRun(Box<text::Run>),
}

impl Mark {
    fn view(&self) -> PublicationItem<'_> {
        let layer = self.layer.as_deref();
        match &self.op {
            Op::Transform(matrix) | Op::FixedTransform(matrix) => {
                PublicationItem::PushTransform(*matrix)
            }
            Op::Clip(path, rule) => PublicationItem::PushClip { path, rule: *rule },
            Op::Group(opacity, blend, isolation) => PublicationItem::PushGroup {
                opacity: *opacity,
                blend: *blend,
                isolation: *isolation,
            },
            Op::Pop => PublicationItem::Pop,
            Op::Fill(path, paint, rule, crisp) => PublicationItem::Fill {
                path,
                paint,
                rule: *rule,
                crisp_edges: *crisp,
                layer,
            },
            Op::Stroke(path, paint, style) => PublicationItem::Stroke {
                path,
                paint,
                style,
                layer,
            },
            Op::Image(image, rect, sampling) => PublicationItem::Image {
                image,
                rect: *rect,
                sampling: *sampling,
                layer,
            },
            Op::GlyphRun(run) => run.view(layer),
        }
    }
}

// Some readers lose the *near* edge when computing the width of a
// rectangle with a very distant far edge. Limit only axis-aligned fill
// and clip rectangles, leaving one viewport of bleed so no new edge can
// coincide with a visible edge. Never alter a pen, a curve or a hole.
#[expect(
    clippy::float_cmp,
    reason = "only exactly axis-aligned rectangles may be shortened"
)]
pub(super) fn bound_rectangle(curves: &mut kurbo::BezPath, clip: Rect) {
    use kurbo::PathEl::{ClosePath, LineTo, MoveTo};
    let [MoveTo(a), LineTo(b), LineTo(c), LineTo(d), ClosePath] = curves.elements_mut() else {
        return;
    };
    if !((a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y)
        || (a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x))
    {
        return;
    }
    let left = clip.left() - clip.width();
    let top = clip.top() - clip.height();
    let right = clip.left() + 2. * clip.width();
    let bottom = clip.top() + 2. * clip.height();
    for corner in [a, b, c, d] {
        if corner.is_finite() {
            corner.x = corner.x.clamp(left, right);
            corner.y = corner.y.clamp(top, bottom);
        }
    }
}
