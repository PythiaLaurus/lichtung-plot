//! Real per-frame semantic picking, exact binary64 visible hit-testing, and coordinate unprojection (`02`).

mod cell;
mod composition;
pub use cell::{CellHit, CellRole};
pub(crate) use composition::CompositionPicks;

use std::collections::HashMap;
use std::sync::Arc;

use crate::{
    coordinates::{AxisRef, DataPosition, Inverse2D},
    data::{GroupKey, InstanceId, SourceRows},
    elements::{
        drawn::CapturedPanelProjection, picking_scene::PickScene, ElementRef, ElementRole,
        ElementSide, GeometryKind, LayerSlot, MemberKey,
    },
    guides::GuideHit,
    layout::{PanelPath, Rect},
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

/// A path remains a single paint and pick owner. Its scientific parts are
/// adjacent observations, independent of stroke batching and tessellation.
#[derive(Debug)]
pub(crate) struct ConnectionMembers {
    rows: Option<SourceRows>,
    members: Option<crate::data::SourceMembers>,
    parts: Vec<PickedPart>,
}

impl ConnectionMembers {
    pub(crate) fn new(
        pairs: impl IntoIterator<Item = [usize; 2]>,
        group: Option<&crate::data::GroupKey>,
        ids: Option<&SourceRows>,
        domain: Option<&crate::stats::results::MappedDomain>,
        original_slot: impl Fn(usize) -> usize,
    ) -> Result<Self> {
        use crate::data::source::{collect_source, push_source};
        let keys = domain.and_then(|d| d.info().keys());
        let key = |row| {
            keys.and_then(|column| column.get(row).flatten())
                .cloned()
                .unwrap_or_else(|| {
                    ids.and_then(|ids| ids.get(row))
                        .unwrap_or_else(|| original_slot(row))
                        .into()
                })
        };
        let mut slots = Vec::new();
        let mut parts = Vec::new();
        for [a, b] in pairs {
            crate::operation::check()?;
            if slots.last() != Some(&a) {
                push_source(&mut slots, a)?;
            }
            push_source(&mut slots, b)?;
            let mut segment = MemberKey::segment(key(a), key(b))?;
            if let Some(group) = group {
                segment = segment.group(group.clone());
            }
            push_source(
                &mut parts,
                PickedPart {
                    kind: GeometryKind::Segment,
                    member_key: Some(segment),
                    axis: None,
                    side: None,
                    ink_bounds: None,
                    visible_bounds: None,
                },
            )?;
        }
        let members = if let Some(domain) = domain {
            let cells = collect_source(slots.iter().map(|&slot| domain.members(slot)))?;
            crate::data::SourceMembers::concatenate(&cells)?
        } else {
            None
        };
        let rows = if let Some(relation) = &members {
            relation.aligned_row_ids()?
        } else if let Some(ids) = ids {
            let rows = collect_source(slots.iter().map(|&slot| {
                ids.get(slot)
                    .ok_or_else(|| Error::Render("connection endpoint outside source rows".into()))
            }))?;
            match SourceRows::index(rows)? {
                crate::values::RowIndex::Unique(rows) => Some(rows),
                crate::values::RowIndex::Duplicate(_) => None,
            }
        } else {
            None
        };
        Ok(Self {
            rows,
            members,
            parts,
        })
    }

    pub(crate) fn attach(&self, element: &mut PickedElement) {
        element.parts.clone_from(&self.parts);
        element.source_rows.clone_from(&self.rows);
        element.source_members.clone_from(&self.members);
    }
}

/// One owned semantic record captured inside a [`PickFrame`].
#[derive(Debug, Clone)]
pub struct PickedElement {
    pub(crate) placement_index: Option<usize>,
    pub(crate) frame_id: FrameId,
    pub(crate) panel: PanelPath,
    pub(crate) layer_slot: Option<LayerSlot>,
    pub(crate) role: ElementRole,
    pub(crate) geometry_kinds: Vec<GeometryKind>,
    pub(crate) declaration: Option<ElementRef>,
    pub(crate) reference: Option<ElementRef>,
    pub(crate) group_key: Option<GroupKey>,
    pub(crate) member_key: Option<MemberKey>,
    pub(crate) source_rows: Option<SourceRows>,
    pub(crate) source_members: Option<crate::data::SourceMembers>,
    pub(crate) data_position: Option<DataPosition>,
    pub(crate) draw_order: usize,
    pub(crate) ink_bounds: Option<Rect>,
    pub(crate) visible_bounds: Option<Rect>,
    pub(crate) parts: Vec<PickedPart>,
}

impl PickedElement {
    pub(crate) fn authored(
        panel_path: &PanelPath,
        decl_ref: ElementRef,
        geometry_kinds: Vec<GeometryKind>,
        source_rows: Option<SourceRows>,
    ) -> Self {
        Self {
            placement_index: None,
            frame_id: crate::elements::FrameId::new(),
            panel: panel_path.clone(),
            layer_slot: decl_ref.layer_slot(),
            role: decl_ref.role(),
            geometry_kinds,
            declaration: Some(decl_ref.clone()),
            reference: Some(decl_ref),
            group_key: None,
            member_key: None,
            source_rows,
            source_members: None,
            data_position: None,
            draw_order: 0,
            ink_bounds: None,
            visible_bounds: None,
            parts: Vec::new(),
        }
    }

    /// Zero-based placement in declaration order across composition steps.
    /// The base and ordinary uncomposed frames have no placement index.
    #[must_use]
    pub const fn placement_index(&self) -> Option<usize> {
        self.placement_index
    }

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

    /// Original group identity, independently of the row or member selected
    /// by the editable reference. Placement can use a subset of this key.
    #[must_use]
    pub fn group_key(&self) -> Option<&GroupKey> {
        self.group_key
            .as_ref()
            .or_else(|| self.member_key.as_ref()?.group_key())
            .or_else(|| match self.reference.as_ref()?.selection()? {
                crate::elements::ElementSelection::Group(key) => Some(key),
                _ => None,
            })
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

    /// Full original relations for a point drawn from a statistical result.
    pub fn source_members(&self) -> Option<&crate::data::SourceMembers> {
        self.source_members.as_ref()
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

#[derive(Debug, Clone)]
enum LayoutHit {
    Guide(GuideHit),
    Cell(Arc<CellHit>),
}

#[derive(Debug, Clone)]
struct PickedLayout {
    placement_index: Option<usize>,
    panel: PanelPath,
    hit: LayoutHit,
}

// One owner namespace for painted ink. Only elements enter the frame's
// element list; keep its per-owner lookup compact even for large scatters.
#[derive(Debug, Clone)]
enum PickOwner<E> {
    Element(E),
    Layout(Box<PickedLayout>),
}

/// One front-to-back hit returned by [`PickFrame::hit_test`].
#[derive(Debug, Clone)]
pub struct Hit {
    owner: PickOwner<PickedElement>,
    css_position: (f64, f64),
}

impl Hit {
    /// Placement of this hit, as in [`PickedElement::placement_index`].
    #[must_use]
    pub const fn placement_index(&self) -> Option<usize> {
        match &self.owner {
            PickOwner::Element(element) => element.placement_index(),
            PickOwner::Layout(layout) => layout.placement_index,
        }
    }

    /// Matched semantic element record from the same frame.
    #[must_use]
    pub const fn element(&self) -> Option<&PickedElement> {
        match &self.owner {
            PickOwner::Element(element) => Some(element),
            PickOwner::Layout(_) => None,
        }
    }

    /// Explanatory guide ink, without an element reference or observation.
    #[must_use]
    pub const fn guide(&self) -> Option<&GuideHit> {
        match self.layout_hit() {
            Some(LayoutHit::Guide(guide)) => Some(guide),
            _ => None,
        }
    }

    /// Painted cell at its actual anchor, independent of its display text.
    #[must_use]
    pub fn cell(&self) -> Option<&CellHit> {
        match self.layout_hit() {
            Some(LayoutHit::Cell(cell)) => Some(cell),
            _ => None,
        }
    }

    const fn layout_hit(&self) -> Option<&LayoutHit> {
        match &self.owner {
            PickOwner::Layout(layout) => Some(&layout.hit),
            PickOwner::Element(_) => None,
        }
    }

    /// Canonical panel path.
    #[must_use]
    pub const fn panel(&self) -> &PanelPath {
        match &self.owner {
            PickOwner::Element(element) => element.panel(),
            PickOwner::Layout(layout) => &layout.panel,
        }
    }

    /// Owning scientific layer slot, if applicable.
    #[must_use]
    pub const fn layer_slot(&self) -> Option<LayerSlot> {
        match self.element() {
            Some(element) => element.layer_slot(),
            None => None,
        }
    }

    /// Original source-row identities associated with this hit, if any.
    #[must_use]
    pub const fn source_rows(&self) -> Option<&SourceRows> {
        match self.element() {
            Some(element) => element.source_rows(),
            None => None,
        }
    }

    /// Original statistical point members retained by this hit, if known.
    pub fn source_members(&self) -> Option<&crate::data::SourceMembers> {
        self.element()?.source_members()
    }

    /// Unique scientific data position associated with this hit, if any.
    #[must_use]
    pub const fn data_position(&self) -> Option<&DataPosition> {
        match self.element() {
            Some(element) => element.data_position(),
            None => None,
        }
    }

    /// Query position in top-down CSS pixels.
    #[must_use]
    pub const fn css_position(&self) -> (f64, f64) {
        self.css_position
    }
}

/// Axis coordinate family for a captured panel projection in [`PickFrame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickAxisKind {
    /// Continuous numeric axis (`f64`).
    Numeric,
    /// Gregorian calendar day axis ([`crate::data::Date`]).
    Date,
    /// Exact UTC instant axis ([`crate::data::Timestamp`]).
    Instant,
    /// Exact signed elapsed duration axis ([`crate::data::Duration`]).
    Duration,
    /// Discrete ordered raw-key category axis ([`crate::data::RawKey`]).
    Categorical,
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
    owners: Vec<PickOwner<PickedElement>>,
    pub(crate) panels: HashMap<PanelPath, PanelPickBucket>,
    pub(crate) scene: Option<PickScene>,
}

/// One panel's latest-trial pick owner IDs (reset cleanly on each fit round).
#[derive(Debug, Default, Clone)]
pub(crate) struct PanelPickBucket {
    pub(crate) primary_owners: Vec<u32>,
    pub(crate) authored_owners: Vec<u32>,
    pub(crate) layer_order: Vec<LayerSlot>,
    context_owners: HashMap<AxisRef, u32>,
}

/// Axis context is measured during feedback, before we know which trial wins.
/// Keep it out of declaration buckets: only the emitted owner from the frozen
/// plan belongs to the final pick scene.
pub(crate) fn axis_context_owner(
    operation: &crate::font::canonical::OperationContext,
    panel: &PanelPath,
    axis: AxisRef,
) -> Result<Option<u32>> {
    let Some(collector) = &operation.pick_collector else {
        return Ok(None);
    };
    let mut collector = collector
        .lock()
        .map_err(|_| Error::Render("axis text pick collector synchronization failed".into()))?;
    if let Some(&id) = collector
        .panels
        .get(panel)
        .and_then(|bucket| bucket.context_owners.get(&axis))
    {
        return Ok(Some(id));
    }
    let id = u32::try_from(collector.owners.len())
        .map_err(|_| Error::Render("axis text pick owner overflow".into()))?;
    collector
        .panels
        .entry(panel.clone())
        .or_default()
        .context_owners
        .insert(axis.clone(), id);
    let frame_id = collector.frame_id();
    collector.owners.push(PickOwner::Element(PickedElement {
        placement_index: None,
        frame_id,
        panel: panel.clone(),
        layer_slot: None,
        role: ElementRole::Text,
        geometry_kinds: vec![GeometryKind::Text],
        declaration: None,
        reference: None,
        group_key: None,
        member_key: None,
        source_rows: None,
        source_members: None,
        data_position: None,
        draw_order: 0,
        ink_bounds: None,
        visible_bounds: None,
        parts: vec![PickedPart {
            kind: GeometryKind::Text,
            member_key: None,
            axis: Some(axis),
            side: None,
            ink_bounds: None,
            visible_bounds: None,
        }],
    }));
    Ok(Some(id))
}

pub(crate) fn draw_axis_text(
    backend: &mut dyn crate::render::backend::Backend,
    owner: Option<u32>,
    slot: crate::text::target::LayoutTextSlot,
    plan: &crate::layout::ResolvedTextPlan,
    placement: crate::render::backend::PlannedTextPlacement,
) -> Result<()> {
    if let Some(id) = owner {
        backend.begin_pick_owner(id);
    }
    let result = backend.draw_layout_text(slot, placement, plan);
    if owner.is_some() {
        backend.end_pick_owner();
    }
    result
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

    pub(crate) fn set_panel_order(&mut self, panel: &PanelPath, layer_order: Vec<LayerSlot>) {
        self.panels.entry(panel.clone()).or_default().layer_order = layer_order;
    }

    pub(crate) fn reset_panel_primary(&mut self, panel: &PanelPath, layer_order: Vec<LayerSlot>) {
        let bucket = self.panels.entry(panel.clone()).or_default();
        bucket.primary_owners.clear();
        bucket.layer_order = layer_order;
    }

    // A floating source uses a private local projection. Its marked owners
    // participate in page picking, but it cannot supply another placement.
    pub(crate) fn finish_placement(&mut self, panel: &PanelPath, saved: Option<PanelPickBucket>) {
        let mut host = saved.unwrap_or_default();
        if let Some(mut bucket) = self.panels.remove(panel) {
            host.authored_owners.append(&mut bucket.primary_owners);
            host.authored_owners.append(&mut bucket.authored_owners);
        }
        self.panels.insert(panel.clone(), host);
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
        self.owners.push(PickOwner::Element(element));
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
        self.owners.push(PickOwner::Element(element));
        self.panels
            .entry(panel.clone())
            .or_default()
            .authored_owners
            .push(id);
        Some(id)
    }

    pub(crate) fn register_guide_owner(&mut self, panel: &PanelPath, hit: GuideHit) -> Result<u32> {
        self.register_layout_owner(panel, LayoutHit::Guide(hit))
    }

    pub(crate) fn register_cell_owner(&mut self, panel: &PanelPath, hit: CellHit) -> Result<u32> {
        self.register_layout_owner(panel, LayoutHit::Cell(Arc::new(hit)))
    }

    fn register_layout_owner(&mut self, panel: &PanelPath, hit: LayoutHit) -> Result<u32> {
        let id = u32::try_from(self.owners.len())
            .map_err(|_| Error::Render("layout pick owner overflow".into()))?;
        crate::layout::fit::reserve_growth(&mut self.owners, 1, "layout pick owners")?;
        self.owners.push(PickOwner::Layout(Box::new(PickedLayout {
            placement_index: None,
            panel: panel.clone(),
            hit,
        })));
        Ok(id)
    }

    pub(crate) fn add_owner_geometry_kind(&mut self, owner_id: u32, kind: GeometryKind) {
        if let Some(PickOwner::Element(el)) = self.owners.get_mut(owner_id as usize) {
            if !el.geometry_kinds.contains(&kind) {
                el.geometry_kinds.push(kind);
            }
        }
    }

    pub(crate) fn merge_owner_source_members(
        &mut self,
        owner_id: u32,
        extra: &crate::data::SourceMembers,
    ) {
        let Some(PickOwner::Element(el)) = self.owners.get_mut(owner_id as usize) else {
            return;
        };
        match &el.source_members {
            None => {
                el.source_members = Some(extra.clone());
            }
            Some(existing) => {
                let same = existing.entries().len() == extra.entries().len()
                    && existing
                        .entries()
                        .iter()
                        .zip(extra.entries())
                        .all(|(a, b)| {
                            a.source() == b.source()
                                && match (a.members(), b.members()) {
                                    (Some(am), Some(bm)) => {
                                        am.len() == bm.len()
                                            && am.iter().zip(bm).all(|(x, y)| {
                                                x.address() == y.address()
                                                    && x.key() == y.key()
                                                    && x.row_id() == y.row_id()
                                            })
                                    }
                                    (None, None) => true,
                                    _ => false,
                                }
                        });
                if !same {
                    if let Ok(Some(merged)) = crate::data::SourceMembers::concatenate(&[
                        Some(existing.clone()),
                        Some(extra.clone()),
                    ]) {
                        el.source_members = Some(merged);
                    }
                }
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
    pub(crate) fn finish(self, output: Output) -> Result<PickFrame> {
        let frame_id = self.frame_id();
        let scene = self.scene.unwrap_or_default();
        let extents = scene.owner_extents()?;
        let mut panel_keys: Vec<_> = self.panels.into_iter().collect();
        panel_keys.sort_by(|a, b| format!("{:?}", a.0).cmp(&format!("{:?}", b.0)));

        // Gather all active owner IDs from latest-trial panel buckets plus any owner actually
        // emitted into the winning frozen replay plan (preserving logical order for unrendered
        // declarations so `visible_bounds: None` items stay inspectable in `elements()`).
        let mut ordered_ids: Vec<u32> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (_panel, bucket) in panel_keys {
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
                            if matches!(self.owners.get(id as usize),
                                Some(PickOwner::Element(e)) if e.layer_slot == Some(*slot))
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

        // Move the winning owners once, including row identities, declarations
        // and part lists. Slot IDs are unique in the ranked paint order.
        let mut captured: Vec<_> = self.owners.into_iter().map(Some).collect();
        let mut elements = Vec::with_capacity(ranked.len());
        let mut owners = HashMap::with_capacity(ranked.len());
        for (_, _, id) in ranked {
            crate::operation::check()?;
            let mut el = match captured.get_mut(id as usize).and_then(Option::take) {
                Some(PickOwner::Element(el)) => el,
                Some(PickOwner::Layout(layout)) => {
                    owners.insert(id, PickOwner::Layout(layout));
                    continue;
                }
                None => continue,
            };
            el.frame_id = frame_id.clone();
            el.draw_order = elements.len();
            if let Some(ext) = extents.get(&id) {
                el.ink_bounds = ext.ink_rect();
                el.visible_bounds = ext.visible_rect();
                if let [part @ PickedPart { axis: Some(_), .. }] = el.parts.as_mut_slice() {
                    part.ink_bounds = el.ink_bounds;
                    part.visible_bounds = el.visible_bounds;
                }
            } else {
                el.ink_bounds = None;
                el.visible_bounds = None;
            }
            let el_idx = elements.len();
            elements.push(el);
            owners.insert(id, PickOwner::Element(el_idx));
        }

        Ok(PickFrame {
            frame_id,
            output,
            elements,
            owners,
            scene,
        })
    }
}

/// Same-frame frozen output paired with exact binary64 visible geometry scene and projections (`02`).
#[derive(Debug, Clone)]
pub struct PickFrame {
    frame_id: FrameId,
    output: Output,
    elements: Vec<PickedElement>,
    owners: HashMap<u32, PickOwner<usize>>,
    scene: PickScene,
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
    /// elements, guides and cells whose actual frozen painted ink contributes visibly at `point`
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
        let owner_ids = self.scene.hit_owners(point, radius)?;
        let mut hits = Vec::with_capacity(owner_ids.len());
        for owner_id in owner_ids {
            let owner = match self.owners.get(&owner_id) {
                Some(PickOwner::Element(idx)) => PickOwner::Element(self.elements[*idx].clone()),
                Some(PickOwner::Layout(layout)) => PickOwner::Layout(layout.clone()),
                None => continue,
            };
            hits.push(Hit {
                owner,
                css_position: point,
            });
        }
        Ok(hits)
    }

    fn resolve_projection(&self, panel: Option<&PanelPath>) -> Result<&CapturedPanelProjection> {
        // Fitting can try several root heights. Use the projection and height
        // captured together on the winning output, including insets and regions.
        let projections = self
            .output
            .scene()
            .drawn_registry()
            .map_or(&[][..], |r| r.panels());
        let Some(target) = panel else {
            return if projections.len() == 1 {
                Ok(&projections[0])
            } else if projections.is_empty() {
                Err(Error::Data("this frame has no projected data panel".into()))
            } else {
                Err(Error::Data(
                    "multiple panels in frame; specify panel explicitly".into(),
                ))
            };
        };
        if let Some(record) = projections.iter().find(|p| &p.panel == target) {
            return Ok(record);
        }
        let resolved = self.output.layout_report()?.canonical_panel(target)?;
        projections
            .iter()
            .find(|p| p.panel == resolved)
            .ok_or_else(|| {
                Error::Data(format!("no prepared projection for panel {target:?}").into())
            })
    }

    /// Return the actual coordinate kinds `[x_kind, y_kind]` for `panel` (or the unique panel).
    pub fn axis_kinds(&self, panel: Option<&PanelPath>) -> Result<[PickAxisKind; 2]> {
        let rec = self.resolve_projection(panel)?;
        Ok(std::array::from_fn(|side| {
            if let Some(temp) = &rec.metadata.temporal[side] {
                match temp.kind {
                    crate::coordinates::time::TemporalKind::Date => PickAxisKind::Date,
                    crate::coordinates::time::TemporalKind::Instant => PickAxisKind::Instant,
                    crate::coordinates::time::TemporalKind::Duration => PickAxisKind::Duration,
                }
            } else if rec.metadata.categories[side].is_some() {
                PickAxisKind::Categorical
            } else {
                PickAxisKind::Numeric
            }
        }))
    }

    /// Project a typed 2D scientific coordinate (e.g. `(f64, f64)`, `(Timestamp, f64)`,
    /// `(RawKey, f64)`, or [`DataPosition`]) to top-down CSS pixels in the unique panel.
    pub fn project(
        &self,
        point: impl crate::coordinates::IntoDataPosition,
    ) -> Result<Option<(f64, f64)>> {
        self.project_with(None, &point.into_data_position()?)
    }

    /// Project a typed 2D scientific coordinate to top-down CSS pixels in `panel`.
    pub fn project_in(
        &self,
        panel: &PanelPath,
        point: impl crate::coordinates::IntoDataPosition,
    ) -> Result<Option<(f64, f64)>> {
        self.project_with(Some(panel), &point.into_data_position()?)
    }

    fn unproject_side_coord(
        rec: &CapturedPanelProjection,
        side: usize,
        display: f64,
    ) -> Result<Option<crate::coordinates::DataCoordinate>> {
        use crate::coordinates::time::TemporalKind;
        use crate::coordinates::DataCoordinate;
        if !display.is_finite() {
            return Ok(None);
        }
        if let Some(temp) = &rec.metadata.temporal[side] {
            let Some(mut raw) = temp.display_to_nearest_exact(display) else {
                return Ok(None);
            };
            if let Ok((lo_d, hi_d)) = temp.display_extent() {
                let eps = (hi_d - lo_d).abs().max(1.0) * 1e-12;
                if display >= lo_d - eps && display <= hi_d + eps {
                    raw = raw.clamp(temp.lower, temp.upper);
                }
            }
            let coord = match temp.kind {
                TemporalKind::Date => {
                    let days = i64::try_from(raw)
                        .map_err(|_| Error::Data("unprojected date overflows range".into()))?;
                    DataCoordinate::date(crate::data::Date::from_days_since_epoch(days)?)
                }
                TemporalKind::Instant => {
                    DataCoordinate::instant(crate::data::Timestamp::from_unix_ns(raw)?)
                }
                TemporalKind::Duration => {
                    DataCoordinate::duration(crate::data::Duration::from_nanos(raw))
                }
            };
            return Ok(Some(coord));
        }
        if let Some(cats) = &rec.metadata.categories[side] {
            if cats.positions.is_empty() {
                return Ok(None);
            }
            // Pick nearest category slot center within half-band width (supports non-uniform tracks).
            let mut best: Option<(usize, f64)> = None;
            for (idx, (_, pos)) in cats.positions.iter().enumerate() {
                let dist = (display - *pos).abs();
                if best.is_none_or(|(_, bd)| dist < bd) {
                    best = Some((idx, dist));
                }
            }
            let Some((idx, dist)) = best else {
                return Ok(None);
            };
            let mut half_band = 0.5_f64;
            if cats.positions.len() > 1 {
                let center = cats.positions[idx].1;
                let nearest_neighbor = cats
                    .positions
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != idx)
                    .map(|(_, (_, p))| (p - center).abs())
                    .fold(f64::INFINITY, f64::min);
                if nearest_neighbor.is_finite() && nearest_neighbor > 0.0 {
                    half_band = (nearest_neighbor * 0.5).max(0.5);
                }
            }
            if dist <= half_band + 1e-9 {
                return Ok(Some(DataCoordinate::key(cats.positions[idx].0.clone())));
            }
            return Ok(None);
        }
        let unit = rec
            .metadata
            .measurement(&[AxisRef::X, AxisRef::Y][side])
            .map(|measurement| measurement.effective.clone());
        Ok(Some(DataCoordinate::numeric(
            crate::coordinates::NumericCoordinate(display, unit),
        )?))
    }

    fn project_with(
        &self,
        panel: Option<&PanelPath>,
        point: &DataPosition,
    ) -> Result<Option<(f64, f64)>> {
        let rec = self.resolve_projection(panel)?;
        let Some(dx) = rec.metadata.resolve_side(0, point.get_x(), "x-axis")? else {
            return Ok(None);
        };
        let Some(dy) = rec.metadata.resolve_side(1, point.get_y(), "y-axis")? else {
            return Ok(None);
        };
        if !dx.is_finite() || !dy.is_finite() {
            return Err(Error::Data("project point must be finite".into()));
        }
        let (x, y) = self.base_origin();
        Ok(rec
            .projection
            .project_checked(dx, dy)
            .map(|(px, py_up)| (px + x, (rec.root_size.1 - py_up) + y)))
    }

    /// Invert a top-down CSS pixel position back to typed scientific data space
    /// (`Inverse2D<DataPosition>`) in the unique panel.
    pub fn unproject(&self, css: (f64, f64)) -> Result<Inverse2D<DataPosition>> {
        self.unproject_with(None, css)
    }

    /// Invert a top-down CSS pixel position back to typed scientific data space
    /// (`Inverse2D<DataPosition>`) in `panel`.
    pub fn unproject_in(
        &self,
        panel: &PanelPath,
        css: (f64, f64),
    ) -> Result<Inverse2D<DataPosition>> {
        self.unproject_with(Some(panel), css)
    }

    fn base_origin(&self) -> (f64, f64) {
        self.output
            .scene()
            .composition()
            .map_or((0., 0.), crate::composition::FrozenComposition::origin)
    }

    fn unproject_with(
        &self,
        panel: Option<&PanelPath>,
        css: (f64, f64),
    ) -> Result<Inverse2D<DataPosition>> {
        if !css.0.is_finite() || !css.1.is_finite() {
            return Err(Error::Data("unproject point must be finite".into()));
        }
        let rec = self.resolve_projection(panel)?;
        let (x, y) = self.base_origin();
        let raw = rec
            .projection
            .unproject_2d(css.0 - x, rec.root_size.1 - (css.1 - y))?;
        let convert = |xy: [f64; 2]| -> Result<Option<DataPosition>> {
            let Some(cx) = Self::unproject_side_coord(rec, 0, xy[0])? else {
                return Ok(None);
            };
            let Some(cy) = Self::unproject_side_coord(rec, 1, xy[1])? else {
                return Ok(None);
            };
            Ok(Some(DataPosition::new(cx, cy)))
        };
        match raw {
            Inverse2D::Unique(xy) => Ok(convert(xy)?.map_or(Inverse2D::None, Inverse2D::Unique)),
            Inverse2D::Multiple(pts) => {
                let mut out = Vec::with_capacity(pts.len());
                for xy in pts {
                    if let Some(pos) = convert(xy)? {
                        out.push(pos);
                    }
                }
                Ok(Inverse2D::many_positions(out))
            }
            Inverse2D::Continuous => Ok(Inverse2D::Continuous),
            Inverse2D::None => Ok(Inverse2D::None),
            Inverse2D::Unsupported => Ok(Inverse2D::Unsupported),
        }
    }
}
