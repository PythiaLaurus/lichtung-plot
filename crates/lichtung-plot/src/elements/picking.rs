//! Real per-frame semantic picking, exact binary64 visible hit-testing, and coordinate unprojection (`02`).

use std::collections::HashMap;

use crate::{
    coordinates::{AxisRef, DataPosition, Inverse2D},
    data::{InstanceId, SourceRows},
    elements::{
        picking_scene::PickScene, ElementRef, ElementRole, ElementSide, GeometryKind, LayerSlot,
        MemberKey,
    },
    layout::{PanelPath, Projection, Rect},
    Error, Output, Result,
};

/// Opaque identity of a single rendered [`PickFrame`] (`02`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrameId(InstanceId);

impl FrameId {
    pub(crate) fn new() -> Self {
        Self(InstanceId::new())
    }
}

/// One semantic geometry sub-part belonging to a [`PickedElement`].
#[derive(Debug, Clone)]
pub struct PickedPart {
    pub(crate) kind: GeometryKind,
    pub(crate) member_key: Option<MemberKey>,
    pub(crate) axis: Option<AxisRef>,
    pub(crate) side: Option<ElementSide>,
    pub(crate) ink_bounds: Option<Rect>,
    pub(crate) visible_bounds: Option<Rect>,
}

impl PickedPart {
    /// Coarse geometry kind.
    #[must_use]
    pub const fn kind(&self) -> GeometryKind {
        self.kind
    }

    /// Optional scientific member key for this sub-part.
    #[must_use]
    pub const fn member_key(&self) -> Option<&MemberKey> {
        self.member_key.as_ref()
    }

    /// Optional coordinate axis qualifier.
    #[must_use]
    pub const fn axis(&self) -> Option<&AxisRef> {
        self.axis.as_ref()
    }

    /// Optional scientific side qualifier.
    #[must_use]
    pub const fn side(&self) -> Option<ElementSide> {
        self.side
    }

    /// Unclipped ink bounding box in CSS pixels, if any.
    #[must_use]
    pub const fn ink_bounds(&self) -> Option<Rect> {
        self.ink_bounds
    }

    /// Clipped visible ink bounding box in CSS pixels, if any.
    #[must_use]
    pub const fn visible_bounds(&self) -> Option<Rect> {
        self.visible_bounds
    }
}

/// One owned semantic record captured inside a [`PickFrame`].
#[derive(Debug, Clone)]
pub struct PickedElement {
    pub(crate) frame_id: FrameId,
    pub(crate) panel: PanelPath,
    pub(crate) layer_slot: Option<LayerSlot>,
    pub(crate) role: ElementRole,
    pub(crate) geometry_kinds: Vec<GeometryKind>,
    pub(crate) declaration: Option<ElementRef>,
    pub(crate) reference: Option<ElementRef>,
    pub(crate) member_key: Option<MemberKey>,
    pub(crate) source_rows: Option<SourceRows>,
    pub(crate) data_position: Option<DataPosition>,
    pub(crate) draw_order: usize,
    pub(crate) ink_bounds: Option<Rect>,
    pub(crate) visible_bounds: Option<Rect>,
    pub(crate) parts: Vec<PickedPart>,
}

impl PickedElement {
    /// Identity of the owning [`PickFrame`].
    #[must_use]
    pub const fn frame_id(&self) -> &FrameId {
        &self.frame_id
    }

    /// Canonical panel path where this element was drawn.
    #[must_use]
    pub const fn panel(&self) -> &PanelPath {
        &self.panel
    }

    /// Owning layer slot, if this element belongs to a scientific layer.
    #[must_use]
    pub const fn layer_slot(&self) -> Option<LayerSlot> {
        self.layer_slot
    }

    /// Semantic drawing role.
    #[must_use]
    pub const fn role(&self) -> ElementRole {
        self.role
    }

    /// Geometry kinds generated for this element in this frame.
    #[must_use]
    pub fn geometry_kinds(&self) -> &[GeometryKind] {
        &self.geometry_kinds
    }

    /// Associated configuration declaration reference, if any.
    #[must_use]
    pub const fn declaration(&self) -> Option<&ElementRef> {
        self.declaration.as_ref()
    }

    /// Addressable declaration or member reference, if resolvable on the configuration.
    #[must_use]
    pub const fn reference(&self) -> Option<&ElementRef> {
        self.reference.as_ref()
    }

    /// Scientific member key, if any.
    #[must_use]
    pub const fn member_key(&self) -> Option<&MemberKey> {
        self.member_key.as_ref()
    }

    /// Original source-row identities contributing to this hit unit, if any.
    #[must_use]
    pub const fn source_rows(&self) -> Option<&SourceRows> {
        self.source_rows.as_ref()
    }

    /// Known scientific data position in this frame, if unique.
    #[must_use]
    pub const fn data_position(&self) -> Option<&DataPosition> {
        self.data_position.as_ref()
    }

    /// Monotonic final paint order ordinal in this frame (larger is in front).
    #[must_use]
    pub const fn draw_order(&self) -> usize {
        self.draw_order
    }

    /// Unclipped ink bounds in CSS pixels, if any.
    #[must_use]
    pub const fn ink_bounds(&self) -> Option<Rect> {
        self.ink_bounds
    }

    /// Clipped visible ink bounds in CSS pixels, if any.
    #[must_use]
    pub const fn visible_bounds(&self) -> Option<Rect> {
        self.visible_bounds
    }

    /// Individual sub-parts generated for this element.
    #[must_use]
    pub fn parts(&self) -> &[PickedPart] {
        &self.parts
    }
}

/// One front-to-back hit returned by [`PickFrame::hit_test`].
#[derive(Debug, Clone)]
pub struct Hit {
    pub(crate) element: Option<PickedElement>,
    pub(crate) panel: PanelPath,
    pub(crate) layer_slot: Option<LayerSlot>,
    pub(crate) source_rows: Option<SourceRows>,
    pub(crate) data_position: Option<DataPosition>,
    pub(crate) css_position: (f64, f64),
}

impl Hit {
    /// Matched semantic element record from the same frame.
    #[must_use]
    pub const fn element(&self) -> Option<&PickedElement> {
        self.element.as_ref()
    }

    /// Canonical panel path.
    #[must_use]
    pub const fn panel(&self) -> &PanelPath {
        &self.panel
    }

    /// Owning scientific layer slot, if applicable.
    #[must_use]
    pub const fn layer_slot(&self) -> Option<LayerSlot> {
        self.layer_slot
    }

    /// Original source-row identities associated with this hit, if any.
    #[must_use]
    pub const fn source_rows(&self) -> Option<&SourceRows> {
        self.source_rows.as_ref()
    }

    /// Unique scientific data position associated with this hit, if any.
    #[must_use]
    pub const fn data_position(&self) -> Option<&DataPosition> {
        self.data_position.as_ref()
    }

    /// Query position in top-down CSS pixels.
    #[must_use]
    pub const fn css_position(&self) -> (f64, f64) {
        self.css_position
    }
}

/// Captured projection for one panel in a [`PickFrame`].
#[derive(Debug, Clone)]
pub(crate) struct PanelProjectionRecord {
    pub(crate) panel: PanelPath,
    pub(crate) projection: Projection,
    pub(crate) root_height: f64,
}

/// Per-render collector stored inside `OperationContext` only during `render_for_picking()`.
///
/// Allocates monotonic `u32` owner IDs across layout-fit trials so every ID referenced inside
/// the winning frozen `TextReplayPlan` resolves without stale indices, while per-panel buckets
/// track only the latest trial's registered declarations (including prepared-but-clipped or
/// zero-alpha elements retained with `visible_bounds: None`).
#[derive(Debug, Default)]
pub(crate) struct PickCollector {
    pub(crate) frame_id: Option<FrameId>,
    pub(crate) owners: Vec<PickedElement>,
    pub(crate) panels: HashMap<PanelPath, PanelPickBucket>,
    pub(crate) scene: Option<PickScene>,
}

/// One panel's latest-trial pick owner IDs (reset cleanly on each fit round).
#[derive(Debug, Default, Clone)]
pub(crate) struct PanelPickBucket {
    pub(crate) projection: Option<PanelProjectionRecord>,
    pub(crate) primary_owners: Vec<u32>,
    pub(crate) authored_owners: Vec<u32>,
    pub(crate) layer_order: Vec<LayerSlot>,
}

impl PickCollector {
    pub(crate) fn new() -> Self {
        Self {
            frame_id: Some(FrameId::new()),
            owners: Vec::new(),
            panels: HashMap::new(),
            scene: None,
        }
    }

    pub(crate) fn frame_id(&self) -> FrameId {
        self.frame_id.clone().unwrap_or_else(FrameId::new)
    }

    pub(crate) fn ensure_panel_projection(
        &mut self,
        panel: &PanelPath,
        projection: Projection,
        root_height: f64,
        layer_order: Vec<LayerSlot>,
    ) {
        let bucket = self.panels.entry(panel.clone()).or_default();
        bucket.projection = Some(PanelProjectionRecord {
            panel: panel.clone(),
            projection,
            root_height,
        });
        bucket.layer_order = layer_order;
    }

    pub(crate) fn reset_panel_primary(
        &mut self,
        panel: &PanelPath,
        projection: Projection,
        root_height: f64,
        layer_order: Vec<LayerSlot>,
    ) {
        let bucket = self.panels.entry(panel.clone()).or_default();
        bucket.projection = Some(PanelProjectionRecord {
            panel: panel.clone(),
            projection,
            root_height,
        });
        bucket.primary_owners.clear();
        bucket.layer_order = layer_order;
    }

    pub(crate) fn reset_panel_authored(&mut self, panel: &PanelPath) {
        let bucket = self.panels.entry(panel.clone()).or_default();
        bucket.authored_owners.clear();
    }

    pub(crate) fn register_primary_owner(
        &mut self,
        panel: &PanelPath,
        element: PickedElement,
    ) -> Option<u32> {
        let id = u32::try_from(self.owners.len()).ok()?;
        self.owners.push(element);
        self.panels
            .entry(panel.clone())
            .or_default()
            .primary_owners
            .push(id);
        Some(id)
    }

    pub(crate) fn register_authored_owner(
        &mut self,
        panel: &PanelPath,
        element: PickedElement,
    ) -> Option<u32> {
        let id = u32::try_from(self.owners.len()).ok()?;
        self.owners.push(element);
        self.panels
            .entry(panel.clone())
            .or_default()
            .authored_owners
            .push(id);
        Some(id)
    }

    pub(crate) fn add_owner_geometry_kind(&mut self, owner_id: u32, kind: GeometryKind) {
        if let Some(el) = self.owners.get_mut(owner_id as usize) {
            if !el.geometry_kinds.contains(&kind) {
                el.geometry_kinds.push(kind);
            }
        }
    }

    pub(crate) fn set_scene(&mut self, scene: PickScene) {
        self.scene = Some(scene);
    }

    #[expect(
        clippy::too_many_lines,
        reason = "reconciles winning paint order with logical layer order and retains unrendered declarations"
    )]
    pub(crate) fn finish(self, output: Output) -> PickFrame {
        let frame_id = self.frame_id();
        let scene = self.scene.unwrap_or_default();
        let extents = scene.owner_extents();
        let mut projections = Vec::new();
        let mut panel_keys: Vec<_> = self.panels.into_iter().collect();
        panel_keys.sort_by(|a, b| format!("{:?}", a.0).cmp(&format!("{:?}", b.0)));

        // Gather all active owner IDs from latest-trial panel buckets plus any owner actually
        // emitted into the winning frozen replay plan (preserving logical order for unrendered
        // declarations so `visible_bounds: None` items stay inspectable in `elements()`).
        let mut ordered_ids: Vec<u32> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (_panel, bucket) in panel_keys {
            if let Some(proj) = bucket.projection {
                projections.push(proj);
            }
            if bucket.layer_order.is_empty() {
                for id in bucket
                    .primary_owners
                    .into_iter()
                    .chain(bucket.authored_owners)
                {
                    if seen.insert(id) {
                        ordered_ids.push(id);
                    }
                }
            } else {
                let mut primary = Some(bucket.primary_owners);
                let mut authored = bucket.authored_owners;
                for slot in &bucket.layer_order {
                    if *slot == LayerSlot::Primary {
                        if let Some(ids) = primary.take() {
                            for id in ids {
                                if seen.insert(id) {
                                    ordered_ids.push(id);
                                }
                            }
                        }
                    } else {
                        let mut rest = Vec::new();
                        for id in authored {
                            if self
                                .owners
                                .get(id as usize)
                                .is_some_and(|e| e.layer_slot == Some(*slot))
                            {
                                if seen.insert(id) {
                                    ordered_ids.push(id);
                                }
                            } else {
                                rest.push(id);
                            }
                        }
                        authored = rest;
                    }
                }
                if let Some(ids) = primary.take() {
                    for id in ids {
                        if seen.insert(id) {
                            ordered_ids.push(id);
                        }
                    }
                }
                for id in authored {
                    if seen.insert(id) {
                        ordered_ids.push(id);
                    }
                }
            }
        }
        let mut extra_emitted: Vec<(usize, u32)> = extents
            .iter()
            .filter(|(&id, _)| !seen.contains(&id))
            .map(|(&id, ext)| (ext.last_op_order.unwrap_or(usize::MAX), id))
            .collect();
        extra_emitted.sort_unstable();
        for (_, id) in extra_emitted {
            if seen.insert(id) {
                ordered_ids.push(id);
            }
        }

        // Order elements with emitted ops strictly by actual winning paint ordinal, keeping
        // prepared-but-unrendered entries stably positioned alongside them.
        let mut ranked: Vec<(usize, usize, u32)> = ordered_ids
            .into_iter()
            .enumerate()
            .map(|(logical, id)| {
                let op_ord = extents
                    .get(&id)
                    .and_then(|e| e.last_op_order)
                    .unwrap_or(usize::MAX);
                (op_ord, logical, id)
            })
            .collect();
        ranked.sort_unstable_by_key(|&(op_ord, logical, _)| (op_ord, logical));

        let mut elements = Vec::with_capacity(ranked.len());
        let mut owner_to_element: HashMap<u32, usize> = HashMap::with_capacity(ranked.len());
        let mut owners = self.owners;
        for (draw_order, (_, _, id)) in ranked.into_iter().enumerate() {
            let Some(slot_ref) = owners.get_mut(id as usize) else {
                continue;
            };
            let mut el = slot_ref.clone();
            el.frame_id = frame_id.clone();
            el.draw_order = draw_order;
            if let Some(ext) = extents.get(&id) {
                el.ink_bounds = ext.ink_rect();
                el.visible_bounds = ext.visible_rect();
            } else {
                el.ink_bounds = None;
                el.visible_bounds = None;
            }
            let el_idx = elements.len();
            elements.push(el);
            owner_to_element.insert(id, el_idx);
        }

        PickFrame {
            frame_id,
            output,
            elements,
            owner_to_element,
            scene,
            projections,
        }
    }
}

/// Same-frame frozen output paired with exact binary64 visible geometry scene and projections (`02`).
#[derive(Debug, Clone)]
pub struct PickFrame {
    frame_id: FrameId,
    output: Output,
    elements: Vec<PickedElement>,
    owner_to_element: HashMap<u32, usize>,
    scene: PickScene,
    projections: Vec<PanelProjectionRecord>,
}

impl PickFrame {
    /// Identity of this prepared frame.
    #[must_use]
    pub const fn frame_id(&self) -> &FrameId {
        &self.frame_id
    }

    /// The exact frozen [`Output`] generated in the same preparation pass.
    #[must_use]
    pub const fn output(&self) -> &Output {
        &self.output
    }

    /// All semantic element records captured in this frame, in draw order.
    #[must_use]
    pub fn elements(&self) -> &[PickedElement] {
        &self.elements
    }

    /// Exact visible hit test at top-down CSS pixel `point` with radius `0.0`.
    pub fn hit_test(&self, point: (f64, f64)) -> Result<Vec<Hit>> {
        self.hit_test_with_radius(point, 0.0)
    }

    /// Exact visible hit test at top-down CSS pixel `point` with non-negative CSS pixel `radius`.
    ///
    /// Hits are returned front-to-back (topmost visible paint pass first) and include only
    /// semantic elements whose actual frozen painted ink contributes visibly at `point`
    /// (or within `radius`), respecting exact stroke dashes and `gap_paint`, caps/joins/miter,
    /// fill rules and holes, clipping, glyph outlines, pixel alpha, spatial paint alpha,
    /// opaque occlusion (including non-pickable chrome), and W3C group compositing.
    /// Multiple `PathEffect` passes belonging to the same semantic element or source row are
    /// deduplicated into one [`Hit`] ranked by its topmost visible pass.
    pub fn hit_test_with_radius(&self, point: (f64, f64), radius: f64) -> Result<Vec<Hit>> {
        if !point.0.is_finite() || !point.1.is_finite() {
            return Err(Error::Data(
                "hit_test point coordinates must be finite".into(),
            ));
        }
        if !radius.is_finite() || radius < 0.0 {
            return Err(Error::Data(
                format!("hit_test radius must be finite and non-negative; got {radius}").into(),
            ));
        }
        let owner_ids = self.scene.hit_owners(point, radius);
        let mut hits = Vec::with_capacity(owner_ids.len());
        for owner_id in owner_ids {
            let Some(&idx) = self.owner_to_element.get(&owner_id) else {
                continue;
            };
            let el = self.elements[idx].clone();
            hits.push(Hit {
                panel: el.panel.clone(),
                layer_slot: el.layer_slot,
                source_rows: el.source_rows.clone(),
                data_position: el.data_position.clone(),
                element: Some(el),
                css_position: point,
            });
        }
        Ok(hits)
    }

    fn resolve_projection(&self, panel: Option<&PanelPath>) -> Result<&PanelProjectionRecord> {
        if let Some(target) = panel {
            self.projections
                .iter()
                .find(|p| &p.panel == target)
                .ok_or_else(|| {
                    Error::Data(format!("no prepared projection for panel {target:?}").into())
                })
        } else if self.projections.len() == 1 {
            Ok(&self.projections[0])
        } else if self.projections.is_empty() {
            Err(Error::Data("this frame has no projected data panel".into()))
        } else {
            Err(Error::Data(
                "multiple panels in frame; specify panel explicitly".into(),
            ))
        }
    }

    /// Project a 2D data coordinate `(x, y)` to top-down CSS pixels in the unique panel.
    pub fn project(&self, point: (f64, f64)) -> Result<Option<(f64, f64)>> {
        self.project_with(None, point)
    }

    /// Project a 2D data coordinate `(x, y)` to top-down CSS pixels in `panel`.
    pub fn project_in(&self, panel: &PanelPath, point: (f64, f64)) -> Result<Option<(f64, f64)>> {
        self.project_with(Some(panel), point)
    }

    fn project_with(
        &self,
        panel: Option<&PanelPath>,
        point: (f64, f64),
    ) -> Result<Option<(f64, f64)>> {
        if !point.0.is_finite() || !point.1.is_finite() {
            return Err(Error::Data("project point must be finite".into()));
        }
        let rec = self.resolve_projection(panel)?;
        Ok(rec
            .projection
            .project_checked(point.0, point.1)
            .map(|(px, py_up)| (px, rec.root_height - py_up)))
    }

    /// Invert a top-down CSS pixel position back to data space (`Inverse2D`) in the unique panel.
    pub fn unproject(&self, css: (f64, f64)) -> Result<Inverse2D> {
        self.unproject_with(None, css)
    }

    /// Invert a top-down CSS pixel position back to data space (`Inverse2D`) in `panel`.
    pub fn unproject_in(&self, panel: &PanelPath, css: (f64, f64)) -> Result<Inverse2D> {
        self.unproject_with(Some(panel), css)
    }

    fn unproject_with(&self, panel: Option<&PanelPath>, css: (f64, f64)) -> Result<Inverse2D> {
        if !css.0.is_finite() || !css.1.is_finite() {
            return Err(Error::Data("unproject point must be finite".into()));
        }
        let rec = self.resolve_projection(panel)?;
        rec.projection.unproject_2d(css.0, rec.root_height - css.1)
    }
}
