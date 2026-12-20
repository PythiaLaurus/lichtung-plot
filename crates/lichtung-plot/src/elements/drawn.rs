//! Frozen native element extraction (`01a`) and stable recipe selectors (`36a`).
//!
//! Ordinary native [`crate::Output`] scenes retain a lightweight [`DrawnRegistry`]
//! captured during the winning layout pass (never constructing a full [`crate::elements::PickFrame`]).
//! Callers extract immutable, self-contained [`DrawnElement`] fragments via
//! [`crate::Output::drawn_element`] / [`crate::Output::drawn_element_in`] and
//! compose them without re-running user callbacks, statistics, or font discovery.

mod picking;
mod text;

use std::fmt;
use std::sync::{Arc, OnceLock};

use crate::coordinates::AxisRef;
use crate::data::{GroupKey, InstanceId};
use crate::elements::drawn_store::HiddenMember;
use crate::elements::projection::{CapturedSecondaryProjection, PanelProjectionMetadata};
use crate::elements::{
    ElementRef, ElementRole, ElementSelection, ElementSide, LayerSlot, MemberKey,
};
use crate::font::canonical::FrozenFontRegistry;
use crate::layout::{InkExtent, PanelPath, PixelRect, Projection, Rect};
use crate::orchestrator::elements_draw::DrawOp;
use crate::render::backend::Backend;
use crate::render::ink::geometry::ClipPath;
use crate::render::svg_backend::SvgBackend;
use crate::render::vector::CanonicalSvgPaint;
use crate::{Error, Output, Result};

/// A stable, process-independent selector identifying a drawn object (or sub-member) inside a
/// rendered native source for `36a` composition DAG recipes (`drawn = { source = ..., selector = ... }`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrawnSelector {
    /// Optional target panel path (e.g. a specific facet panel).
    pub panel: Option<PanelPath>,
    /// Optional owning layer slot (`Primary` or `Added(i)`).
    pub slot: Option<LayerSlot>,
    /// Optional sibling declaration name.
    pub name: Option<String>,
    /// Optional declared semantic role.
    pub role: Option<ElementRole>,
    /// Optional scientific side qualifier (`lower`, `upper`, `left`, `right`).
    pub side: Option<ElementSide>,
    /// Optional owning axis reference (`x`, `y`, secondary, floating).
    pub axis: Option<AxisRef>,
    /// Optional nested zero-based child path inside an authored layer/group.
    pub element_path: Vec<usize>,
    /// Optional mutually exclusive sub-member selection (`row_id`, `row_slot`, `group`, `member`).
    pub selection: Option<ElementSelection>,
}

impl DrawnSelector {
    /// Construct an empty selector; supply at least one narrowing constraint before selecting.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Restrict to a specific target [`PanelPath`].
    #[must_use]
    pub fn panel(mut self, panel: PanelPath) -> Self {
        self.panel = Some(panel);
        self
    }

    /// Restrict to a specific owning [`LayerSlot`].
    #[must_use]
    pub const fn slot(mut self, slot: LayerSlot) -> Self {
        self.slot = Some(slot);
        self
    }

    /// Restrict to a specific sibling declaration name.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Restrict to a specific declared [`ElementRole`].
    #[must_use]
    pub const fn role(mut self, role: ElementRole) -> Self {
        self.role = Some(role);
        self
    }

    /// Restrict to a specific scientific [`ElementSide`].
    #[must_use]
    pub const fn side(mut self, side: ElementSide) -> Self {
        self.side = Some(side);
        self
    }

    /// Restrict to a specific owning [`AxisRef`].
    #[must_use]
    pub fn axis(mut self, axis: AxisRef) -> Self {
        self.axis = Some(axis);
        self
    }

    /// Restrict to a nested zero-based child index path inside an authored layer or group.
    #[must_use]
    pub fn element_path(mut self, path: impl IntoIterator<Item = usize>) -> Self {
        self.element_path = path.into_iter().collect();
        self
    }

    /// Narrow to one stable `SourceRows` identity (`row_id`).
    #[must_use]
    pub fn row_id(mut self, id: usize) -> Self {
        self.selection = Some(ElementSelection::RowId(id));
        self
    }

    /// Narrow to one zero-based positional row slot (`row_slot`).
    #[must_use]
    pub fn row_slot(mut self, slot: usize) -> Self {
        self.selection = Some(ElementSelection::RowSlot(slot));
        self
    }

    /// Narrow to one scientific group key (`group`).
    #[must_use]
    pub fn group(mut self, key: impl Into<GroupKey>) -> Self {
        self.selection = Some(ElementSelection::Group(key.into()));
        self
    }

    /// Narrow to one typed scientific member key (`member`).
    #[must_use]
    pub fn member(mut self, key: MemberKey) -> Self {
        self.selection = Some(ElementSelection::Member(key));
        self
    }

    /// True when at least one narrowing selector field was supplied.
    #[must_use]
    pub fn is_non_empty(&self) -> bool {
        self.panel.is_some()
            || self.slot.is_some()
            || self.name.is_some()
            || self.role.is_some()
            || self.side.is_some()
            || self.axis.is_some()
            || !self.element_path.is_empty()
            || self.selection.is_some()
    }
}

/// An immutable, self-contained native vector fragment extracted from one frozen
/// [`Output`] (`01a`).
///
/// Replaying a [`DrawnElement`] never re-runs user callbacks, statistics, or data
/// projections and never participates in a destination plot's automatic domain.
/// A fragment whose geometry was completely clipped away in the source scene is
/// recorded as *known empty* (`is_empty() == true`, `0×0` extent, zero ink) without
/// synthesizing a `1×1` placeholder.
#[derive(Clone)]
pub struct DrawnElement {
    parts: Arc<[picking::Part]>,
    panel: PanelPath,
    layer_slot: Option<LayerSlot>,
    role: ElementRole,
    name: Option<Arc<str>>,
    origin_css: (f64, f64),
    width: f64,
    height: f64,
    is_empty: bool,
    tight: bool,
    pub(crate) ops: Arc<[DrawOp]>,
    pub(crate) source_root_height: f64,
    cached_output: Arc<OnceLock<Output>>,
    view: Option<Arc<crate::composition::ClippedView>>,
    source: Option<crate::data::DataSourceInfo>,
}

impl fmt::Debug for DrawnElement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DrawnElement")
            .field("panel", &self.panel)
            .field("layer_slot", &self.layer_slot)
            .field("role", &self.role)
            .field("name", &self.name)
            .field("origin_css", &self.origin_css)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("is_empty", &self.is_empty)
            .field("op_count", &self.ops.len())
            .finish_non_exhaustive()
    }
}

impl DrawnElement {
    /// Construct a known-empty frozen fragment (zero ink, no `1×1` placeholder).
    #[must_use]
    pub(crate) fn empty(
        panel: PanelPath,
        layer_slot: Option<LayerSlot>,
        role: ElementRole,
        name: Option<Arc<str>>,
        source_root_height: f64,
    ) -> Self {
        Self {
            panel,
            layer_slot,
            role,
            name,
            origin_css: (0.0, 0.0),
            width: 0.0,
            height: 0.0,
            is_empty: true,
            tight: true,
            ops: Arc::from([]),
            source_root_height,
            cached_output: Arc::new(OnceLock::new()),
            parts: Arc::from([]),
            view: None,
            source: None,
        }
    }

    /// Construct a non-empty or clipped-empty frozen fragment from captured ops and ink bounds.
    #[expect(
        clippy::too_many_arguments,
        reason = "constructs an immutable frozen fragment from its captured registry fields"
    )]
    #[must_use]
    pub(crate) fn from_captured(
        panel: PanelPath,
        layer_slot: Option<LayerSlot>,
        role: ElementRole,
        name: Option<Arc<str>>,
        ink_bounds: Option<Rect>,
        mut ops: Vec<DrawOp>,
        source_root_height: f64,
        fonts: Option<&Arc<FrozenFontRegistry>>,
    ) -> Self {
        let Some(bounds) = ink_bounds else {
            return Self::empty(panel, layer_slot, role, name, source_root_height);
        };
        if bounds.width() <= 0.0 || bounds.height() <= 0.0 || ops.is_empty() {
            return Self::empty(panel, layer_slot, role, name, source_root_height);
        }
        // Bind each originating text op to its own sealed source font registry,
        // preserving earlier embedded fragments' independent registries untouched
        // and dropping operational layout analysis.
        for op in &mut ops {
            if let DrawOp::Text {
                placed,
                fonts: op_fonts,
                capture,
            } = op
            {
                if op_fonts.is_none() {
                    // Deferred native placements seal their own source registry.
                    *op_fonts = capture
                        .as_ref()
                        .and_then(|c| c.get())
                        .and_then(|cmd| cmd.retained_fonts())
                        .or(fonts)
                        .cloned();
                }
                *capture = None;
                placed.plan = placed.plan.without_analysis();
            }
        }
        Self {
            panel,
            layer_slot,
            role,
            name,
            origin_css: (bounds.left(), bounds.top()),
            width: bounds.width(),
            height: bounds.height(),
            is_empty: false,
            tight: false,
            ops: ops.into(),
            source_root_height,
            cached_output: Arc::new(OnceLock::new()),
            parts: Arc::from([]),
            view: None,
            source: None,
        }
    }

    /// Source panel path from which this fragment was extracted.
    #[must_use]
    pub const fn panel(&self) -> &PanelPath {
        &self.panel
    }

    /// Owning scientific layer slot in the source scene, absent for layout elements.
    #[must_use]
    pub const fn layer_slot(&self) -> Option<LayerSlot> {
        self.layer_slot
    }

    /// Semantic role of the extracted declaration.
    #[must_use]
    pub const fn role(&self) -> ElementRole {
        self.role
    }

    /// Optional sibling declaration name in the source scene.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Top-left corner `(left, top)` of the clipped ink bounds in the source scene's CSS pixels.
    #[must_use]
    pub const fn origin(&self) -> (f64, f64) {
        self.origin_css
    }

    /// Clipped ink width in CSS pixels (`0.0` when [`Self::is_empty`] is `true`).
    #[must_use]
    pub const fn width(&self) -> f64 {
        self.width
    }

    /// Clipped ink height in CSS pixels (`0.0` when [`Self::is_empty`] is `true`).
    #[must_use]
    pub const fn height(&self) -> f64 {
        self.height
    }

    /// Source-space clipped ink rectangle in top-down CSS pixels, or `None` when empty.
    #[must_use]
    pub fn ink_bounds(&self) -> Option<Rect> {
        if self.is_empty {
            None
        } else {
            Rect::new(
                self.origin_css.0,
                self.origin_css.1,
                self.width,
                self.height,
            )
            .ok()
        }
    }

    /// Whether this fragment is known-empty (produces zero visible ink).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.is_empty
    }

    /// Retained recipe binding provenance when constructed through `Resolver::content`.
    pub(crate) fn source_info(&self) -> Option<&crate::data::DataSourceInfo> {
        self.source.as_ref()
    }

    pub(crate) fn set_source_info(&mut self, info: Option<crate::data::DataSourceInfo>) {
        self.source = info;
    }

    /// Semantic structural comparison (for element equality).
    pub(crate) fn content_eq(&self, other: &Self) -> bool {
        self.panel == other.panel
            && self.layer_slot == other.layer_slot
            && self.role == other.role
            && self.name == other.name
            && self.is_empty == other.is_empty
            && self.origin_css.0.to_bits() == other.origin_css.0.to_bits()
            && self.origin_css.1.to_bits() == other.origin_css.1.to_bits()
            && self.width.to_bits() == other.width.to_bits()
            && self.height.to_bits() == other.height.to_bits()
            && self.view == other.view
            && self.ops.len() == other.ops.len()
            && self
                .ops
                .iter()
                .zip(other.ops.iter())
                .all(|(a, b)| super::drawn_store::draw_op_eq(a, b))
    }

    /// A non-uniformly fitted fragment cannot be translated op by op: doing
    /// so would lose its stroke, gradient and glyph transforms. Reuse its
    /// frozen vector output when embedded in another authored element.
    pub(crate) fn placed_fragment(
        &self,
        dx: f64,
        dy: f64,
    ) -> Result<Option<crate::composition::PlacedContent>> {
        use crate::composition::{FixedSource, PlacedContent};
        if self.view.is_none() {
            return Ok(None);
        }
        let Some(output) = self.to_output()? else {
            return Ok(None);
        };
        let (x, y) = self.origin();
        PlacedContent::at(
            FixedSource::frozen(output),
            (x + dx, y + dy),
            [None, None],
            crate::layout::Anchor::TopLeft,
            crate::composition::ImageRendering::Auto,
        )
        .map(Some)
    }

    /// Materialize this frozen fragment into a standalone transparent [`Output`]
    /// whose viewport `(0, 0, width, height)` tightly frames its clipped source ink.
    /// Returns `Ok(None)` when [`Self::is_empty`] is `true`.
    pub(crate) fn to_output(&self) -> Result<Option<Output>> {
        let Some(rect) = self.ink_bounds() else {
            return Ok(None);
        };
        if let Some(existing) = self.cached_output.get() {
            return Ok(Some(existing.clone()));
        }
        let out = render_ops_in_view(
            Arc::clone(&self.ops),
            OpBounds {
                rect,
                tight: self.tight,
            },
            self.source_root_height,
            None,
            self.view.as_ref().map(|v| v.view),
        )?;
        let _ = self.cached_output.set(out.clone());
        Ok(Some(out))
    }
}

/// A replay viewport can enclose ink without proving its extrema (for
/// example a text metric box, a pattern, or an explicit local viewport).
#[derive(Clone, Copy)]
pub(crate) struct OpBounds {
    pub(crate) rect: Rect,
    tight: bool,
}

impl OpBounds {
    pub(crate) fn viewport(rect: Rect) -> Self {
        Self { rect, tight: false }
    }
}

/// The same frozen operands as replay, without retaining a DrawnElement
/// (which would create a cycle through its cached Output).
pub(crate) struct FragmentInk {
    ops: Arc<[DrawOp]>,
    bounds: OpBounds,
    source_root_height: f64,
    view: Option<crate::composition::NativeViewport>,
}

impl FragmentInk {
    pub(crate) fn exact_ink(&self, clip: Rect, viewport: Rect) -> Result<InkExtent> {
        if self.bounds.tight && clip.contains(viewport) {
            return Ok(InkExtent::Bounds(viewport));
        }
        // A new crop can cut through a hole or between marks. Undo the
        // fragment translation and any original fit before clipping paths.
        let (ox, oy) = (self.bounds.rect.left(), self.bounds.rect.top());
        let page = Rect::new(
            clip.left() + ox,
            clip.top() + oy,
            clip.width(),
            clip.height(),
        )?;
        let local = if let Some(view) = self.view {
            let Some(local) = view.local_clip(page)? else {
                return Ok(InkExtent::Empty);
            };
            local
        } else {
            page
        };
        let Some(ink) = clipped_ink_bounds_inner(
            &self.ops,
            &[local],
            self.source_root_height,
            None,
            InkPurpose::Continuous,
        )?
        else {
            return Ok(InkExtent::Empty);
        };
        if !ink.tight {
            return Ok(InkExtent::Unknown);
        }
        let rect = match self.view {
            Some(view) => view.page(ink.rect)?,
            None => ink.rect,
        };
        Ok(InkExtent::Bounds(Rect::new(
            rect.left() - ox,
            rect.top() - oy,
            rect.width(),
            rect.height(),
        )?)
        .clipped(clip))
    }
}

/// Replay captured operations in a transparent viewport, shifting its
/// top-down CSS origin to (0, 0).
pub(crate) fn render_ops_to_output(
    mut ops: Vec<DrawOp>,
    bounds: OpBounds,
    source_root_height: f64,
    fonts: Option<&Arc<FrozenFontRegistry>>,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<Output> {
    if let Some(picks) = picks {
        picks.set_scene(pick_ops(
            &ops,
            bounds.rect,
            source_root_height,
            fonts,
            None,
            None,
        )?);
        ops.retain(|op| !matches!(op, DrawOp::BeginPickOwner(_) | DrawOp::EndPickOwner));
    }
    render_ops_in_view(ops, bounds, source_root_height, fonts, None)
}

fn render_ops_in_view(
    ops: impl AsRef<[DrawOp]> + Into<Arc<[DrawOp]>>,
    bounds: OpBounds,
    source_root_height: f64,
    fonts: Option<&Arc<FrozenFontRegistry>>,
    view: Option<crate::composition::NativeViewport>,
) -> Result<Output> {
    let (w, h) = (bounds.rect.width(), bounds.rect.height());
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return Err(Error::Render(
            "frozen vector fragment dimensions must be finite and positive".into(),
        ));
    }
    let mut backend = SvgBackend::in_memory_with_frozen_fonts(w, h, fonts.cloned());
    Backend::begin(&mut backend, w, h)?;
    let (ox, oy) = (bounds.rect.left(), bounds.rect.top());
    let needs_shift = ox != 0.0 || oy != 0.0;
    if needs_shift {
        backend.begin_translate_group(-ox, -oy)?;
    }
    if let Some(view) = view {
        backend.begin_native_view(view)?;
    }
    let vector_only = emit_fragment(
        &mut backend,
        ops.as_ref(),
        h,
        source_root_height,
        fonts,
        None,
    )?;
    if view.is_some() {
        backend.end_layer()?;
    }
    if needs_shift {
        backend.end_translate_group()?;
    }
    Backend::end(&mut backend)?;
    let mut scene = crate::scene::RenderedScene::new(
        crate::layout::RootSize::new(w, h),
        backend.into_output(),
    )?;
    // Text needs frozen glyph outlines rather than layout boxes, and
    // inline image support depends on source alpha. Use scene replay for
    // those instead of retaining layout analysis or duplicating image data.
    if vector_only {
        scene = scene.with_fragment_ink(FragmentInk {
            ops: ops.into(),
            bounds,
            source_root_height,
            view,
        });
    }
    Ok(Output::new(scene))
}

fn pick_ops(
    ops: &[DrawOp],
    bounds: Rect,
    source_root_height: f64,
    fonts: Option<&Arc<FrozenFontRegistry>>,
    view: Option<crate::composition::NativeViewport>,
    owners: Option<&mut picking::Owners<'_>>,
) -> Result<crate::elements::picking_scene::PickScene> {
    let (w, h) = (bounds.width(), bounds.height());
    let mut backend = crate::elements::picking_scene::PickSceneBuilder::new(fonts.cloned());
    backend.begin(w, h)?;
    let object = Rect::new(0., 0., w, h)?;
    backend.begin_native_view(crate::composition::NativeViewport {
        local: bounds,
        object,
        frame: object,
        layout_height: h,
    })?;
    if let Some(view) = view {
        backend.begin_native_view(view)?;
    }
    emit_fragment(&mut backend, ops, h, source_root_height, fonts, owners)?;
    if view.is_some() {
        backend.end_layer()?;
    }
    backend.end_layer()?;
    backend.end()?;
    backend.finish()
}

fn emit_fragment(
    backend: &mut dyn Backend,
    ops: &[DrawOp],
    h: f64,
    source_root_height: f64,
    fonts: Option<&Arc<FrozenFontRegistry>>,
    mut owners: Option<&mut picking::Owners<'_>>,
) -> Result<bool> {
    let y_shift = h - source_root_height;
    let mut vector_only = true;
    for (index, op) in ops.iter().enumerate() {
        crate::operation::check()?;
        let owner = if let Some(owners) = owners.as_deref_mut() {
            // IDs from an earlier operation have no meaning in this arena.
            if matches!(op, DrawOp::BeginPickOwner(_) | DrawOp::EndPickOwner) {
                continue;
            }
            owners.owner(index, op)?
        } else {
            None
        };
        if let Some(id) = owner {
            backend.begin_pick_owner(id);
        }
        match op {
            DrawOp::BeginRectClip(r) => {
                // `SvgBackend::begin_clip` converts y-up `r` via `top = self.height - r.y1`.
                // Adjusting by `h - source_root_height` yields the exact original CSS top/bottom
                // inside the outer `<g transform="translate(-ox -oy)">` frame.
                let adjusted = PixelRect::new(r.x0, r.x1, r.y0 + y_shift, r.y1 + y_shift);
                backend.begin_clip(adjusted)?;
            }
            DrawOp::BeginPathClip { contour, fill_rule } => {
                backend.begin_path_clip(contour, *fill_rule)?;
            }
            DrawOp::EndClip => backend.end_clip()?,
            DrawOp::BeginGroup {
                opacity,
                blend,
                isolation,
            } => backend.begin_composite_group(*opacity, *blend, *isolation)?,
            DrawOp::EndGroup => backend.end_composite_group()?,
            DrawOp::Declaration(owner) => backend.declaration(owner.as_ref())?,
            DrawOp::BeginPickOwner(id) => backend.begin_pick_owner(*id),
            DrawOp::EndPickOwner => backend.end_pick_owner(),
            DrawOp::Path(vp) => backend.draw_vector_path(vp)?,
            DrawOp::Image(img) => {
                vector_only = false;
                backend.draw_inline_image(img)?;
            }
            DrawOp::Frozen(placed) => backend.draw_fixed_content(placed)?,
            DrawOp::Text {
                placed,
                fonts: op_fonts,
                ..
            } => {
                vector_only = false;
                let shifted = placed.shifted(0.0, y_shift);
                let source_fonts = op_fonts.as_ref().or(fonts).ok_or_else(|| {
                    Error::Render(
                        "frozen text capture: frozen text fragment is missing its retained font registry"
                            .into(),
                    )
                })?;
                backend.draw_frozen_text(shifted.placement, &shifted.plan, source_fonts)?;
            }
        }
        if owner.is_some() {
            backend.end_pick_owner();
        }
    }
    Ok(vector_only)
}

/// Captured frozen operation payload inside one [`DrawnEntry`].
#[derive(Debug, Clone)]
pub(crate) enum DrawnPayload {
    /// Materialize group ink only after the final text commands have been captured.
    Owned(Arc<[DrawOp]>),
    /// Shared immutable compact arena with lazy declaration and sub-member extraction.
    Indexed(Arc<super::drawn_store::IndexedDrawnOps>),
}

/// Pairwise labels are part of a separate canonical bracket command,
/// outside the primary mark arena and its clip scopes.
#[derive(Debug, Clone)]
pub(crate) struct BracketText {
    pub(crate) member: MemberKey,
    pub(crate) command: Arc<crate::text::target::TextCapture>,
}

/// One captured drawable entry retained by a rendered scene's [`DrawnRegistry`].
#[derive(Debug, Clone)]
pub(crate) struct DrawnEntry {
    placed: Option<Arc<crate::composition::ClippedView>>,
    pub(crate) reference: ElementRef,
    /// A declaration excluded before emission owns no extractable fragment.
    pub(crate) metadata_only: bool,
    pub(crate) name: Option<Arc<str>>,
    pub(crate) panel: PanelPath,
    pub(crate) axis: Option<AxisRef>,
    // A group shares the full path of its first captured descendant.
    path: Arc<[usize]>,
    depth: usize,
    pub(crate) payload: DrawnPayload,
    pub(crate) source_root_height: f64,
    /// When `Some`, extracting this individual child cannot faithfully reproduce
    /// joint compositing (isolated opacity `< 1.0` or non-normal blend across
    /// overlapping siblings) and must direct the caller to the enclosing group.
    pub(crate) blocked_by_group: Option<(ElementRef, Option<Arc<str>>)>,
    /// Optional member selections explicitly suppressed by `visible = false` overrides.
    pub(crate) hidden_members: Option<Arc<[HiddenMember]>>,
    pub(crate) brackets: Option<Arc<[BracketText]>>,
}

impl DrawnEntry {
    fn element_path(&self) -> &[usize] {
        &self.path[..self.depth]
    }

    /// Entries are appended in preorder and completed in postorder. A sole
    /// visible child group has already captured the very same wrapped paint,
    /// including the parent's scopes. Keep the parent's own address.
    pub(crate) fn finish_group(
        entries: &mut [Self],
        path: &[usize],
        sole_group: bool,
        capture: impl FnOnce() -> Result<Vec<DrawOp>>,
    ) -> Result<()> {
        let (entry, descendants) = entries.split_first_mut().expect("captured group");
        entry.depth = path.len();
        if let Some(child) = descendants.first() {
            entry.path = Arc::clone(&child.path);
            if sole_group {
                entry.payload = child.payload.clone();
                return Ok(());
            }
        } else {
            entry.path = path.into();
        }
        entry.payload = DrawnPayload::Owned(capture()?.into());
        Ok(())
    }

    /// Declaration coordinates shared by fragment and text selection.
    /// The caller handles names, member domains and eligibility for paint.
    fn matches_address(&self, selector: &DrawnSelector, panel: Option<&PanelPath>) -> bool {
        panel.is_none_or(|p| &self.panel == p)
            && selector
                .slot
                .is_none_or(|s| self.reference.layer_slot() == Some(s))
            && selector.role.is_none_or(|r| self.reference.role() == r)
            && selector
                .side
                .is_none_or(|s| self.reference.side() == Some(s))
            && selector
                .axis
                .as_ref()
                .is_none_or(|a| self.axis.as_ref() == Some(a))
            && (selector.element_path.is_empty() || self.element_path() == selector.element_path)
    }

    /// A replacement can reuse a slot and its group keys. Scientific children
    /// name their owning layer directly; nested authored leaves carry the
    /// layer's birth as their domain revision, even below a group ancestor.
    fn child_of_layer(&self, layer: &ElementRef) -> bool {
        let child = &self.reference;
        child.role() != ElementRole::Layer
            && child.root_id() == layer.root_id()
            && child.ancestors() == layer.ancestors()
            && child.placement_id() == layer.placement_id()
            && child.declaring_panel() == layer.declaring_panel()
            && child.layer_slot() == layer.layer_slot()
            && child.component_root() == layer.component_root()
            && (child.parent_id() == Some(layer.instance())
                || (self.depth > 1 && child.domain_revision() == Some(layer.instance())))
    }

    pub(crate) fn owned(
        reference: ElementRef,
        name: Option<Arc<str>>,
        panel: PanelPath,
        axis: Option<AxisRef>,
        element_path: Vec<usize>,
        ops: Vec<DrawOp>,
        source_root_height: f64,
    ) -> Self {
        Self {
            reference,
            metadata_only: false,
            name,
            panel,
            axis,
            depth: element_path.len(),
            path: element_path.into(),
            payload: DrawnPayload::Owned(ops.into()),
            source_root_height,
            blocked_by_group: None,
            hidden_members: None,
            brackets: None,
            placed: None,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "constructs an indexed DrawnEntry sharing a compact DrawnStore arena"
    )]
    pub(crate) fn indexed(
        reference: ElementRef,
        name: Option<Arc<str>>,
        panel: PanelPath,
        axis: Option<AxisRef>,
        element_path: Vec<usize>,
        indexed: Arc<super::drawn_store::IndexedDrawnOps>,
        source_root_height: f64,
        blocked_by_group: Option<(ElementRef, Option<Arc<str>>)>,
        hidden_members: Option<Arc<[HiddenMember]>>,
    ) -> Self {
        Self {
            reference,
            metadata_only: false,
            name,
            panel,
            axis,
            depth: element_path.len(),
            path: element_path.into(),
            payload: DrawnPayload::Indexed(indexed),
            source_root_height,
            blocked_by_group,
            hidden_members,
            brackets: None,
            placed: None,
        }
    }

    fn is_member_hidden(&self, sel: &ElementSelection) -> bool {
        self.hidden_members
            .as_ref()
            .is_some_and(|list| list.iter().any(|member| member.matches(sel)))
    }

    fn matches_member(&self, sel: &ElementSelection) -> bool {
        if self.reference.selection() == Some(sel) {
            return true;
        }
        if self.reference.selection().is_some() {
            return false;
        }
        match &self.payload {
            DrawnPayload::Owned(_) => false,
            DrawnPayload::Indexed(idx) => idx.has_member(sel),
        }
    }
}

/// Coordinate domain kind of one captured primary panel axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanelAxisKind {
    Numeric,
    Temporal(crate::coordinates::time::TemporalKind),
    Categorical,
    Unprojected,
}

/// Recorded winning-pass projection metadata for one rendered native panel.
#[derive(Debug)]
pub(crate) struct CapturedPanelProjection {
    pub(crate) panel: PanelPath,
    pub(crate) projection: std::panic::AssertUnwindSafe<Projection>,
    pub(crate) root_size: (f64, f64),
    pub(crate) root_id: InstanceId,
    pub(crate) axis_kinds: [PanelAxisKind; 2],
    pub(crate) metadata: Arc<PanelProjectionMetadata>,
}

impl Clone for CapturedPanelProjection {
    fn clone(&self) -> Self {
        Self {
            panel: self.panel.clone(),
            projection: std::panic::AssertUnwindSafe(self.projection.0.clone()),
            root_size: self.root_size,
            root_id: self.root_id.clone(),
            axis_kinds: self.axis_kinds,
            metadata: Arc::clone(&self.metadata),
        }
    }
}

impl CapturedPanelProjection {
    pub(crate) const fn is_scientific(&self) -> bool {
        !matches!(self.axis_kinds[0], PanelAxisKind::Unprojected)
            && !matches!(self.axis_kinds[1], PanelAxisKind::Unprojected)
    }

    fn resolve_data_side(
        &self,
        side: usize,
        coordinate: &crate::coordinates::DataCoordinate,
        axis_name: &str,
    ) -> Result<f64> {
        if matches!(self.axis_kinds[side], PanelAxisKind::Unprojected) {
            return Err(Error::Data(
                format!(
                    "panel {:?} has no scientific {axis_name} projection",
                    self.panel
                )
                .into(),
            ));
        }
        self.metadata
            .resolve_side(side, coordinate, axis_name)?
            .ok_or_else(|| {
                Error::Data(
                    format!("project {axis_name}: coordinate is absent from the frozen panel axis")
                        .into(),
                )
            })
    }

    #[expect(
        clippy::too_many_lines,
        reason = "prevalidates primary, converted and independent secondary coordinates without callbacks"
    )]
    fn prepare_data_side<'a>(
        &'a self,
        side: usize,
        coordinate: &crate::coordinates::DataCoordinate,
        selected: Option<&AxisRef>,
        axis_name: &str,
    ) -> Result<PreparedMath<'a>> {
        use crate::coordinates::time::TemporalKind;
        use crate::text::position::DataValue;
        let default = if side == 0 { AxisRef::X } else { AxisRef::Y };
        let axis = selected.unwrap_or(&default);
        let axis_side = if side == 0 {
            crate::layout::AxisSide::Bottom
        } else {
            crate::layout::AxisSide::Left
        };
        match axis {
            AxisRef::X | AxisRef::Y => {
                let expected = if side == 0 { AxisRef::X } else { AxisRef::Y };
                if *axis != expected {
                    return Err(Error::Data(
                        format!("project {axis_name}: invalid scientific axis selection {axis:?}")
                            .into(),
                    ));
                }
                let value = self.resolve_data_side(side, coordinate, axis_name)?;
                self.projection
                    .0
                    .precheck_axis_value(axis_side, value, axis_name)?;
                Ok(PreparedMath::Primary(value))
            }
            AxisRef::Secondary { side: sec_side, .. } => {
                if sec_side.is_horizontal() != (side == 0) {
                    return Err(Error::Data(
                        format!(
                            "project {axis_name}: selected secondary axis {axis:?} has the wrong orientation"
                        )
                        .into(),
                    ));
                }
                let entry = self
                    .metadata
                    .secondary
                    .iter()
                    .find(|entry| &entry.axis == axis)
                    .ok_or_else(|| {
                        Error::Data(
                            format!(
                                "project {axis_name}: panel {:?} has no frozen secondary axis {axis:?}",
                                self.panel
                            )
                            .into(),
                        )
                    })?;
                match &entry.projection {
                    CapturedSecondaryProjection::Converted { transform, .. } => {
                        if matches!(self.axis_kinds[side], PanelAxisKind::Unprojected) {
                            return Err(Error::Data(
                                format!(
                                    "panel {:?} has no scientific {axis_name} projection",
                                    self.panel
                                )
                                .into(),
                            ));
                        }
                        if matches!(self.axis_kinds[side], PanelAxisKind::Categorical) {
                            return Err(Error::Data(
                                format!(
                                    "project {axis_name}: converted secondary axis {axis:?} requires a continuous primary axis"
                                )
                                .into(),
                            ));
                        }
                        self.projection
                            .0
                            .precheck_primary_axis(axis_side, axis_name)?;
                        let secondary = match &coordinate.0 {
                            DataValue::Numeric(value) => value.get(),
                            _ => {
                                return Err(Error::Data(
                                    format!(
                                        "project {axis_name}: expected finite numeric coordinate matching the converted secondary axis"
                                    )
                                    .into(),
                                ));
                            }
                        };
                        let inverse =
                            transform
                                .evaluate_inverse_static(secondary)
                                .map_err(|error| {
                                    error.with_prefix(&format!(
                                        "project {axis_name} secondary inverse"
                                    ))
                                })?;
                        match inverse {
                            Some(primary) => {
                                self.projection
                                    .0
                                    .precheck_axis_value(axis_side, primary, axis_name)?;
                                Ok(PreparedMath::ConvertedPrimary(primary))
                            }
                            None => Ok(PreparedMath::Converted {
                                transform,
                                secondary,
                            }),
                        }
                    }
                    CapturedSecondaryProjection::Independent {
                        range: _,
                        scale,
                        mapping,
                        breaks,
                        temporal,
                    } => {
                        self.projection
                            .0
                            .precheck_scaled_mapping(mapping, axis_name)?;
                        let value = if let Some(temporal) = temporal {
                            let raw = match (&coordinate.0, temporal.kind) {
                                (DataValue::Date(value), TemporalKind::Date) => {
                                    i128::from(value.days_since_epoch())
                                }
                                (DataValue::Instant(value), TemporalKind::Instant) => {
                                    value.unix_ns()
                                }
                                (DataValue::Duration(value), TemporalKind::Duration) => {
                                    value.nanoseconds()
                                }
                                _ => {
                                    return Err(Error::Data(
                                        format!(
                                            "project {axis_name}: expected {} coordinate matching the actual temporal axis",
                                            temporal.kind.label()
                                        )
                                        .into(),
                                    ));
                                }
                            };
                            temporal.to_display(raw)?
                        } else {
                            match &coordinate.0 {
                                DataValue::Numeric(value) => value.get(),
                                _ => {
                                    return Err(Error::Data(
                                        format!(
                                            "project {axis_name}: expected finite numeric coordinate matching the actual secondary axis"
                                        )
                                        .into(),
                                    ));
                                }
                            }
                        };
                        if breaks.iter().any(|b| b.contains_open(value)) {
                            return Err(Error::Data(
                                format!(
                                    "project {axis_name}: secondary coordinate {value} lies inside an open axis break"
                                )
                                .into(),
                            ));
                        }
                        let evaluated =
                            scale.evaluate_projection_value(value).map_err(|error| {
                                error.with_prefix(&format!("project {axis_name} secondary scale"))
                            })?;
                        let input = match evaluated {
                            Some(scaled) => IndependentInput::Scaled(scaled),
                            None => IndependentInput::Deferred(value),
                        };
                        Ok(PreparedMath::Independent {
                            scale,
                            mapping,
                            input,
                        })
                    }
                }
            }
            AxisRef::Floating(_) => Err(Error::Data(
                format!("project {axis_name}: invalid scientific axis selection {axis:?}").into(),
            )),
        }
    }

    fn apply_prepared_math(
        &self,
        side: usize,
        prepared: PreparedMath<'_>,
        axis_name: &str,
    ) -> Result<f64> {
        let axis_side = if side == 0 {
            crate::layout::AxisSide::Bottom
        } else {
            crate::layout::AxisSide::Left
        };
        match prepared {
            PreparedMath::Primary(value) | PreparedMath::ConvertedPrimary(value) => {
                self.projection.0.try_project_axis(axis_side, value)
            }
            PreparedMath::Converted {
                transform,
                secondary,
            } => {
                let primary = transform.inverse(secondary).map_err(|error| {
                    error.with_prefix(&format!("project {axis_name} secondary inverse"))
                })?;
                self.projection.0.try_project_axis(axis_side, primary)
            }
            PreparedMath::Independent {
                scale,
                mapping,
                input,
            } => {
                let scaled = match input {
                    IndependentInput::Scaled(value) => value,
                    IndependentInput::Deferred(value) => scale.forward(value).map_err(|error| {
                        error.with_prefix(&format!("project {axis_name} secondary scale"))
                    })?,
                };
                self.projection
                    .0
                    .try_project_scaled_mapping(axis_side, mapping, scaled, axis_name)
            }
        }
    }

    fn ensure_separable_secondary(
        &self,
        x_axis: Option<&AxisRef>,
        y_axis: Option<&AxisRef>,
    ) -> Result<()> {
        let secondary = matches!(x_axis, Some(AxisRef::Secondary { .. }))
            || matches!(y_axis, Some(AxisRef::Secondary { .. }));
        if secondary && self.projection.0.has_custom_coordinates() {
            return Err(Error::Data(
                "PlacePoint::project secondary axes cannot be used with joint non-separable 2D coordinate projections"
                    .into(),
            ));
        }
        Ok(())
    }

    fn finish_css(&self, px: f64, py_up: f64) -> Result<(f64, f64)> {
        let css_y = self.root_size.1 - py_up;
        if !px.is_finite() || !css_y.is_finite() {
            return Err(Error::Data(
                "projected placement coordinates are not finite".into(),
            ));
        }
        Ok((px, css_y))
    }

    pub(crate) fn project_data_pair_css(
        &self,
        x_coord: &crate::coordinates::DataCoordinate,
        y_coord: &crate::coordinates::DataCoordinate,
        x_axis: Option<&AxisRef>,
        y_axis: Option<&AxisRef>,
    ) -> Result<(f64, f64)> {
        self.ensure_separable_secondary(x_axis, y_axis)?;
        if self.projection.0.has_custom_coordinates() {
            let x = self.resolve_data_side(0, x_coord, "x-axis")?;
            let y = self.resolve_data_side(1, y_coord, "y-axis")?;
            let (px, py_up) = self.projection.0.try_project(x, y)?;
            return self.finish_css(px, py_up);
        }
        let prepared_x = self.prepare_data_side(0, x_coord, x_axis, "x-axis")?;
        let prepared_y = self.prepare_data_side(1, y_coord, y_axis, "y-axis")?;
        let px = self.apply_prepared_math(0, prepared_x, "x-axis")?;
        let py_up = self.apply_prepared_math(1, prepared_y, "y-axis")?;
        self.finish_css(px, py_up)
    }

    /// Convert physical coordinates in the destination panel, before the
    /// selected axis mapping and final CSS offset.
    pub(crate) fn project_pin(
        &self,
        position: &crate::coordinates::DataPosition,
        units: &[Option<crate::units::Unit>; 2],
        axes: [Option<&AxisRef>; 2],
    ) -> Result<(f64, f64)> {
        use crate::coordinates::DataCoordinate;
        let coordinate = |side: usize, value: &DataCoordinate| -> Result<DataCoordinate> {
            let Some(unit) = &units[side] else {
                return Ok(value.clone());
            };
            let selected = self.resolve_axis(side, axes[side])?;
            let measurement = self
                .metadata
                .measurement(&selected.axis)
                .ok_or_else(|| Error::Data("the frozen axis has no physical unit".into()))?;
            let raw = value.get_numeric_value().ok_or_else(|| {
                Error::Data("physical positions require numeric coordinates".into())
            })?;
            DataCoordinate::numeric(
                unit.converter_in(&measurement.effective, measurement.equivalency)?
                    .convert(raw)?,
            )
        };
        if units.iter().all(Option::is_none) {
            return self.project_position_css(position, axes[0], axes[1]);
        }
        let x =
            coordinate(0, position.get_x()).map_err(|e| e.at_panel("projected x", &self.panel))?;
        let y =
            coordinate(1, position.get_y()).map_err(|e| e.at_panel("projected y", &self.panel))?;
        self.project_data_pair_css(&x, &y, axes[0], axes[1])
    }

    pub(crate) fn project_position_css(
        &self,
        point: &crate::coordinates::DataPosition,
        x_axis: Option<&AxisRef>,
        y_axis: Option<&AxisRef>,
    ) -> Result<(f64, f64)> {
        self.project_data_pair_css(point.get_x(), point.get_y(), x_axis, y_axis)
    }

    fn text_panel_box(&self, needed: bool) -> Result<Option<(f64, f64, f64, f64)>> {
        if !needed {
            return Ok(None);
        }
        let (x0, x1, y0, y1) = self.projection.0.pixel_box();
        if ![x0, x1, y0, y1].into_iter().all(f64::is_finite) || x1 <= x0 || y1 <= y0 {
            return Err(Error::Data("panel has an invalid projection box".into()));
        }
        Ok(Some((x0, x1, y0, y1)))
    }

    fn prepare_text_coordinate<'a>(
        &'a self,
        side: usize,
        coordinate: &crate::text::TextCoordinate,
        panel_box: Option<(f64, f64, f64, f64)>,
        original_viewport: crate::layout::Rect,
        selected: Option<&AxisRef>,
        axis_name: &str,
    ) -> Result<PreparedTextCoordinate<'a>> {
        use crate::text::position::Coordinate;
        match &coordinate.0 {
            Coordinate::Data(coord) => Ok(PreparedTextCoordinate::Data(
                self.prepare_data_side(side, coord, selected, axis_name)?,
            )),
            Coordinate::Panel(frac) => {
                let (x0, x1, y0, y1) = panel_box.expect("validated panel box");
                let value = if side == 0 {
                    x0 + frac.get() * (x1 - x0)
                } else {
                    let py_up = y0 + frac.get() * (y1 - y0);
                    self.root_size.1 - py_up
                };
                Ok(PreparedTextCoordinate::Css(value))
            }
            Coordinate::Figure(frac) => {
                let value = if side == 0 {
                    original_viewport.left() + frac.get() * original_viewport.width()
                } else {
                    original_viewport.top() + (1.0 - frac.get()) * original_viewport.height()
                };
                Ok(PreparedTextCoordinate::Css(value))
            }
        }
    }

    fn apply_text_coordinate(
        &self,
        side: usize,
        prepared: PreparedTextCoordinate<'_>,
        axis_name: &str,
    ) -> Result<f64> {
        match prepared {
            PreparedTextCoordinate::Data(math) => {
                let value = self.apply_prepared_math(side, math, axis_name)?;
                Ok(if side == 0 {
                    value
                } else {
                    self.root_size.1 - value
                })
            }
            PreparedTextCoordinate::Css(value) => Ok(value),
        }
    }

    pub(crate) fn project_text_coordinates_css(
        &self,
        x: &crate::text::TextCoordinate,
        y: &crate::text::TextCoordinate,
        original_viewport: crate::layout::Rect,
        x_axis: Option<&AxisRef>,
        y_axis: Option<&AxisRef>,
    ) -> Result<(f64, f64)> {
        use crate::text::position::Coordinate;
        self.ensure_separable_secondary(x_axis, y_axis)?;
        match (&x.0, &y.0) {
            (Coordinate::Data(dx), Coordinate::Data(dy)) => {
                self.project_data_pair_css(dx, dy, x_axis, y_axis)
            }
            (Coordinate::Data(_), _) | (_, Coordinate::Data(_))
                if self.projection.0.has_custom_coordinates() =>
            {
                Err(Error::Data(
                    "cannot mix a single scientific data coordinate with panel or figure fractions on a joint non-separable 2D coordinate projection; supply both data coordinates or pure fractions"
                        .into(),
                ))
            }
            _ => {
                let needs_panel = matches!(&x.0, Coordinate::Panel(_))
                    || matches!(&y.0, Coordinate::Panel(_));
                let panel_box = self.text_panel_box(needs_panel)?;
                let prepared_x = self.prepare_text_coordinate(
                    0,
                    x,
                    panel_box,
                    original_viewport,
                    x_axis,
                    "x-axis",
                )?;
                let prepared_y = self.prepare_text_coordinate(
                    1,
                    y,
                    panel_box,
                    original_viewport,
                    y_axis,
                    "y-axis",
                )?;
                let css_x = self.apply_text_coordinate(0, prepared_x, "x-axis")?;
                let css_y = self.apply_text_coordinate(1, prepared_y, "y-axis")?;
                if !css_x.is_finite() || !css_y.is_finite() {
                    return Err(Error::Data(
                        "projected placement coordinates are not finite".into(),
                    ));
                }
                Ok((css_x, css_y))
            }
        }
    }
}

/// Sparse per-level index over the accepted winning panel projections.
#[derive(Debug, Default)]
pub(crate) struct ProjectionIndex {
    by_path: std::collections::HashMap<PanelPath, usize>,
    subtree_count: Vec<usize>,
    subtree_first: Vec<Option<usize>>,
    subtree_scientific_count: Vec<usize>,
    subtree_scientific_first: Vec<Option<usize>>,
}

impl ProjectionIndex {
    fn level_table<T: Clone>(len: usize, value: T, owner: &str) -> Result<Vec<T>> {
        let mut table = Vec::new();
        crate::layout::fit::reserve(&mut table, len, owner)?;
        crate::operation::checkpoint()?;
        table.resize(len, value);
        Ok(table)
    }

    pub(crate) fn new(
        panels: &[CapturedPanelProjection],
        panel_levels: &[usize],
        level_count: usize,
        parents: &[Option<usize>],
    ) -> Result<Self> {
        let mut by_path = std::collections::HashMap::new();
        crate::operation::checkpoint()?;
        by_path.try_reserve(panels.len()).map_err(|error| {
            Error::Render(format!("projection path index reservation: {error}").into())
        })?;
        crate::operation::checkpoint()?;
        let mut subtree_count =
            Self::level_table(level_count, 0_usize, "projection subtree counts")?;
        let mut subtree_first =
            Self::level_table(level_count, None, "projection subtree first panels")?;
        let mut subtree_scientific_count =
            Self::level_table(level_count, 0_usize, "scientific projection subtree counts")?;
        let mut subtree_scientific_first = Self::level_table(
            level_count,
            None,
            "scientific projection subtree first panels",
        )?;
        for (index, panel) in panels.iter().enumerate() {
            crate::operation::checkpoint()?;
            let level = panel_levels.get(index).copied().unwrap_or(0);
            if level >= level_count {
                return Err(Error::Render(
                    "panel projection level is outside the Canvas tree".into(),
                ));
            }
            let key = panel.panel.try_clone()?;
            by_path.entry(key).or_insert(index);
            subtree_count[level] = subtree_count[level]
                .checked_add(1)
                .ok_or_else(|| Error::Render("panel projection subtree count overflowed".into()))?;
            if subtree_first[level].is_none() {
                subtree_first[level] = Some(index);
            }
            if panel.is_scientific() {
                subtree_scientific_count[level] = subtree_scientific_count[level]
                    .checked_add(1)
                    .ok_or_else(|| {
                        Error::Render("scientific projection subtree count overflowed".into())
                    })?;
                if subtree_scientific_first[level].is_none() {
                    subtree_scientific_first[level] = Some(index);
                }
            }
        }
        for level in (1..level_count).rev() {
            crate::operation::checkpoint()?;
            let Some(parent) = parents.get(level).copied().flatten() else {
                continue;
            };
            let count = subtree_count[level];
            if count > 0 {
                if subtree_count[parent] == 0 {
                    subtree_first[parent] = subtree_first[level];
                }
                subtree_count[parent] =
                    subtree_count[parent].checked_add(count).ok_or_else(|| {
                        Error::Render("panel projection subtree count overflowed".into())
                    })?;
                if subtree_count[parent] != 1 {
                    subtree_first[parent] = None;
                }
            }
            let scientific = subtree_scientific_count[level];
            if scientific > 0 {
                if subtree_scientific_count[parent] == 0 {
                    subtree_scientific_first[parent] = subtree_scientific_first[level];
                }
                subtree_scientific_count[parent] = subtree_scientific_count[parent]
                    .checked_add(scientific)
                    .ok_or_else(|| {
                        Error::Render("scientific projection subtree count overflowed".into())
                    })?;
                if subtree_scientific_count[parent] != 1 {
                    subtree_scientific_first[parent] = None;
                }
            }
        }
        Ok(Self {
            by_path,
            subtree_count,
            subtree_first,
            subtree_scientific_count,
            subtree_scientific_first,
        })
    }

    pub(crate) fn flat(panels: &[CapturedPanelProjection]) -> Result<Self> {
        crate::operation::checkpoint()?;
        let mut panel_levels = Vec::new();
        crate::layout::fit::reserve(
            &mut panel_levels,
            panels.len(),
            "flat projection panel levels",
        )?;
        crate::operation::checkpoint()?;
        panel_levels.resize(panels.len(), 0_usize);
        Self::new(panels, &panel_levels, 1, &[])
    }

    pub(crate) fn panel_by_path<'a>(
        &self,
        panels: &'a [CapturedPanelProjection],
        path: &PanelPath,
    ) -> Option<&'a CapturedPanelProjection> {
        let &index = self.by_path.get(path)?;
        panels.get(index)
    }

    pub(crate) fn subtree_count(&self, level_id: usize) -> usize {
        self.subtree_count.get(level_id).copied().unwrap_or(0)
    }

    pub(crate) fn unique_panel<'a>(
        &self,
        panels: &'a [CapturedPanelProjection],
        level_id: usize,
    ) -> Option<&'a CapturedPanelProjection> {
        let index = self.subtree_first.get(level_id).copied().flatten()?;
        (self.subtree_count(level_id) == 1)
            .then(|| panels.get(index))
            .flatten()
    }

    fn panel_in_scope(scope: &PanelPath, panel: &PanelPath) -> bool {
        panel.steps().starts_with(scope.steps())
    }

    pub(crate) fn panel_projection<'a>(
        &self,
        panels: &'a [CapturedPanelProjection],
        scope: &PanelPath,
        path: &PanelPath,
    ) -> Result<&'a CapturedPanelProjection> {
        if !Self::panel_in_scope(scope, path) {
            return Err(Error::Data(
                format!("source output has no native panel at path {path:?}").into(),
            ));
        }
        let Some(&index) = self.by_path.get(path) else {
            return Err(Error::Data(
                format!("source output has no native panel at path {path:?}").into(),
            ));
        };
        panels
            .get(index)
            .ok_or_else(|| Error::Render("panel projection index is out of bounds".into()))
    }

    pub(crate) fn scientific_panel_projection<'a>(
        &self,
        panels: &'a [CapturedPanelProjection],
        scope: &PanelPath,
        level_id: usize,
        path: Option<&PanelPath>,
    ) -> Result<&'a CapturedPanelProjection> {
        if let Some(target) = path {
            let captured = self.panel_projection(panels, scope, target)?;
            if !captured.is_scientific() {
                return Err(Error::Data(
                    format!("panel {target:?} has no scientific projection").into(),
                ));
            }
            return Ok(captured);
        }
        let count = self
            .subtree_scientific_count
            .get(level_id)
            .copied()
            .unwrap_or(0);
        if count == 0 {
            return Err(Error::Data(
                "target output has no scientific panel with a projection".into(),
            ));
        }
        if count > 1 {
            return Err(Error::Data(
                format!(
                    "target output has {count} scientific panels; specify PlacePoint::panel explicitly"
                )
                .into(),
            ));
        }
        let index = self
            .subtree_scientific_first
            .get(level_id)
            .copied()
            .flatten()
            .ok_or_else(|| Error::Render("scientific projection index is missing".into()))?;
        panels
            .get(index)
            .ok_or_else(|| Error::Render("panel projection index is out of bounds".into()))
    }
}

/// Shared base-scene access needed by independent placements: layout paths,
/// frozen scientific projections, and captured drawn declarations.
pub(crate) trait PlacementBase {
    fn canonical_panel(&self, panel: &PanelPath) -> Result<PanelPath>;
    fn project_point(
        &self,
        point: &crate::layout::ProjectedPoint,
        panel: Option<&PanelPath>,
        x_axis: Option<&crate::coordinates::AxisRef>,
        y_axis: Option<&crate::coordinates::AxisRef>,
    ) -> Result<(f64, f64)>;
    fn panel_projection(&self, path: &PanelPath) -> Result<&CapturedPanelProjection>;
    fn unique_panel(&self) -> Option<&CapturedPanelProjection>;
    fn panel_count(&self) -> usize;
    fn drawn_element(
        &self,
        reference: &ElementRef,
        panel: Option<&PanelPath>,
    ) -> Result<DrawnElement>;
    fn frozen_legend(
        &self,
        _legend: &crate::guides::Legend,
    ) -> Result<crate::decorations::legend::FrozenLegend> {
        Err(Error::Render(
            "a live legend route reached frozen composition".into(),
        ))
    }
}

/// Borrowed scoped view over captured panel projections and drawn entries.
pub(crate) struct DrawnView<'a> {
    panels: &'a [CapturedPanelProjection],
    entries: &'a [DrawnEntry],
    fonts: Option<&'a Arc<FrozenFontRegistry>>,
    scope: Option<&'a PanelPath>,
}

impl<'a> DrawnView<'a> {
    pub(crate) fn new(
        panels: &'a [CapturedPanelProjection],
        entries: &'a [DrawnEntry],
        fonts: Option<&'a Arc<FrozenFontRegistry>>,
        scope: Option<&'a PanelPath>,
    ) -> Self {
        Self {
            panels,
            entries,
            fonts,
            scope,
        }
    }

    fn in_scope(&self, panel: &PanelPath) -> bool {
        self.scope
            .is_none_or(|scope| panel.steps().starts_with(scope.steps()))
    }
}

enum PreparedMath<'a> {
    Primary(f64),
    ConvertedPrimary(f64),
    Converted {
        transform: &'a crate::coordinates::UnitTransform,
        secondary: f64,
    },
    Independent {
        scale: &'a crate::coordinates::AxisScale,
        mapping: &'a crate::layout::panel::BorrowedAxisMapping,
        input: IndependentInput,
    },
}

enum IndependentInput {
    Scaled(f64),
    Deferred(f64),
}

enum PreparedTextCoordinate<'a> {
    Data(PreparedMath<'a>),
    Css(f64),
}

impl std::panic::RefUnwindSafe for DrawnRegistry {}
impl std::panic::UnwindSafe for DrawnRegistry {}

/// A local birth may be mounted in many different subtrees. Narrow lookups
/// by declaring path and birth, then check the full identity as usual. Live
/// copies only need to index the tail added since the previous lookup.
#[derive(Debug, Default)]
struct LocalCaptures {
    indexed: usize,
    ranges: std::collections::HashMap<(PanelPath, InstanceId), std::ops::Range<usize>>,
}

impl LocalCaptures {
    fn supports(reference: &ElementRef) -> bool {
        // Layer-member shorthand must also see the layer's children, even
        // for directly mounted layers without a scientific slot.
        reference.component_root().is_some()
            || (reference.layer_slot().is_none() && reference.role() != ElementRole::Layer)
    }

    fn extend(&mut self, entries: &[DrawnEntry]) -> Result<()> {
        for (index, entry) in entries.iter().enumerate().skip(self.indexed) {
            crate::operation::check()?;
            let reference = &entry.reference;
            if !LocalCaptures::supports(reference) {
                continue;
            }
            // A scientific float appends one contiguous capture. Index its
            // member range as well as each leaf, so layer-row and text queries
            // need not search other placements on the same Plot.
            let layer = reference
                .component_root()
                .filter(|id| *id != reference.instance() && reference.domain_revision().is_some());
            for id in std::iter::once(reference.instance()).chain(layer) {
                self.ranges
                    .try_reserve(1)
                    .map_err(|e| Error::Render(format!("local capture index: {e}").into()))?;
                self.ranges
                    .entry((reference.declaring_panel().clone(), id.clone()))
                    .or_insert(index..index)
                    .end = index + 1;
            }
        }
        self.indexed = entries.len();
        Ok(())
    }

    fn candidates<'a>(
        &self,
        entries: &'a [DrawnEntry],
        reference: &ElementRef,
    ) -> &'a [DrawnEntry] {
        self.ranges
            .get(&(
                reference.declaring_panel().clone(),
                reference.instance().clone(),
            ))
            .map_or(&[], |range| &entries[range.clone()])
    }
}

/// Mutable per-operation collector reset per panel on each layout feedback round.
#[derive(Debug)]
pub(crate) struct DrawnCollector {
    pub(crate) label_repels: Vec<crate::layout::LabelRepelReport>,
    local: LocalCaptures,
    /// Accepted viewport of an independently trained floating source. Its
    /// content-driven height may differ from the measurement allocation.
    pub(crate) placement_size: Option<(f64, f64)>,
    panels: Arc<[CapturedPanelProjection]>,
    entries: Vec<DrawnEntry>,
}

impl Default for DrawnCollector {
    fn default() -> Self {
        Self {
            placement_size: None,
            label_repels: Vec::new(),
            panels: Arc::from([]),
            entries: Vec::new(),
            local: LocalCaptures::default(),
        }
    }
}

impl DrawnCollector {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Install the accepted winning-pass panel projections once during final capture.
    pub(crate) fn set_panels(&mut self, panels: Arc<[CapturedPanelProjection]>) {
        self.panels = panels;
    }

    pub(crate) fn live_entries(&mut self, reference: &ElementRef) -> Result<&[DrawnEntry]> {
        if !LocalCaptures::supports(reference) {
            return Ok(&self.entries);
        }
        self.local.extend(&self.entries)?;
        Ok(self.local.candidates(&self.entries, reference))
    }

    /// Discard prior fit-trial primary entries for `panel` before recording final primary marks.
    pub(crate) fn reset_panel_primary(&mut self, panel: &PanelPath) {
        self.local = LocalCaptures::default();
        self.entries.retain(|e| {
            !(&e.panel == panel && e.reference.layer_slot() == Some(LayerSlot::Primary))
        });
    }

    /// Discard prior fit-trial entries for `panel` before re-measuring its authored layers.
    pub(crate) fn reset_panel_authored(&mut self, panel: &PanelPath) {
        self.local = LocalCaptures::default();
        self.entries.retain(|e| {
            !(&e.panel == panel && e.reference.layer_slot() != Some(LayerSlot::Primary))
        });
    }

    /// Append one captured declaration entry.
    pub(crate) fn push(&mut self, entry: DrawnEntry) {
        self.entries.push(entry);
    }

    // Only visit the new occurrence, never all previously captured panels.
    pub(crate) fn append_local(
        &mut self,
        local: &mut Self,
        viewport: Option<crate::composition::ClippedView>,
    ) -> Result<()> {
        crate::layout::fit::reserve_growth(
            &mut self.label_repels,
            local.label_repels.len(),
            "placed label reports",
        )?;
        for mut label in local.label_repels.drain(..) {
            crate::operation::check()?;
            if let Some(view) = viewport {
                label.place(view)?;
            }
            self.label_repels.push(label);
        }
        let placed = viewport.map(Arc::new);
        crate::layout::fit::reserve_growth(
            &mut self.entries,
            local.entries.len(),
            "placed Element capture",
        )?;
        for mut entry in local.entries.drain(..) {
            crate::operation::check()?;
            entry.placed.clone_from(&placed);
            self.entries.push(entry);
        }
        Ok(())
    }

    /// Freeze this collector into an immutable [`DrawnRegistry`].
    pub(crate) fn finish(self, fonts: Option<Arc<FrozenFontRegistry>>) -> DrawnRegistry {
        DrawnRegistry {
            panels: self.panels,
            entries: self.entries,
            fonts,
            lookup: Arc::default(),
            local: Arc::default(),
        }
    }
}

/// Immutable per-scene registry of frozen panel projections and extractable native elements.
#[derive(Clone, Default)]
pub(crate) struct DrawnRegistry {
    panels: Arc<[CapturedPanelProjection]>,
    entries: Vec<DrawnEntry>,
    fonts: Option<Arc<FrozenFontRegistry>>,
    lookup: Arc<OnceLock<ProjectionIndex>>,
    local: Arc<OnceLock<LocalCaptures>>,
}

#[expect(
    clippy::missing_fields_in_debug,
    reason = "the lazy read-only projection index is not observable registry state"
)]
impl std::fmt::Debug for DrawnRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DrawnRegistry")
            .field("panels", &self.panels)
            .field("entries", &self.entries)
            .field("fonts", &self.fonts)
            .finish()
    }
}

impl DrawnRegistry {
    fn projection_index(&self) -> Result<&ProjectionIndex> {
        if let Some(index) = self.lookup.get() {
            return Ok(index);
        }
        let index = ProjectionIndex::flat(&self.panels)?;
        Ok(self.lookup.get_or_init(|| index))
    }

    /// Borrow all captured native panel projections.
    pub(crate) fn panels(&self) -> &[CapturedPanelProjection] {
        &self.panels
    }

    /// Lookup one explicit panel's frozen projection.
    pub(crate) fn panel_projection(&self, path: &PanelPath) -> Result<&CapturedPanelProjection> {
        let index = self.projection_index()?;
        index.panel_by_path(&self.panels, path).ok_or_else(|| {
            Error::Data(format!("source output has no native panel at path {path:?}").into())
        })
    }

    /// Return the unique panel projection when the source output contains exactly one panel.
    pub(crate) fn unique_panel(&self) -> Option<&CapturedPanelProjection> {
        if self.panels.len() == 1 {
            self.panels.first()
        } else {
            None
        }
    }

    /// Resolve one scientific panel projection for [`crate::layout::PlacePoint::project`].
    pub(crate) fn scientific_panel_projection(
        &self,
        path: Option<&PanelPath>,
    ) -> Result<&CapturedPanelProjection> {
        let index = self.projection_index()?;
        if let Some(target) = path {
            let captured = index.panel_by_path(&self.panels, target).ok_or_else(|| {
                Error::Data(
                    format!("target output has no scientific panel at path {target:?}").into(),
                )
            })?;
            if !captured.is_scientific() {
                return Err(Error::Data(
                    format!("panel {target:?} has no scientific projection").into(),
                ));
            }
            Ok(captured)
        } else {
            index.scientific_panel_projection(&self.panels, &PanelPath::root(), 0, None)
        }
    }

    /// Resolve a frozen [`DrawnElement`] strictly by birth identity (`ElementRef`).
    pub(crate) fn get(
        &self,
        reference: &ElementRef,
        panel: Option<&PanelPath>,
    ) -> Result<DrawnElement> {
        let entries = self.entries_for(reference)?;
        DrawnView::new(&self.panels, entries, self.fonts.as_ref(), None).get(reference, panel)
    }

    fn entries_for(&self, reference: &ElementRef) -> Result<&[DrawnEntry]> {
        if !LocalCaptures::supports(reference) {
            return Ok(&self.entries);
        }
        let index = if let Some(index) = self.local.get() {
            index
        } else {
            let mut index = LocalCaptures::default();
            index.extend(&self.entries)?;
            self.local.get_or_init(|| index)
        };
        Ok(index.candidates(&self.entries, reference))
    }

    /// Resolve a frozen [`DrawnElement`] by a stable `36a` recipe selector.
    pub(crate) fn select(&self, selector: &DrawnSelector) -> Result<DrawnElement> {
        self.view().select(selector)
    }

    fn view(&self) -> DrawnView<'_> {
        DrawnView::new(&self.panels, &self.entries, self.fonts.as_ref(), None)
    }
}

impl<'a> DrawnView<'a> {
    fn iter_entries(&self) -> impl Iterator<Item = &'a DrawnEntry> + '_ {
        self.entries
            .iter()
            .filter(move |entry| self.in_scope(&entry.panel))
    }

    fn member_panel<'r>(
        reference: &'r ElementRef,
        panel: Option<&'r PanelPath>,
    ) -> Result<Option<&'r PanelPath>> {
        reference.check_record_domain()?;
        if (reference.is_repeated_label() || reference.is_line_group() || reference.is_row())
            && reference.is_occurrence_restricted()
            && panel.is_some_and(|p| p != reference.panel())
        {
            return Err(Error::Data(
                format!(
                    "member reference is restricted to panel {:?}",
                    reference.panel()
                )
                .into(),
            ));
        }
        Ok(panel.or_else(|| {
            reference
                .is_occurrence_restricted()
                .then(|| reference.panel())
        }))
    }

    /// Resolve a frozen [`DrawnElement`] strictly by birth identity (`ElementRef`),
    /// supporting both declaration references, compact sub-member selections
    /// (`row_id`/`row_slot`/`group`/`member`), and single-domain layer-root member selections,
    /// never matching by sibling name across foreign outputs.
    pub(crate) fn get(
        &self,
        reference: &ElementRef,
        panel: Option<&PanelPath>,
    ) -> Result<DrawnElement> {
        let target_panel = Self::member_panel(reference, panel)?;
        let target_sel = reference.selection();
        let mut declaration_present = false;
        let matches: Vec<&'a DrawnEntry> = self
            .iter_entries()
            .filter(|entry| {
                let same_declaration = entry.reference.same_declaration(reference);
                declaration_present |= same_declaration
                    || (reference.role() == ElementRole::Layer && entry.child_of_layer(reference));
                !entry.metadata_only
                    && same_declaration
                    && reference.matches_group_domain(&entry.reference)
                    && target_panel.is_none_or(|tp| &entry.panel == tp)
                    && match target_sel {
                        None => entry.reference.selection().is_none(),
                        Some(sel) => entry.matches_member(sel),
                    }
            })
            .collect();
        match matches.as_slice() {
            [] => {
                if self.scope.is_some() && !declaration_present {
                    return Err(crate::elements::ops::stale_ref_error(reference));
                }
                // Layer-root K-selection (`DF16_ELEMENT_ACCESS` §7): address a layer's per-member
                // drawable parts when all matching child declarations share one compatible domain.
                if let Some(sel) = target_sel {
                    if reference.role() == ElementRole::Layer {
                        if let Some(res) = self.resolve_layer_member(reference, sel, target_panel) {
                            return res;
                        }
                    }
                    if self.explicitly_hidden(reference, sel, target_panel) {
                        return Err(Error::Data(
                            format!(
                                "element member ({:?}, {:?}, {sel:?}) is hidden and has no drawn capture in this Output",
                                reference.layer_slot(),
                                reference.role()
                            )
                            .into(),
                        ));
                    }
                }
                let mut any_panel = false;
                let mut all_foreign = true;
                for panel in self
                    .panels
                    .iter()
                    .filter(|panel| self.in_scope(&panel.panel))
                {
                    any_panel = true;
                    if panel.root_id == *reference.root_id() {
                        all_foreign = false;
                        break;
                    }
                }
                let foreign_root = any_panel && all_foreign;
                if foreign_root {
                    Err(Error::Data(
                        format!(
                            "foreign element reference ({:?}, {:?}) does not belong to this Output; extract it from its owning Output via drawn_element(ref) instead",
                            reference.layer_slot(),
                            reference.role()
                        )
                        .into(),
                    ))
                } else if let Some(tp) = target_panel {
                    Err(Error::Data(
                        format!(
                            "element reference ({:?}, {:?}) has no drawn capture in panel {tp:?}",
                            reference.layer_slot(),
                            reference.role()
                        )
                        .into(),
                    ))
                } else {
                    Err(Error::Data(
                        format!(
                            "element reference ({:?}, {:?}) has no drawn capture in this Output (deleted, hidden, or belongs to a different scene)",
                            reference.layer_slot(),
                            reference.role()
                        )
                        .into(),
                    ))
                }
            }
            [entry] => self.materialize_entry(entry, target_sel),
            many => {
                let paths: Vec<_> = many.iter().map(|e| format!("{:?}", e.panel)).collect();
                Err(Error::Data(
                    format!(
                        "element reference ({:?}, {:?}) matches {} panel occurrences ({}); pass an explicit panel PanelPath",
                        reference.layer_slot(),
                        reference.role(),
                        many.len(),
                        paths.join(", ")
                    )
                    .into(),
                ))
            }
        }
    }

    fn explicitly_hidden(
        &self,
        reference: &ElementRef,
        sel: &ElementSelection,
        target_panel: Option<&PanelPath>,
    ) -> bool {
        self.iter_entries().any(|entry| {
            target_panel.is_none_or(|tp| &entry.panel == tp)
                && (entry.reference.same_declaration(reference)
                    || (reference.role() == ElementRole::Layer && entry.child_of_layer(reference)))
                && reference.matches_group_domain(&entry.reference)
                && entry.is_member_hidden(sel)
        })
    }

    fn resolve_layer_member(
        &self,
        layer_ref: &ElementRef,
        sel: &ElementSelection,
        target_panel: Option<&PanelPath>,
    ) -> Option<Result<DrawnElement>> {
        // Another text sibling can invalidate layer shorthand while the
        // formerly delegated leaf and its own group keys remain live.
        if layer_ref.is_row()
            && self.iter_entries().any(|entry| {
                entry.reference.same_declaration(layer_ref)
                    && !layer_ref.matches_row_delegate(&entry.reference)
                    && target_panel.is_none_or(|panel| panel == &entry.panel)
            })
        {
            return None;
        }
        if matches!(sel, ElementSelection::Group(_))
            && !self.iter_entries().any(|entry| {
                entry.reference.same_declaration(layer_ref)
                    && layer_ref.matches_group_domain(&entry.reference)
                    && target_panel.is_none_or(|panel| panel == &entry.panel)
            })
        {
            return None;
        }
        let mut by_panel: Vec<(&PanelPath, Vec<&DrawnEntry>)> = Vec::new();
        for entry in self.iter_entries() {
            if !entry.child_of_layer(layer_ref) || !layer_ref.matches_group_domain(&entry.reference)
            {
                continue;
            }
            if target_panel.is_some_and(|tp| &entry.panel != tp) {
                continue;
            }
            if !entry.matches_member(sel) {
                continue;
            }
            if let Some((_, list)) = by_panel.iter_mut().find(|(p, _)| *p == &entry.panel) {
                list.push(entry);
            } else {
                by_panel.push((&entry.panel, vec![entry]));
            }
        }
        match by_panel.as_slice() {
            [] => None,
            [(panel, children)] => Some(self.merge_layer_member_children(
                (*panel).clone(),
                layer_ref.layer_slot(),
                None,
                children,
                sel,
            )),
            many => {
                let paths: Vec<_> = many.iter().map(|(p, _)| format!("{p:?}")).collect();
                Some(Err(Error::Data(
                    format!(
                        "layer member reference ({:?}, {sel:?}) matches {} panel occurrences ({}); pass an explicit panel PanelPath",
                        layer_ref.layer_slot(),
                        many.len(),
                        paths.join(", ")
                    )
                    .into(),
                )))
            }
        }
    }

    fn merge_layer_member_children(
        &self,
        panel: PanelPath,
        slot: Option<LayerSlot>,
        layer_name: Option<Arc<str>>,
        children: &[&DrawnEntry],
        sel: &ElementSelection,
    ) -> Result<DrawnElement> {
        let mut domain_rev: Option<&InstanceId> = None;
        for entry in children {
            if let Some((grp_ref, grp_name)) = &entry.blocked_by_group {
                let label = grp_name.as_deref().map_or_else(
                    || format!("{:?} ({:?})", grp_ref.role(), grp_ref.layer_slot()),
                    |n| format!("group {n:?} ({:?})", grp_ref.layer_slot()),
                );
                return Err(Error::Data(
                    format!(
                        "cannot extract individual child ({:?}) inside isolated blended {label} without altering joint compositing; extract the complete enclosing group instead",
                        entry.reference.role()
                    )
                    .into(),
                ));
            }
            if let Some(rev) = entry.reference.domain_revision() {
                if let Some(prev) = domain_rev {
                    if prev != rev {
                        let roles: Vec<_> = children
                            .iter()
                            .map(|c| format!("{:?}", c.reference.role()))
                            .collect();
                        return Err(Error::Data(
                            format!(
                                "layer-level selection {sel:?} on {slot:?} is ambiguous across multiple incompatible child domains ({}); narrow the query to a specific child ElementRef",
                                roles.join(", ")
                            )
                            .into(),
                        ));
                    }
                } else {
                    domain_rev = Some(rev);
                }
            }
        }
        let mut combined = picking::Fragment::default();
        for entry in children {
            combined.append(entry, Some(sel))?;
        }
        self.fragment(
            children[0],
            panel,
            slot,
            ElementRole::Layer,
            layer_name,
            combined,
        )
    }

    /// Resolve a frozen [`DrawnElement`] by a stable `36a` recipe selector.
    pub(crate) fn select(&self, selector: &DrawnSelector) -> Result<DrawnElement> {
        if !selector.is_non_empty() {
            return Err(Error::Data(
                "drawn selector requires at least one narrowing constraint (panel, slot, name, role, side, axis, element_path, or sub-member selection)".into(),
            ));
        }
        let target_sel = selector.selection.as_ref();
        let matches: Vec<&DrawnEntry> = self
            .entries
            .iter()
            .filter(|entry| {
                !entry.metadata_only
                    && entry.matches_address(selector, selector.panel.as_ref())
                    && selector
                        .name
                        .as_deref()
                        .is_none_or(|n| entry.name.as_deref() == Some(n))
                    && match target_sel {
                        None => entry.reference.selection().is_none(),
                        Some(sel) => entry.matches_member(sel),
                    }
            })
            .collect();
        match matches.as_slice() {
            [] => {
                if let (Some(sel), Some(ElementRole::Layer)) = (target_sel, selector.role) {
                    let layer_roots: Vec<&DrawnEntry> = self
                        .entries
                        .iter()
                        .filter(|entry| {
                            !entry.metadata_only && entry.reference.role() == ElementRole::Layer
                                && entry.reference.selection().is_none()
                                && selector.panel.as_ref().is_none_or(|p| &entry.panel == p)
                                && selector
                                    .slot
                                    .is_none_or(|s| entry.reference.layer_slot() == Some(s))
                                && selector
                                    .name
                                    .as_deref()
                                    .is_none_or(|n| entry.name.as_deref() == Some(n))
                                && selector
                                    .axis
                                    .as_ref()
                                    .is_none_or(|a| entry.axis.as_ref() == Some(a))
                        })
                        .collect();
                    if let [root_entry] = layer_roots.as_slice() {
                        let children: Vec<&DrawnEntry> = self
                            .entries
                            .iter()
                            .filter(|e| {
                                e.panel == root_entry.panel
                                    && e.child_of_layer(&root_entry.reference)
                                    && (!matches!(sel, ElementSelection::Group(_))
                                        || e.reference.line_group_domain() == root_entry.reference.line_group_domain())
                                    && e.matches_member(sel)
                            })
                            .collect();
                        if !children.is_empty() {
                            return self.merge_layer_member_children(
                                root_entry.panel.clone(),
                                root_entry.reference.layer_slot(),
                                root_entry.name.clone(),
                                &children,
                                sel,
                            );
                        }
                    }
                }
                if let Some(sel) = target_sel {
                    let hidden = self.iter_entries().any(|entry| {
                        selector.panel.as_ref().is_none_or(|p| &entry.panel == p)
                            && selector
                                .slot
                                .is_none_or(|s| entry.reference.layer_slot() == Some(s))
                            && selector
                                .name
                                .as_deref()
                                .is_none_or(|n| entry.name.as_deref() == Some(n))
                            && selector.role.is_none_or(|r| entry.reference.role() == r)
                            && entry.is_member_hidden(sel)
                    });
                    if hidden {
                        return Err(Error::Data(
                            format!("drawn selector {selector:?} matched an explicitly hidden member with no drawn capture").into(),
                        ));
                    }
                }
                Err(Error::Data(
                    format!("drawn selector {selector:?} matched no element in source Output (missing or deleted)").into(),
                ))
            }
            [entry] => self.materialize_entry(entry, target_sel),
            many => Err(Error::Data(
                format!(
                    "drawn selector {selector:?} is ambiguous: matched {} drawn elements; narrow panel, slot, name, or role",
                    many.len()
                )
                .into(),
            )),
        }
    }

    fn materialize_entry(
        &self,
        entry: &DrawnEntry,
        selection: Option<&ElementSelection>,
    ) -> Result<DrawnElement> {
        if let Some((grp_ref, grp_name)) = &entry.blocked_by_group {
            let label = grp_name.as_deref().map_or_else(
                || format!("{:?} ({:?})", grp_ref.role(), grp_ref.layer_slot()),
                |n| format!("group {n:?} ({:?})", grp_ref.layer_slot()),
            );
            return Err(Error::Data(
                format!(
                    "cannot extract individual child ({:?}) inside isolated blended {label} without altering joint compositing; extract the complete enclosing group instead",
                    entry.reference.role()
                )
                .into(),
            ));
        }
        let mut ops = picking::Fragment::default();
        ops.append(entry, selection)?;
        self.fragment(
            entry,
            entry.panel.clone(),
            entry.reference.layer_slot(),
            entry.reference.role(),
            entry.name.clone(),
            ops,
        )
    }

    fn fragment(
        &self,
        entry: &DrawnEntry,
        panel: PanelPath,
        slot: Option<LayerSlot>,
        role: ElementRole,
        name: Option<Arc<str>>,
        fragment: picking::Fragment,
    ) -> Result<DrawnElement> {
        let picking::Fragment { ops, parts } = fragment;
        let fonts = self.fonts;
        let bounds = |clips: &[Rect]| {
            measure_op_bounds(
                &ops,
                clips,
                entry.source_root_height,
                fonts.map(Arc::as_ref),
            )
        };
        let ink_bounds = if let Some(tree) = &entry.placed {
            let view = tree.view;
            match tree.visible(view.frame)? {
                Some(clip) => bounds(&[clip])?
                    .map(|ink| view.page(ink.rect).map(|rect| OpBounds { rect, ..ink }))
                    .transpose()?,
                None => None,
            }
        } else {
            bounds(&[])?
        };
        let mut element = DrawnElement::from_captured(
            panel,
            slot,
            role,
            name,
            ink_bounds.map(|ink| ink.rect),
            ops,
            entry.source_root_height,
            fonts,
        );
        element.tight = ink_bounds.is_some_and(|ink| ink.tight);
        element.view.clone_from(&entry.placed);
        element.parts = parts.into();
        Ok(element)
    }
}

/// Compute enclosing top-down CSS ink bounds of `ops`, intersecting every painted
/// primitive against all active rect/path clip scopes (including `inherited_clips`).
/// Returns `Ok(None)` when no visible ink survives clipping (known-empty).
pub(crate) fn compute_clipped_ink_bounds(
    ops: &[DrawOp],
    inherited_clips: &[Rect],
    source_root_height: f64,
    fonts: Option<&FrozenFontRegistry>,
) -> Result<Option<Rect>> {
    Ok(measure_op_bounds(ops, inherited_clips, source_root_height, fonts)?.map(|ink| ink.rect))
}

pub(crate) fn measure_op_bounds(
    ops: &[DrawOp],
    inherited_clips: &[Rect],
    source_root_height: f64,
    fonts: Option<&FrozenFontRegistry>,
) -> Result<Option<OpBounds>> {
    clipped_ink_bounds_inner(
        ops,
        inherited_clips,
        source_root_height,
        fonts,
        InkPurpose::Measure,
    )
}

#[expect(
    clippy::cast_precision_loss,
    reason = "layout quanta and bounded text advance bounds are converted to CSS pixels"
)]
fn planned_text_logical_bounds(
    placement: crate::render::backend::PlannedTextPlacement,
    plan: &crate::layout::ResolvedTextPlan,
) -> Result<PixelRect> {
    let logical = crate::TextMetrics::from_content(plan)?.logical_bounds();
    let half = |quanta: i64| -> Result<f64> {
        crate::render::backend::nearest_even_text_half(quanta)
            .map(|value| value as f64 / 1024.0)
            .ok_or_else(|| Error::Render("negative text extent".into()))
    };
    let left = match placement.anchor {
        crate::render::backend::TextAnchor::Start => 0.0,
        crate::render::backend::TextAnchor::Middle => -half(plan.width_quanta)?,
        crate::render::backend::TextAnchor::End => -(plan.width_quanta as f64 / 1024.0),
    };
    let top = match placement.origin {
        crate::render::backend::PlannedTextOrigin::Middle => half(plan.height_quanta)?,
        crate::render::backend::PlannedTextOrigin::Baseline => {
            plan.first_baseline_quanta.unwrap_or(0) as f64 / 1024.0
        }
    };
    let (sine, cosine) = match placement.rotation {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        -90.0 => (-1.0, 0.0),
        rotation => rotation.to_radians().sin_cos(),
    };
    let corners = [
        (logical.left(), logical.top()),
        (logical.left() + logical.width(), logical.top()),
        (logical.left(), logical.top() + logical.height()),
        (
            logical.left() + logical.width(),
            logical.top() + logical.height(),
        ),
    ]
    .map(|(x, y)| {
        let x = left + x;
        let y = top - y;
        let px = placement.position.x + x * cosine + y * sine;
        let py = placement.position.y - x * sine + y * cosine;
        (px, py)
    });
    let mut x0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y0 = f64::INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    for (x, y) in corners {
        x0 = x0.min(x);
        x1 = x1.max(x);
        y0 = y0.min(y);
        y1 = y1.max(y);
    }
    Ok(PixelRect::new(x0, x1, y0, y1))
}

/// Top-down logical text block bounds after explicit clip scopes, excluding
/// glyph ink overhangs. Paired with the text plan's baseline for local layout.
pub(crate) fn compute_clipped_text_logical_bounds(
    ops: &[DrawOp],
    source_root_height: f64,
) -> Result<Option<Rect>> {
    let mut clips: Vec<Option<Rect>> = Vec::new();
    let mut acc: Option<(f64, f64, f64, f64)> = None;
    let mut suppressed_depth = 0_usize;
    let active_clip = |clips: &[Option<Rect>]| -> Option<Option<Rect>> {
        let mut active: Option<Rect> = None;
        for clip in clips {
            let rect = (*clip)?;
            active = match active {
                None => Some(rect),
                Some(previous) => Some(previous.intersection(rect)?),
            };
        }
        Some(active)
    };
    for op in ops {
        crate::operation::check()?;
        match op {
            DrawOp::BeginGroup { opacity, .. } if suppressed_depth > 0 || *opacity <= 0. => {
                suppressed_depth += 1;
            }
            DrawOp::EndGroup if suppressed_depth > 0 => {
                suppressed_depth -= 1;
            }
            _ if suppressed_depth > 0 => {}
            DrawOp::BeginRectClip(_) | DrawOp::BeginPathClip { .. } => {
                clips.push(clip_op_rect(op, source_root_height));
            }
            DrawOp::EndClip => {
                clips.pop();
            }
            DrawOp::Text { placed, .. } => {
                let Some(active) = active_clip(&clips) else {
                    continue;
                };
                let mut logical = planned_text_logical_bounds(placed.placement, &placed.plan)?;
                if let Some(clip) =
                    crate::layout::text::placement::paint_clip(placed.placement, &placed.plan)?
                {
                    logical = crate::layout::PixelRect::new(
                        logical.x0.max(clip.x0),
                        logical.x1.min(clip.x1),
                        logical.y0.max(clip.y0),
                        logical.y1.min(clip.y1),
                    );
                }
                let width = logical.x1 - logical.x0;
                let height = logical.y1 - logical.y0;
                if width <= 0.0 || height <= 0.0 {
                    continue;
                }
                let mut rect =
                    Rect::new(logical.x0, source_root_height - logical.y1, width, height)?;
                if let Some(active) = active {
                    let Some(intersection) = rect.intersection(active) else {
                        continue;
                    };
                    rect = intersection;
                }
                let bounds = (
                    rect.left(),
                    rect.top(),
                    rect.left() + rect.width(),
                    rect.top() + rect.height(),
                );
                acc = Some(match acc {
                    None => bounds,
                    Some(previous) => (
                        previous.0.min(bounds.0),
                        previous.1.min(bounds.1),
                        previous.2.max(bounds.2),
                        previous.3.max(bounds.3),
                    ),
                });
            }
            _ => {}
        }
    }
    match acc {
        Some((x0, y0, x1, y1)) if x1 > x0 && y1 > y0 => {
            Ok(Some(Rect::new(x0, y0, x1 - x0, y1 - y0)?))
        }
        _ => Ok(None),
    }
}

/// Conservative child ink bounds during early group emission (before replay and
/// font freezing). Preserves cancellation while falling back to conservative
/// text bounds when commands/fonts are not yet frozen.
pub(crate) fn compute_group_child_ink_bounds(
    ops: &[DrawOp],
    inherited_clips: &[Rect],
    source_root_height: f64,
) -> Result<Option<Rect>> {
    Ok(clipped_ink_bounds_inner(
        ops,
        inherited_clips,
        source_root_height,
        None,
        InkPurpose::Group,
    )?
    .map(|ink| ink.rect))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InkPurpose {
    Group,
    Measure,
    Continuous,
}

#[expect(
    clippy::too_many_lines,
    reason = "tracks nested rect/path clip scopes across path, image, and text draw ops"
)]
fn clipped_ink_bounds_inner(
    ops: &[DrawOp],
    inherited_clips: &[Rect],
    source_root_height: f64,
    fonts: Option<&FrozenFontRegistry>,
    purpose: InkPurpose,
) -> Result<Option<OpBounds>> {
    let exact_text = purpose != InkPurpose::Group;
    let mut tight = true;
    let mut paths = Vec::new();
    // Restore the exact path stack when either kind of clip closes.
    // The boolean flags genuine rectangular clips (as opposed to auxiliary path-clip bboxes).
    let mut clip_stack: Vec<_> = inherited_clips
        .iter()
        .map(|r| (Some(*r), true, 0))
        .collect();
    let mut acc: Option<(f64, f64, f64, f64)> = None;

    let current_clip = |stack: &[(Option<Rect>, bool, usize)]| -> Option<Option<Rect>> {
        // Returns `None` if an active clip collapsed to empty!
        // Returns `Some(None)` if unclipped.
        // Returns `Some(Some(r))` if clipped to non-empty `r`.
        let mut active: Option<Rect> = None;
        for &(c, _, _) in stack {
            let rect = c?;
            active = match active {
                None => Some(rect),
                Some(prev) => Some(prev.intersection(rect)?),
            };
        }
        Some(active)
    };

    let current_rect_clip = |stack: &[(Option<Rect>, bool, usize)]| -> Option<Rect> {
        let mut active: Option<Rect> = None;
        for &(c, is_rect, _) in stack {
            if !is_rect {
                continue;
            }
            let rect = c?;
            active = match active {
                None => Some(rect),
                Some(prev) => Some(prev.intersection(rect)?),
            };
        }
        active
    };

    let include_box = |acc: &mut Option<(f64, f64, f64, f64)>,
                       x0: f64,
                       y0: f64,
                       x1: f64,
                       y1: f64,
                       stack: &[(Option<Rect>, bool, usize)]| {
        if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
            return;
        }
        let Some(active) = current_clip(stack) else {
            return;
        };
        let (rx0, ry0, rx1, ry1) = if let Some(c) = active {
            let ix0 = x0.max(c.left());
            let iy0 = y0.max(c.top());
            let ix1 = x1.min(c.left() + c.width());
            let iy1 = y1.min(c.top() + c.height());
            if ix1 <= ix0 || iy1 <= iy0 {
                return;
            }
            (ix0, iy0, ix1, iy1)
        } else {
            if x1 <= x0 && y1 <= y0 {
                return;
            }
            (x0, y0, x1, y1)
        };
        *acc = Some(match *acc {
            None => (rx0, ry0, rx1, ry1),
            Some(a) => (a.0.min(rx0), a.1.min(ry0), a.2.max(rx1), a.3.max(ry1)),
        });
    };

    let mut suppressed_depth = 0_usize;
    for op in ops {
        crate::operation::check()?;
        match op {
            DrawOp::BeginGroup { opacity, .. } if suppressed_depth > 0 || *opacity <= 0. => {
                suppressed_depth += 1;
            }
            DrawOp::EndGroup if suppressed_depth > 0 => {
                suppressed_depth -= 1;
            }
            _ if suppressed_depth > 0 => {}
            DrawOp::BeginRectClip(_) => {
                clip_stack.push((clip_op_rect(op, source_root_height), true, paths.len()));
            }
            DrawOp::BeginPathClip { contour, fill_rule } => {
                let path = ClipPath::new(contour, *fill_rule);
                let rect = path.bounds()?;
                let active = (rect.width() > 0. && rect.height() > 0.).then_some(rect);
                clip_stack.push((active, false, paths.len()));
                paths.push(path);
            }
            DrawOp::EndClip => {
                if let Some((_, _, depth)) = clip_stack.pop() {
                    paths.truncate(depth);
                }
            }
            DrawOp::Path(vp) => {
                let visible = CanonicalSvgPaint::visible;
                let has_fill = vp.fill.as_ref().is_some_and(visible);
                let stroke_pad = vp.stroke.as_ref().and_then(|s| {
                    let vis = visible(&s.paint) || s.gap_paint.as_ref().is_some_and(visible);
                    (vis && s.width > 0.0).then_some(s.width * 0.5)
                });
                if !has_fill && stroke_pad.is_none() {
                    continue;
                }
                let path = vp.contour.printed().into_owned().fill_rule(vp.fill_rule);
                let Some(clip) = current_clip(&clip_stack) else {
                    continue;
                };
                let stroke = vp.stroke.as_ref().filter(|_| stroke_pad.is_some());
                let resolved = if let Some(active_clip) = clip.filter(|_| !paths.is_empty()) {
                    crate::render::ink::frozen_path_masked(
                        &path,
                        has_fill,
                        stroke,
                        active_clip,
                        &paths,
                    )
                } else {
                    crate::render::ink::frozen_path(&path, has_fill, stroke, clip)
                };
                match resolved {
                    Ok(InkExtent::Empty) => continue,
                    Ok(InkExtent::Bounds(b)) => {
                        // Geometry alone cannot prove support across a
                        // gradient's zero interval or a pattern's holes.
                        tight &= (!has_fill
                            || vp
                                .fill
                                .as_ref()
                                .is_some_and(CanonicalSvgPaint::covers_shape))
                            && stroke.is_none_or(|s| s.paint.covers_shape());
                        include_box(
                            &mut acc,
                            b.left(),
                            b.top(),
                            b.left() + b.width(),
                            b.top() + b.height(),
                            &clip_stack,
                        );
                        continue;
                    }
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    _ if purpose == InkPurpose::Continuous => {
                        // A conservative stroke estimate cannot even prove
                        // that a crop misses e.g. a miter tip.
                        return Ok(clip.map(OpBounds::viewport));
                    }
                    _ => tight = false,
                }
                let Some((x0, y0, x1, y1)) = path.bounds() else {
                    continue;
                };
                let (pad_x, pad_y) = if let Some(half) = stroke_pad {
                    // Butt cap on an axis-aligned open segment expands strictly perpendicular
                    // to the segment so `(0,0)->(20,0)` with 2px butt stroke is `[0,20]x[-1,1]`.
                    let butt = vp
                        .stroke
                        .as_ref()
                        .is_some_and(|s| s.cap == crate::style::LineCap::Butt);
                    if butt && (y1 - y0).abs() <= 1e-12 && (x1 - x0) > 0.0 {
                        (0.0, half)
                    } else if butt && (x1 - x0).abs() <= 1e-12 && (y1 - y0) > 0.0 {
                        (half, 0.0)
                    } else {
                        (half, half)
                    }
                } else {
                    (0.0, 0.0)
                };
                include_box(
                    &mut acc,
                    x0 - pad_x,
                    y0 - pad_y,
                    x1 + pad_x,
                    y1 + pad_y,
                    &clip_stack,
                );
            }
            DrawOp::Frozen(placed) => {
                let support = if purpose == InkPurpose::Continuous && paths.is_empty() {
                    let Some(active) = current_clip(&clip_stack) else {
                        continue;
                    };
                    placed.exact_ink(active.unwrap_or(placed.frame))?
                } else {
                    InkExtent::Unknown
                };
                let r = match support {
                    InkExtent::Empty => continue,
                    InkExtent::Bounds(rect) => rect,
                    InkExtent::Unknown => {
                        tight = false;
                        placed.frame
                    }
                };
                include_box(
                    &mut acc,
                    r.left(),
                    r.top(),
                    r.left() + r.width(),
                    r.top() + r.height(),
                    &clip_stack,
                );
            }
            DrawOp::Image(img) if img.width > 0.0 && img.height > 0.0 => {
                tight = false;
                if let Some(mat) = img.transform {
                    let corners = [
                        mat.apply((0.0, 0.0)),
                        mat.apply((img.width, 0.0)),
                        mat.apply((img.width, img.height)),
                        mat.apply((0.0, img.height)),
                    ];
                    let x0 = corners.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
                    let y0 = corners.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
                    let x1 = corners
                        .iter()
                        .map(|p| p.0)
                        .fold(f64::NEG_INFINITY, f64::max);
                    let y1 = corners
                        .iter()
                        .map(|p| p.1)
                        .fold(f64::NEG_INFINITY, f64::max);
                    include_box(&mut acc, x0, y0, x1, y1, &clip_stack);
                } else {
                    include_box(
                        &mut acc,
                        img.x,
                        img.y,
                        img.x + img.width,
                        img.y + img.height,
                        &clip_stack,
                    );
                }
            }
            DrawOp::Text {
                placed,
                capture,
                fonts: retained,
            } => {
                let Some(active) = current_clip(&clip_stack) else {
                    continue;
                };
                tight = false;
                // A clip's enclosing box can include a hole, a curved cut, or a
                // glyph counter. Apply exact clipped text ink to both plain text
                // and path text whenever any path clip or path-text clip is active.
                let needs_clipped_ink = !paths.is_empty()
                    || match placed.plan.paths.as_ref() {
                        [] => false,
                        [path] => {
                            path.bent_logical.is_some()
                                || path.clip.is_some()
                                || !path.unit_clips.is_empty()
                        }
                        _ => true,
                    };
                if needs_clipped_ink {
                    let live_capture = capture.as_ref().and_then(|c| c.get());
                    let has_frozen_fonts = retained.is_some()
                        || fonts.is_some()
                        || live_capture.and_then(|c| c.retained_fonts()).is_some();
                    if exact_text || live_capture.is_some() || has_frozen_fonts {
                        let shifted;
                        let command = if let Some(command) = live_capture {
                            Ok(command)
                        } else {
                            match crate::render::primitives::CanonicalPlannedText::new_with_fonts(
                                placed.placement,
                                &placed.plan,
                                source_root_height,
                                None,
                                retained.clone(),
                            ) {
                                Ok(built) => {
                                    shifted = built;
                                    Ok(&shifted)
                                }
                                Err(err) => Err(err),
                            }
                        };
                        let clipped = match command {
                            Ok(command) => {
                                let effective_fonts = retained
                                    .as_deref()
                                    .or_else(|| command.retained_fonts().map(Arc::as_ref))
                                    .or(fonts);
                                let rect_clip = current_rect_clip(&clip_stack);
                                crate::TextMetrics::clipped_ink(
                                    command,
                                    effective_fonts,
                                    active,
                                    rect_clip,
                                    &mut paths,
                                )
                            }
                            Err(err) => Err(err),
                        };
                        match clipped {
                            Ok(ink) => {
                                if let Some(b) = ink {
                                    if b.width() > 0.0 && b.height() > 0.0 {
                                        let (rx0, ry0, rx1, ry1) = (
                                            b.left(),
                                            b.top(),
                                            b.left() + b.width(),
                                            b.top() + b.height(),
                                        );
                                        acc = Some(match acc {
                                            None => (rx0, ry0, rx1, ry1),
                                            Some(a) => (
                                                a.0.min(rx0),
                                                a.1.min(ry0),
                                                a.2.max(rx1),
                                                a.3.max(ry1),
                                            ),
                                        });
                                    }
                                }
                                continue;
                            }
                            Err(err) if exact_text || matches!(err, Error::Cancelled) => {
                                return Err(err);
                            }
                            Err(_) => {
                                // Early group layout overlap check: keep conservative bounds
                                // instead of rejecting an otherwise renderable group.
                            }
                        }
                    }
                }
                crate::render::geometry::visit_text_ink(
                    placed,
                    active.map(|r| {
                        PixelRect::new(
                            r.left(),
                            r.left() + r.width(),
                            source_root_height - r.top() - r.height(),
                            source_root_height - r.top(),
                        )
                    }),
                    |ink| {
                        include_box(
                            &mut acc,
                            ink.left,
                            source_root_height - ink.top,
                            ink.right,
                            source_root_height - ink.bottom,
                            &clip_stack,
                        );
                    },
                );
            }
            DrawOp::BeginGroup { .. }
            | DrawOp::EndGroup
            | DrawOp::Declaration(_)
            | DrawOp::BeginPickOwner(_)
            | DrawOp::EndPickOwner
            | DrawOp::Image(_) => {}
        }
    }

    let Some((x0, y0, x1, y1)) = acc else {
        return Ok(None);
    };
    let w = x1 - x0;
    let h = y1 - y0;
    if w > 0.0 && h > 0.0 {
        Ok(Some(OpBounds {
            rect: Rect::new(x0, y0, w, h)?,
            tight,
        }))
    } else {
        Ok(None)
    }
}

/// Convert a [`DrawOp`] clip open into its conservative top-down CSS bounding rect.
pub(crate) fn clip_op_rect(op: &DrawOp, source_root_height: f64) -> Option<Rect> {
    match op {
        DrawOp::BeginRectClip(r) => {
            let top = source_root_height - r.y1;
            let w = r.x1 - r.x0;
            let h = r.y1 - r.y0;
            (w > 0.0 && h > 0.0)
                .then(|| Rect::new(r.x0, top, w, h).ok())
                .flatten()
        }
        DrawOp::BeginPathClip { contour, fill_rule } => ClipPath::new(contour, *fill_rule)
            .bounds()
            .ok()
            .filter(|r| r.width() > 0. && r.height() > 0.),
        _ => None,
    }
}

/// Close each inherited clip and compositing scope in reverse paint order.
pub(crate) fn wrap_with_scopes(ancestor_clips: &[DrawOp], inner: &[DrawOp]) -> Vec<DrawOp> {
    if ancestor_clips.is_empty() {
        return inner.to_vec();
    }
    let mut out = Vec::with_capacity(ancestor_clips.len() * 2 + inner.len());
    out.extend(ancestor_clips.iter().cloned());
    out.extend(inner.iter().cloned());
    for scope in ancestor_clips.iter().rev() {
        out.push(match scope {
            DrawOp::BeginGroup { .. } => DrawOp::EndGroup,
            _ => DrawOp::EndClip,
        });
    }
    out
}

/// Test whether two optional top-down CSS ink rects strictly overlap (positive intersection area).
pub(crate) fn rects_overlap(a: Option<Rect>, b: Option<Rect>) -> bool {
    let (Some(ra), Some(rb)) = (a, b) else {
        return false;
    };
    ra.intersection(rb)
        .is_some_and(|i| i.width() > 0.0 && i.height() > 0.0)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use super::*;
    use crate::coordinates::{DataClip, Transform2D};
    use crate::elements::Path2D;
    use crate::layout::Anchor;
    use crate::operation::{self, OperationOptions};
    use crate::{Element, Plot, Text, TextRun, TextRunStyle};

    #[test]
    fn clipped_text_ink_propagates_mid_flight_error_without_bbox_fallback() -> Result<()> {
        let tf = Transform2D::figure_px();
        let label = Text::runs(vec![
            TextRun::from("H").style(TextRunStyle::default().font_size(40.)?)
        ]);
        let h = label.measure()?.ink_bounds().unwrap().height();
        let valley = Path2D::new()
            .move_to(20., 100. - h)?
            .quad_to(100., 100. + h, 180., 100. - h)?
            .line_to(180., 100. + h)?
            .line_to(20., 100. + h)?
            .close();
        let item = Element::text(label)
            .at((100., 100.), tf.clone())?
            .anchor(Anchor::Center)
            .clip(DataClip::path(valley)?.transform(tf)?);
        let plot = Plot::drawing().size(200, 200).add_named(item, "H")?;
        let elem = plot.render()?.drawn_element(&plot.element_ref("H")?)?;

        let entered = Arc::new(AtomicBool::new(false));
        let fired = Arc::new(AtomicBool::new(false));
        let entered_cb = Arc::clone(&entered);
        let fired_cb = Arc::clone(&fired);
        let options = OperationOptions::default().with_interrupt_check(move |_| {
            if entered_cb.load(Ordering::Acquire) {
                fired_cb.store(true, Ordering::Release);
                return Err(Error::Cancelled);
            }
            Ok(())
        });
        let res = operation::run(&options, || {
            entered.store(true, Ordering::Release);
            compute_clipped_ink_bounds(&elem.ops, &[], elem.source_root_height, None)
        });
        assert!(matches!(res, Err(Error::Cancelled)));
        assert!(fired.load(Ordering::Acquire));
        Ok(())
    }
}
