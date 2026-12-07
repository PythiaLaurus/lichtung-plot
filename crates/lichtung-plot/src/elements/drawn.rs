//! Frozen native element extraction (`01a`) and stable recipe selectors (`36a`).
//!
//! Ordinary native [`crate::Output`] scenes retain a lightweight [`DrawnRegistry`]
//! captured during the winning layout pass (never constructing a full [`crate::elements::PickFrame`]).
//! Callers extract immutable, self-contained [`DrawnElement`] fragments via
//! [`crate::Output::drawn_element`] / [`crate::Output::drawn_element_in`] and
//! compose them without re-running user callbacks, statistics, or font discovery.

use std::fmt;
use std::sync::{Arc, OnceLock};

use crate::coordinates::AxisRef;
use crate::data::{GroupKey, InstanceId};
use crate::elements::{
    ElementRef, ElementRole, ElementSelection, ElementSide, LayerSlot, MemberKey, Path2D,
};
use crate::font::canonical::FrozenFontRegistry;
use crate::layout::{PanelPath, PixelRect, Projection, Rect};
use crate::orchestrator::elements_draw::DrawOp;
use crate::render::backend::Backend;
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
    panel: PanelPath,
    layer_slot: LayerSlot,
    role: ElementRole,
    name: Option<Arc<str>>,
    origin_css: (f64, f64),
    width: f64,
    height: f64,
    is_empty: bool,
    pub(crate) ops: Arc<[DrawOp]>,
    pub(crate) source_root_height: f64,
    fonts: Option<Arc<FrozenFontRegistry>>,
    cached_output: Arc<OnceLock<Output>>,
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
        layer_slot: LayerSlot,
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
            ops: Arc::from([]),
            source_root_height,
            fonts: None,
            cached_output: Arc::new(OnceLock::new()),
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
        layer_slot: LayerSlot,
        role: ElementRole,
        name: Option<Arc<str>>,
        ink_bounds: Option<Rect>,
        ops: Vec<DrawOp>,
        source_root_height: f64,
        fonts: Option<Arc<FrozenFontRegistry>>,
    ) -> Self {
        let Some(bounds) = ink_bounds else {
            return Self::empty(panel, layer_slot, role, name, source_root_height);
        };
        if bounds.width() <= 0.0 || bounds.height() <= 0.0 || ops.is_empty() {
            return Self::empty(panel, layer_slot, role, name, source_root_height);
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
            ops: ops.into(),
            source_root_height,
            fonts,
            cached_output: Arc::new(OnceLock::new()),
        }
    }

    /// Source panel path from which this fragment was extracted.
    #[must_use]
    pub const fn panel(&self) -> &PanelPath {
        &self.panel
    }

    /// Owning layer slot in the source scene.
    #[must_use]
    pub const fn layer_slot(&self) -> LayerSlot {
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
            && self.ops.len() == other.ops.len()
            && self
                .ops
                .iter()
                .zip(other.ops.iter())
                .all(|(a, b)| format!("{a:?}") == format!("{b:?}"))
    }

    /// Materialize this frozen fragment into a standalone transparent [`Output`]
    /// whose viewport `(0, 0, width, height)` tightly frames its clipped source ink.
    /// Returns `Ok(None)` when [`Self::is_empty`] is `true`.
    pub(crate) fn to_output(&self) -> Result<Option<Output>> {
        if self.is_empty {
            return Ok(None);
        }
        if let Some(existing) = self.cached_output.get() {
            return Ok(Some(existing.clone()));
        }
        let out = render_ops_to_output(
            &self.ops,
            self.origin_css,
            (self.width, self.height),
            self.source_root_height,
            self.fonts.clone(),
        )?;
        let _ = self.cached_output.set(out.clone());
        Ok(Some(out))
    }
}

/// Replay captured `DrawOp`s inside a transparent canonical SVG [`Output`] of size
/// `(width, height)`, shifting source top-down CSS `origin` to `(0, 0)`.
///
/// Wrapping the body in a single `<g transform="translate(-ox -oy)">` preserves
/// every clip path (including holes), `userSpaceOnUse` gradient/pattern, blend
/// mode, group isolation, inline image, and text placement verbatim.
pub(crate) fn render_ops_to_output(
    ops: &[DrawOp],
    origin_css: (f64, f64),
    size: (f64, f64),
    source_root_height: f64,
    fonts: Option<Arc<FrozenFontRegistry>>,
) -> Result<Output> {
    let (w, h) = size;
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return Err(Error::Render(
            "frozen vector fragment dimensions must be finite and positive".into(),
        ));
    }
    let mut backend = SvgBackend::in_memory_with_frozen_fonts(w, h, fonts);
    Backend::begin(&mut backend, w, h)?;
    let (ox, oy) = origin_css;
    let needs_shift = ox != 0.0 || oy != 0.0;
    if needs_shift {
        backend.begin_translate_group(-ox, -oy)?;
    }
    let y_shift = h - source_root_height;
    for op in ops {
        match op {
            DrawOp::BeginRectClip(r) => {
                // `SvgBackend::begin_clip` converts y-up `r` via `top = self.height - r.y1`.
                // Adjusting by `h - source_root_height` yields the exact original CSS top/bottom
                // inside the outer `<g transform="translate(-ox -oy)">` frame.
                let adjusted = PixelRect::new(r.x0, r.x1, r.y0 + y_shift, r.y1 + y_shift);
                backend.begin_clip(adjusted)?;
            }
            DrawOp::BeginPathClip { svg_d, fill_rule } => {
                backend.begin_path_clip(svg_d, *fill_rule)?;
            }
            DrawOp::EndClip => backend.end_clip()?,
            DrawOp::BeginGroup {
                opacity,
                blend,
                isolation,
            } => backend.begin_composite_group(*opacity, *blend, *isolation)?,
            DrawOp::EndGroup => backend.end_composite_group()?,
            DrawOp::Path(vp) => backend.draw_vector_path(vp)?,
            DrawOp::Image(img) => backend.draw_inline_image(img)?,
            DrawOp::Text(placed) => {
                let mut shifted = placed.clone();
                shifted.placement.position.y += y_shift;
                shifted.draw(&mut backend)?;
            }
        }
    }
    if needs_shift {
        backend.end_translate_group()?;
    }
    Backend::end(&mut backend)?;
    let scene = crate::scene::RenderedScene::new(
        crate::layout::RootSize::new(w, h),
        backend.into_output(),
    )?;
    Ok(Output::new(scene))
}

/// One captured drawable entry retained by a rendered scene's [`DrawnRegistry`].
#[derive(Debug, Clone)]
pub(crate) struct DrawnEntry {
    pub(crate) reference: ElementRef,
    pub(crate) name: Option<Arc<str>>,
    pub(crate) panel: PanelPath,
    pub(crate) axis: Option<AxisRef>,
    pub(crate) element_path: Vec<usize>,
    pub(crate) ops: Vec<DrawOp>,
    pub(crate) ink_bounds: Option<Rect>,
    pub(crate) source_root_height: f64,
    /// When `Some`, extracting this individual child cannot faithfully reproduce
    /// joint compositing (isolated opacity `< 1.0` or non-normal blend across
    /// overlapping siblings) and must direct the caller to the enclosing group.
    pub(crate) blocked_by_group: Option<(ElementRef, Option<Arc<str>>)>,
}

/// Recorded winning-pass projection metadata for one rendered native panel.
#[derive(Debug)]
pub(crate) struct CapturedPanelProjection {
    pub(crate) panel: PanelPath,
    pub(crate) projection: std::panic::AssertUnwindSafe<Projection>,
    pub(crate) root_size: (f64, f64),
    pub(crate) root_id: InstanceId,
}

impl Clone for CapturedPanelProjection {
    fn clone(&self) -> Self {
        Self {
            panel: self.panel.clone(),
            projection: std::panic::AssertUnwindSafe(self.projection.0.clone()),
            root_size: self.root_size,
            root_id: self.root_id.clone(),
        }
    }
}

impl std::panic::RefUnwindSafe for DrawnRegistry {}
impl std::panic::UnwindSafe for DrawnRegistry {}

/// Mutable per-operation collector reset per panel on each layout feedback round.
#[derive(Debug, Default)]
pub(crate) struct DrawnCollector {
    panels: Vec<CapturedPanelProjection>,
    entries: Vec<DrawnEntry>,
}

impl DrawnCollector {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Record or replace the active panel's frozen projection for this trial round.
    pub(crate) fn record_panel(
        &mut self,
        panel: &PanelPath,
        projection: Projection,
        root_size: (f64, f64),
        root_id: InstanceId,
    ) {
        if let Some(slot) = self.panels.iter_mut().find(|p| &p.panel == panel) {
            slot.projection = std::panic::AssertUnwindSafe(projection);
            slot.root_size = root_size;
            slot.root_id = root_id;
        } else {
            self.panels.push(CapturedPanelProjection {
                panel: panel.clone(),
                projection: std::panic::AssertUnwindSafe(projection),
                root_size,
                root_id,
            });
        }
    }

    /// Discard prior fit-trial primary entries for `panel` before recording final primary marks.
    pub(crate) fn reset_panel_primary(&mut self, panel: &PanelPath) {
        self.entries
            .retain(|e| !(&e.panel == panel && e.reference.layer_slot() == LayerSlot::Primary));
    }

    /// Discard prior fit-trial entries for `panel` before re-measuring its authored layers.
    pub(crate) fn reset_panel_authored(&mut self, panel: &PanelPath) {
        self.entries.retain(|e| {
            !(&e.panel == panel && matches!(e.reference.layer_slot(), LayerSlot::Added(_)))
        });
    }

    /// Append one captured declaration entry.
    pub(crate) fn push(&mut self, entry: DrawnEntry) {
        self.entries.push(entry);
    }

    /// Freeze this collector into an immutable [`DrawnRegistry`].
    pub(crate) fn finish(self, fonts: Option<Arc<FrozenFontRegistry>>) -> DrawnRegistry {
        DrawnRegistry {
            panels: self.panels,
            entries: self.entries,
            fonts,
        }
    }
}

/// Immutable per-scene registry of frozen panel projections and extractable native elements.
#[derive(Debug, Clone, Default)]
pub(crate) struct DrawnRegistry {
    panels: Vec<CapturedPanelProjection>,
    entries: Vec<DrawnEntry>,
    fonts: Option<Arc<FrozenFontRegistry>>,
}

impl DrawnRegistry {
    /// Borrow all captured native panel projections.
    pub(crate) fn panels(&self) -> &[CapturedPanelProjection] {
        &self.panels
    }

    /// Lookup one explicit panel's frozen projection.
    pub(crate) fn panel_projection(&self, path: &PanelPath) -> Result<&CapturedPanelProjection> {
        self.panels
            .iter()
            .find(|p| &p.panel == path)
            .ok_or_else(|| {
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

    /// Resolve a frozen [`DrawnElement`] strictly by birth identity (`ElementRef`),
    /// supporting both declaration references and sub-member selections (`row_id`/`row_slot`/`group`/`member`),
    /// never matching by sibling name across foreign outputs.
    pub(crate) fn get(
        &self,
        reference: &ElementRef,
        panel: Option<&PanelPath>,
    ) -> Result<DrawnElement> {
        let target_panel = panel.or_else(|| {
            reference
                .is_occurrence_restricted()
                .then(|| reference.panel())
        });
        let target_sel = reference.selection();
        let matches: Vec<&DrawnEntry> = self
            .entries
            .iter()
            .filter(|entry| {
                entry.reference.same_declaration(reference)
                    && entry.reference.selection() == target_sel
                    && target_panel.is_none_or(|tp| &entry.panel == tp)
            })
            .collect();
        match matches.as_slice() {
            [] => {
                let foreign_root = !self.panels.is_empty()
                    && self
                        .panels
                        .iter()
                        .all(|p| p.root_id != *reference.root_id());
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
            [entry] => self.materialize_entry(entry),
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
                entry.reference.selection() == target_sel
                    && selector.panel.as_ref().is_none_or(|p| &entry.panel == p)
                    && selector
                        .slot
                        .is_none_or(|s| entry.reference.layer_slot() == s)
                    && selector
                        .name
                        .as_deref()
                        .is_none_or(|n| entry.name.as_deref() == Some(n))
                    && selector.role.is_none_or(|r| entry.reference.role() == r)
                    && selector
                        .side
                        .is_none_or(|s| entry.reference.side() == Some(s))
                    && selector
                        .axis
                        .as_ref()
                        .is_none_or(|a| entry.axis.as_ref() == Some(a))
                    && (selector.element_path.is_empty()
                        || entry.element_path == selector.element_path)
            })
            .collect();
        match matches.as_slice() {
            [] => Err(Error::Data(
                format!("drawn selector {selector:?} matched no element in source Output (missing or deleted)").into(),
            )),
            [entry] => self.materialize_entry(entry),
            many => Err(Error::Data(
                format!(
                    "drawn selector {selector:?} is ambiguous: matched {} drawn elements; narrow panel, slot, name, or role",
                    many.len()
                )
                .into(),
            )),
        }
    }

    fn materialize_entry(&self, entry: &DrawnEntry) -> Result<DrawnElement> {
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
        Ok(DrawnElement::from_captured(
            entry.panel.clone(),
            entry.reference.layer_slot(),
            entry.reference.role(),
            entry.name.clone(),
            entry.ink_bounds,
            entry.ops.clone(),
            entry.source_root_height,
            self.fonts.clone(),
        ))
    }
}

/// Compute exact top-down CSS ink bounds of `ops`, intersecting every painted
/// primitive against all active rect/path clip scopes (including `inherited_clips`).
/// Returns `None` when no visible ink survives clipping (known-empty).
#[expect(
    clippy::too_many_lines,
    reason = "tracks nested rect/path clip scopes across path, image, and text draw ops"
)]
pub(crate) fn compute_clipped_ink_bounds(
    ops: &[DrawOp],
    inherited_clips: &[Rect],
    source_root_height: f64,
) -> Option<Rect> {
    let mut clip_stack: Vec<Option<Rect>> = inherited_clips.iter().copied().map(Some).collect();
    let mut acc: Option<(f64, f64, f64, f64)> = None;

    let current_clip = |stack: &[Option<Rect>]| -> Option<Option<Rect>> {
        // Returns `None` if an active clip collapsed to empty!
        // Returns `Some(None)` if unclipped.
        // Returns `Some(Some(r))` if clipped to non-empty `r`.
        let mut active: Option<Rect> = None;
        for c in stack {
            let rect = (*c)?;
            active = match active {
                None => Some(rect),
                Some(prev) => Some(prev.intersection(rect)?),
            };
        }
        Some(active)
    };

    let mut include_box = |x0: f64, y0: f64, x1: f64, y1: f64, stack: &[Option<Rect>]| {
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
        acc = Some(match acc {
            None => (rx0, ry0, rx1, ry1),
            Some(a) => (a.0.min(rx0), a.1.min(ry0), a.2.max(rx1), a.3.max(ry1)),
        });
    };

    for op in ops {
        match op {
            DrawOp::BeginRectClip(r) => {
                let top = source_root_height - r.y1;
                let w = r.x1 - r.x0;
                let h = r.y1 - r.y0;
                let rect = (w > 0.0 && h > 0.0)
                    .then(|| Rect::new(r.x0, top, w, h).ok())
                    .flatten();
                clip_stack.push(rect);
            }
            DrawOp::BeginPathClip { svg_d, fill_rule } => {
                let rect = Path2D::from_svg_d(svg_d, *fill_rule)
                    .and_then(|p| p.bounds())
                    .and_then(|(x0, y0, x1, y1)| {
                        let w = x1 - x0;
                        let h = y1 - y0;
                        (w > 0.0 && h > 0.0)
                            .then(|| Rect::new(x0, y0, w, h).ok())
                            .flatten()
                    });
                clip_stack.push(rect);
            }
            DrawOp::EndClip => {
                let _ = clip_stack.pop();
            }
            DrawOp::Path(vp) => {
                let has_fill = match &vp.fill {
                    None => false,
                    Some(CanonicalSvgPaint::Solid(c)) => c.get_alpha() > 0.0,
                    Some(_) => true,
                };
                let stroke_pad = vp.stroke.as_ref().and_then(|s| {
                    let vis = match &s.paint {
                        CanonicalSvgPaint::Solid(c) => c.get_alpha() > 0.0,
                        _ => true,
                    };
                    (vis && s.width > 0.0).then_some(s.width * 0.5)
                });
                if !has_fill && stroke_pad.is_none() {
                    continue;
                }
                let Some(path) = Path2D::from_svg_d(&vp.svg_d, vp.fill_rule) else {
                    continue;
                };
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
                include_box(x0 - pad_x, y0 - pad_y, x1 + pad_x, y1 + pad_y, &clip_stack);
            }
            DrawOp::Image(img) if img.width > 0.0 && img.height > 0.0 => {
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
                    include_box(x0, y0, x1, y1, &clip_stack);
                } else {
                    include_box(
                        img.x,
                        img.y,
                        img.x + img.width,
                        img.y + img.height,
                        &clip_stack,
                    );
                }
            }
            DrawOp::Text(placed) => {
                let x = placed.placement.position.x;
                let y_css = source_root_height - placed.placement.position.y;
                let w = placed.plan.width().max(1.0);
                let h = placed.plan.height().max(1.0);
                include_box(x, y_css - h, x + w, y_css, &clip_stack);
            }
            DrawOp::BeginGroup { .. } | DrawOp::EndGroup | DrawOp::Image(_) => {}
        }
    }

    let (x0, y0, x1, y1) = acc?;
    let w = x1 - x0;
    let h = y1 - y0;
    if w > 0.0 && h > 0.0 {
        Rect::new(x0, y0, w, h).ok()
    } else {
        None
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
        DrawOp::BeginPathClip { svg_d, fill_rule } => Path2D::from_svg_d(svg_d, *fill_rule)
            .and_then(|p| p.bounds())
            .and_then(|(x0, y0, x1, y1)| {
                let w = x1 - x0;
                let h = y1 - y0;
                (w > 0.0 && h > 0.0)
                    .then(|| Rect::new(x0, y0, w, h).ok())
                    .flatten()
            }),
        _ => None,
    }
}

/// Wrap `inner` ops inside `ancestor_clips` (`BeginRectClip` / `BeginPathClip`) with balanced `EndClip`.
pub(crate) fn wrap_with_clips(ancestor_clips: &[DrawOp], inner: &[DrawOp]) -> Vec<DrawOp> {
    if ancestor_clips.is_empty() {
        return inner.to_vec();
    }
    let mut out = Vec::with_capacity(ancestor_clips.len() * 2 + inner.len());
    out.extend(ancestor_clips.iter().cloned());
    out.extend(inner.iter().cloned());
    for _ in ancestor_clips {
        out.push(DrawOp::EndClip);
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
