#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::many_single_char_names,
    clippy::struct_excessive_bools,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::needless_pass_by_value,
    clippy::unused_self,
    clippy::single_match_else,
    reason = "central primary scientific mark override, picking, and frozen extraction adapter"
)]
//! Unified runtime consumer for primary scientific role/member `element_overrides`,
//! `render_for_picking()` hit-shape capture, and `Output::drawn_element()` vector
//! extraction across all 25 published scientific plot families (`02`).
//!
//! Invariant: when a primary mark has no active `LocalEditRecord` override (and
//! `primary_visible` is `true`), `PrimaryOverrideBackend` forwards the exact
//! unmodified canonical `Backend` call so unedited and cleared (`None`) plots
//! stay byte-for-byte identical.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::builder::PlotDescription;
use crate::coordinates::{DataClip, DataPosition};
use crate::data::{DomainSlot, GroupKey, InstanceId, SourceRows};
use crate::elements::drawn::{DrawnCollector, DrawnEntry};
use crate::elements::drawn_store::{
    CompactScatterBatch, IndexedDrawnOps, MemberSpan, PaletteInterner, ScatterPointMeta, ScopeTable,
};
use crate::elements::model::{
    ElementRole, ElementSelection, ElementSide, GeometryKind, LocalEditRecord, MemberKey,
    OverrideKey,
};
use crate::elements::path::Path2D;
use crate::elements::picking::{FrameId, PickClip, PickCollector, PickHitShape, PickedElement};
use crate::elements::{ElementRef, LayerSlot};
use crate::layout::{PanelPath, PixelRect, Projection, Rect, ResolvedTextPlan};
use crate::orchestrator::elements_draw::DrawOp;
use crate::render::backend::{
    Backend, BracketStyle, FillStyle, GradientStop, LayerRole, LineStyle, PlacedText,
    PlannedSignificanceCall, PlannedTextPlacement, Point2D, PointStyle, SignificanceBracket,
    SurfaceRole, TextStyle,
};
use crate::render::coordinates::{CanonicalBox, CanonicalPoint, CanonicalRoundedBox};
use crate::render::primitives::{
    CanonicalFillStyle, CanonicalGradientFill, CanonicalLineStyle, CanonicalPlannedBracket,
    CanonicalPlannedText, CanonicalScatter,
};
use crate::render::vector::{
    CanonicalInlineImage, CanonicalSvgPaint, CanonicalSvgStroke, CanonicalVectorPath,
};
use crate::scales::ColorChannel;
use crate::style::{
    BlendMode, FillRule, Isolation, LineCap, LineJoin, LinePattern, Paint, PathEffect, PointShape,
    Stroke, StyleOverride,
};
use crate::{Color, Result};

/// Semantic tag pushed onto a [`Backend`] around each primary scientific mark primitive.
#[derive(Debug, Clone)]
pub(crate) struct PrimaryMarkTag {
    pub(crate) role: ElementRole,
    pub(crate) side: Option<ElementSide>,
    pub(crate) row_slot: Option<usize>,
    pub(crate) row_id: Option<usize>,
    pub(crate) group_key: Option<GroupKey>,
    pub(crate) member_key: Option<MemberKey>,
    pub(crate) data_pos: Option<DataPosition>,
    /// Override panel path for composite sub-panels (`Marginal` / `Matrix`).
    pub(crate) panel_override: Option<PanelPath>,
    /// Non-primary auxiliary identity (e.g. legacy `PointLayer` / `BarPointLayer`).
    /// When `Some`, `primary_visible == false` does NOT hide this primitive.
    pub(crate) auxiliary_layer: Option<(LayerSlot, InstanceId)>,
    /// True for non-data chrome drawn inline by self-managed payloads (colorbars, frames, axes, legends).
    pub(crate) is_chrome: bool,
}

impl PrimaryMarkTag {
    #[must_use]
    pub(crate) const fn role(role: ElementRole) -> Self {
        Self {
            role,
            side: None,
            row_slot: None,
            row_id: None,
            group_key: None,
            member_key: None,
            data_pos: None,
            panel_override: None,
            auxiliary_layer: None,
            is_chrome: false,
        }
    }

    #[must_use]
    pub(crate) const fn with_side(mut self, side: ElementSide) -> Self {
        self.side = Some(side);
        self
    }

    #[must_use]
    pub(crate) const fn with_row(mut self, row_slot: usize, row_id: Option<usize>) -> Self {
        self.row_slot = Some(row_slot);
        self.row_id = row_id;
        self
    }

    #[must_use]
    pub(crate) fn with_group(mut self, group_key: Option<GroupKey>) -> Self {
        self.group_key = group_key;
        self
    }

    #[must_use]
    pub(crate) fn with_member(mut self, member_key: MemberKey) -> Self {
        self.member_key = Some(member_key);
        self
    }

    #[must_use]
    #[allow(
        dead_code,
        reason = "used by composite families carrying sub-panel paths"
    )]
    pub(crate) fn with_panel(mut self, panel: PanelPath) -> Self {
        self.panel_override = Some(panel);
        self
    }

    #[must_use]
    pub(crate) fn auxiliary(slot: LayerSlot, id: InstanceId, role: ElementRole) -> Self {
        Self {
            role,
            side: None,
            row_slot: None,
            row_id: None,
            group_key: None,
            member_key: None,
            data_pos: None,
            panel_override: None,
            auxiliary_layer: Some((slot, id)),
            is_chrome: false,
        }
    }

    #[must_use]
    pub(crate) const fn chrome() -> Self {
        Self {
            role: ElementRole::Layer,
            side: None,
            row_slot: None,
            row_id: None,
            group_key: None,
            member_key: None,
            data_pos: None,
            panel_override: None,
            auxiliary_layer: None,
            is_chrome: true,
        }
    }
}

/// Execute `f` with `tag` active on `backend`, guaranteeing pop on error.
pub(crate) fn with_mark_tag<T>(
    backend: &mut dyn Backend,
    tag: &PrimaryMarkTag,
    f: impl FnOnce(&mut dyn Backend) -> Result<T>,
) -> Result<T> {
    backend.begin_mark_tag(tag);
    let out = f(backend);
    backend.end_mark_tag();
    out
}

/// Resolve an explicit `bar_width` override on `ElementRole::Bar`, if set.
#[must_use]
pub(crate) fn resolve_bar_width_override(desc: &PlotDescription) -> Option<f64> {
    crate::elements::ops::resolve_primary_mark_override(
        desc,
        None,
        ElementRole::Bar,
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .bar_width
}

/// Resolve an explicit `body_width` override on `BoxBody` or `ViolinBody`, if set.
#[must_use]
pub(crate) fn resolve_body_width_override(
    desc: &PlotDescription,
    role: ElementRole,
) -> Option<f64> {
    crate::elements::ops::resolve_primary_mark_override(
        desc, None, role, None, None, None, None, None, None,
    )
    .body_width
}

/// Resolve visibility override for a legacy `PointLayer` or `BarPointLayer`.
#[must_use]
pub(crate) fn resolve_aux_layer_visible(desc: &PlotDescription, identity: &InstanceId) -> bool {
    desc.payload
        .element_overrides
        .get(&OverrideKey {
            instance: identity.clone(),
            occurrence: None,
            selection: None,
        })
        .and_then(|r| r.visible)
        .unwrap_or(true)
}

/// Apply a local text override record (`text_style`, `text_color`, `text_alpha`,
/// `font_size`, `family`, `weight`, `line_height`) to a `TextTheme`.
#[must_use]
#[allow(
    dead_code,
    reason = "shared helper for primary text role shaping overrides"
)]
pub(crate) fn apply_text_theme_override(
    base: &crate::theme::TextTheme,
    rec: &LocalEditRecord,
) -> crate::theme::TextTheme {
    let mut out = rec.text_style.clone().unwrap_or_else(|| base.clone());
    if let Some(c) = rec.text_color.as_ref().and_then(ColorChannel::fixed_color) {
        out.paint = c;
    }
    if let Some(a) = rec
        .text_alpha
        .as_ref()
        .and_then(crate::alpha::AlphaEncoding::get_fixed)
    {
        out.paint = out.paint.with_alpha(a);
    }
    if let Some(fs) = rec.font_size {
        out.font_size = fs;
    }
    if let Some(fam) = &rec.family {
        out.stack = fam.clone();
    }
    if let Some(w) = rec.weight {
        out.weight = w;
    }
    if let Some(lh) = rec.line_height {
        out.line_height_multiplier = lh;
    }
    out
}

/// Resolve per-role local override directly at preparation time (declaration level).
#[must_use]
pub(crate) fn resolve_primary_role_override(
    desc: &PlotDescription,
    role: ElementRole,
    side: Option<ElementSide>,
    facet_panel: Option<&PanelPath>,
) -> LocalEditRecord {
    crate::elements::ops::resolve_primary_mark_override(
        desc,
        None,
        role,
        side,
        None,
        None,
        None,
        None,
        facet_panel,
    )
}

/// Operation-scoped metadata retained on `PlotRenderResult` so `draw_body` can apply
/// primary overrides, capture `PickFrame` shapes, and populate `DrawnRegistry`.
#[derive(Clone)]
pub(crate) struct PrimaryRenderContext {
    pub(crate) root_id: InstanceId,
    pub(crate) placement_id: InstanceId,
    pub(crate) declaring_panel: PanelPath,
    pub(crate) panel_path: PanelPath,
    pub(crate) is_facet_panel: bool,
    pub(crate) root_size: (f64, f64),
    pub(crate) projection: Projection,
    pub(crate) pick_collector: Option<Arc<Mutex<PickCollector>>>,
    pub(crate) drawn_collector: Arc<Mutex<DrawnCollector>>,
}

impl std::fmt::Debug for PrimaryRenderContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrimaryRenderContext")
            .field("panel_path", &self.panel_path)
            .field("root_size", &self.root_size)
            .finish_non_exhaustive()
    }
}

/// Compact per-declaration slice references into `PrimaryOverrideBackend`'s shared arena.
#[derive(Default)]
struct ChildCapture {
    op_ranges: Vec<std::ops::Range<u32>>,
    scatter_batches: Vec<CompactScatterBatch>,
    member_spans: Vec<MemberSpan>,
    hidden_members: Vec<ElementSelection>,
}

impl ChildCapture {
    fn push_op_index(&mut self, idx: u32) {
        if let Some(last) = self.op_ranges.last_mut() {
            if last.end == idx {
                last.end = idx + 1;
                return;
            }
        }
        self.op_ranges.push(idx..(idx + 1));
    }

    fn push_member_index(
        &mut self,
        idx: u32,
        tag: &PrimaryMarkTag,
        groups: &mut PaletteInterner<GroupKey>,
        members: &mut PaletteInterner<MemberKey>,
    ) {
        let row_slot = tag.row_slot.and_then(|s| u32::try_from(s).ok());
        let row_id = tag.row_id;
        let group_id = tag.group_key.as_ref().and_then(|g| groups.intern(g).ok());
        let member_id = tag.member_key.as_ref().and_then(|m| members.intern(m).ok());
        if row_slot.is_none() && row_id.is_none() && group_id.is_none() && member_id.is_none() {
            return;
        }
        if let Some(last) = self.member_spans.last_mut() {
            if last.end == idx
                && last.row_slot == row_slot
                && last.row_id == row_id
                && last.group_id == group_id
                && last.member_id == member_id
            {
                last.end = idx + 1;
                return;
            }
        }
        self.member_spans.push(MemberSpan {
            start: idx,
            end: idx + 1,
            row_slot,
            row_id,
            group_id,
            member_id,
        });
    }

    fn push_hidden(&mut self, tag: &PrimaryMarkTag) {
        if let Some(s) = tag.row_slot {
            self.hidden_members.push(ElementSelection::RowSlot(s));
        }
        if let Some(id) = tag.row_id {
            self.hidden_members.push(ElementSelection::RowId(id));
        }
        if let Some(g) = &tag.group_key {
            self.hidden_members.push(ElementSelection::Group(g.clone()));
        }
        if let Some(m) = &tag.member_key {
            self.hidden_members
                .push(ElementSelection::Member(m.clone()));
        }
    }

    fn is_empty(&self) -> bool {
        self.op_ranges.is_empty()
            && self.scatter_batches.is_empty()
            && self.hidden_members.is_empty()
    }
}

/// Wrapping [`Backend`] used during `PlotRenderResult::draw_body`.
pub(crate) struct PrimaryOverrideBackend<'a> {
    inner: &'a mut dyn Backend,
    source: &'a PlotDescription,
    ctx: &'a PrimaryRenderContext,
    has_overrides: bool,
    primary_visible: bool,
    /// Scatter already registers detailed per-row picks inside `plots/scatter.rs`.
    capture_picks: bool,
    tag_stack: Vec<PrimaryMarkTag>,
    clip_stack: Vec<PixelRect>,
    scope_table: ScopeTable,
    ops: Vec<DrawOp>,
    op_scopes: Vec<Option<u32>>,
    group_interner: PaletteInterner<GroupKey>,
    member_interner: PaletteInterner<MemberKey>,
    primary_root_capture: ChildCapture,
    child_captures: HashMap<(ElementRole, Option<ElementSide>, PanelPath), ChildCapture>,
    aux_captures: HashMap<(LayerSlot, InstanceId), ChildCapture>,
    pending_picks: Vec<(PanelPath, PickedElement, Vec<PickHitShape>)>,
    domain_clip_d: Option<String>,
    paint_batch_depth: usize,
    pass_counter: usize,
    /// Active primary root clip/composite wrappers for `PrimaryRoot`-level `opacity`/`blend`/`clip`.
    root_composite_open: bool,
    root_clip_open: bool,
}

impl<'a> PrimaryOverrideBackend<'a> {
    pub(crate) fn new(
        inner: &'a mut dyn Backend,
        source: &'a PlotDescription,
        ctx: &'a PrimaryRenderContext,
    ) -> Self {
        let has_overrides = crate::elements::ops::has_any_primary_overrides(source)
            || !source.payload.element_overrides.is_empty();
        let primary_visible = source.primary_visible_spec();
        let capture_picks =
            ctx.pick_collector.is_some() && source.kind != crate::spec::PlotKind::Scatter;
        Self {
            inner,
            source,
            ctx,
            has_overrides,
            primary_visible,
            capture_picks,
            tag_stack: Vec::new(),
            clip_stack: Vec::new(),
            scope_table: ScopeTable::default(),
            ops: Vec::new(),
            op_scopes: Vec::new(),
            group_interner: PaletteInterner::default(),
            member_interner: PaletteInterner::default(),
            primary_root_capture: ChildCapture::default(),
            child_captures: HashMap::new(),
            aux_captures: HashMap::new(),
            pending_picks: Vec::new(),
            domain_clip_d: None,
            paint_batch_depth: 0,
            pass_counter: 0,
            root_composite_open: false,
            root_clip_open: false,
        }
    }

    pub(crate) fn with_domain_clip(mut self, svg_d: Option<&str>) -> Self {
        self.domain_clip_d = svg_d.map(str::to_owned);
        self
    }

    pub(crate) fn begin_primary_root_effects(&mut self) -> Result<()> {
        if !self.has_overrides {
            return Ok(());
        }
        let rec = self.primary_root_record();
        if let Some(clip) = &rec.clip {
            if let Some((svg_d, rule)) = self.clip_to_svg_path(clip) {
                self.inner.begin_path_clip(&svg_d, rule)?;
                self.scope_table.push_path_clip(&svg_d, rule);
                self.root_clip_open = true;
            }
        }
        let needs_group = rec.opacity.is_some()
            || rec.blend.is_some_and(|b| b != BlendMode::Normal)
            || rec.isolation == Some(Isolation::Isolate);
        if needs_group {
            let opacity = rec.opacity.unwrap_or(1.0);
            let blend = rec.blend.unwrap_or(BlendMode::Normal);
            let isolation = rec.isolation.unwrap_or(Isolation::Auto);
            self.inner
                .begin_composite_group(opacity, blend, isolation)?;
            self.scope_table.push_group(opacity, blend, isolation);
            self.root_composite_open = true;
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<()> {
        if self.root_composite_open {
            self.scope_table.pop();
            self.inner.end_composite_group()?;
            self.root_composite_open = false;
        }
        if self.root_clip_open {
            self.scope_table.pop();
            self.inner.end_clip()?;
            self.root_clip_open = false;
        }
        let obs_rev = self
            .source
            .payload
            .domain_revisions
            .get(&DomainSlot::Observations)
            .cloned()
            .unwrap_or_else(|| self.ctx.placement_id.clone());
        let root_h = self.ctx.root_size.1;
        let scopes = self.scope_table.into_arc();
        let ops: Arc<[DrawOp]> = self.ops.into();
        let op_scopes: Arc<[Option<u32>]> = self.op_scopes.into();
        let group_palette = self.group_interner.into_arc();
        let member_palette = self.member_interner.into_arc();
        let build_indexed =
            |cap: ChildCapture| -> (Arc<IndexedDrawnOps>, Option<Arc<[ElementSelection]>>) {
                let hidden = (!cap.hidden_members.is_empty()).then(|| cap.hidden_members.into());
                let idx = Arc::new(IndexedDrawnOps::new(
                    Arc::clone(&scopes),
                    None,
                    Arc::clone(&ops),
                    Arc::clone(&op_scopes),
                    cap.op_ranges.into_boxed_slice(),
                    cap.scatter_batches.into_boxed_slice(),
                    cap.member_spans.into_boxed_slice(),
                    Arc::clone(&group_palette),
                    Arc::clone(&member_palette),
                    root_h,
                ));
                (idx, hidden)
            };

        if let Ok(mut guard) = self.ctx.drawn_collector.lock() {
            guard.reset_panel_primary(&self.ctx.panel_path);
            if !self.primary_root_capture.is_empty() {
                let root_ref = ElementRef::layer(
                    &self.ctx.root_id,
                    &self.ctx.placement_id,
                    &self.ctx.placement_id,
                    LayerSlot::Primary,
                    &self.ctx.panel_path,
                    &self.ctx.declaring_panel,
                )
                .with_domain_revision(Some(obs_rev.clone()));
                let (indexed, hidden) = build_indexed(self.primary_root_capture);
                if !indexed.is_unpopulated() || hidden.is_some() {
                    guard.push(DrawnEntry::indexed(
                        root_ref,
                        None,
                        self.ctx.panel_path.clone(),
                        None,
                        Vec::new(),
                        indexed,
                        root_h,
                        None,
                        hidden,
                    ));
                }
            }
            for ((role, side, panel), cap) in self.child_captures {
                if cap.is_empty() {
                    continue;
                }
                let Some(cid) = self.source.payload.primary_child_ids.get(role, side, 0) else {
                    continue;
                };
                let child_ref = ElementRef::child(
                    &self.ctx.root_id,
                    &self.ctx.placement_id,
                    &self.ctx.placement_id,
                    cid,
                    LayerSlot::Primary,
                    role,
                    side,
                    &panel,
                    &self.ctx.declaring_panel,
                    Some(obs_rev.clone()),
                );
                let (indexed, hidden) = build_indexed(cap);
                guard.push(DrawnEntry::indexed(
                    child_ref,
                    None,
                    panel,
                    None,
                    Vec::new(),
                    indexed,
                    root_h,
                    None,
                    hidden,
                ));
            }
            for ((slot, id), cap) in self.aux_captures {
                if cap.is_empty() {
                    continue;
                }
                let aux_ref = ElementRef::layer(
                    &self.ctx.root_id,
                    &self.ctx.placement_id,
                    &id,
                    slot,
                    &self.ctx.panel_path,
                    &self.ctx.declaring_panel,
                )
                .with_domain_revision(Some(id.clone()));
                let (indexed, hidden) = build_indexed(cap);
                guard.push(DrawnEntry::indexed(
                    aux_ref,
                    None,
                    self.ctx.panel_path.clone(),
                    None,
                    Vec::new(),
                    indexed,
                    root_h,
                    None,
                    hidden,
                ));
            }
        }

        if self.capture_picks {
            if let Some(pick_arc) = &self.ctx.pick_collector {
                if let Ok(mut guard) = pick_arc.lock() {
                    guard.reset_panel_primary(
                        &self.ctx.panel_path,
                        self.ctx.projection.clone(),
                        root_h,
                        self.source.layer_draw_order_spec().to_vec(),
                    );
                    for (panel, el, shapes) in self.pending_picks {
                        guard.push_primary(&panel, el, shapes);
                    }
                }
            }
        }
        Ok(())
    }

    fn primary_root_record(&self) -> LocalEditRecord {
        let mut rec = LocalEditRecord::default();
        let map = &self.source.payload.element_overrides;
        if let Some(r) = map.get(&OverrideKey {
            instance: self.ctx.placement_id.clone(),
            occurrence: None,
            selection: None,
        }) {
            rec.merge_from(r);
        }
        if self.ctx.placement_id != self.source.identity {
            if let Some(r) = map.get(&OverrideKey {
                instance: self.source.identity.clone(),
                occurrence: None,
                selection: None,
            }) {
                rec.merge_from(r);
            }
        }
        if self.ctx.is_facet_panel {
            if let Some(r) = map.get(&OverrideKey {
                instance: self.ctx.placement_id.clone(),
                occurrence: Some(self.ctx.panel_path.clone()),
                selection: None,
            }) {
                rec.merge_from(r);
            }
        }
        rec
    }

    fn current_tag(&self) -> Option<&PrimaryMarkTag> {
        self.tag_stack.last()
    }

    fn is_suppressed_by_visibility(&self) -> bool {
        if let Some(tag) = self.current_tag() {
            if tag.is_chrome {
                return false;
            }
            if let Some((_, id)) = &tag.auxiliary_layer {
                return !resolve_aux_layer_visible(self.source, id);
            }
        }
        !self.primary_visible
    }

    fn resolve_override(&self) -> Option<LocalEditRecord> {
        if !self.has_overrides {
            return None;
        }
        let tag = self.current_tag()?;
        if tag.is_chrome {
            return None;
        }
        if let Some((_, id)) = &tag.auxiliary_layer {
            let mut rec = LocalEditRecord::default();
            let map = &self.source.payload.element_overrides;
            if let Some(r) = map.get(&OverrideKey {
                instance: id.clone(),
                occurrence: None,
                selection: None,
            }) {
                rec.merge_from(r);
            }
            if let Some(gk) = &tag.group_key {
                if let Some(r) = map.get(&OverrideKey {
                    instance: id.clone(),
                    occurrence: None,
                    selection: Some(crate::elements::ElementSelection::Group(gk.clone())),
                }) {
                    rec.merge_from(r);
                }
            }
            if let Some(slot) = tag.row_slot {
                if let Some(r) = map.get(&OverrideKey {
                    instance: id.clone(),
                    occurrence: None,
                    selection: Some(crate::elements::ElementSelection::RowSlot(slot)),
                }) {
                    rec.merge_from(r);
                }
            }
            return (!rec.is_empty()).then_some(rec);
        }
        let facet_panel = self.ctx.is_facet_panel.then_some(&self.ctx.panel_path);
        let mut rec = crate::elements::ops::resolve_primary_mark_override(
            self.source,
            Some(&self.ctx.placement_id),
            tag.role,
            tag.side,
            tag.row_slot,
            tag.row_id,
            tag.group_key.as_ref(),
            tag.member_key.as_ref(),
            facet_panel,
        );
        // `plots/scatter.rs` resolves and applies observation-level visual properties itself
        // during measurement; strip those fields here so declaration-level overrides are not
        // double-applied (e.g. squaring `opacity` or overwriting per-row `point_color`).
        if self.source.kind == crate::spec::PlotKind::Scatter
            && tag.role == ElementRole::Point
            && tag.auxiliary_layer.is_none()
        {
            rec.visible = None;
            rec.point_color = None;
            rec.point_size = None;
            rec.point_alpha = None;
            rec.point_shape = None;
            rec.point_outline = StyleOverride::Inherited;
            rec.edge_color = None;
            rec.edge_width = None;
            rec.path_effects = None;
            rec.opacity = None;
        }
        (!rec.is_empty()).then_some(rec)
    }

    fn y_css(&self, y_up: f64) -> f64 {
        self.ctx.root_size.1 - y_up
    }

    fn current_pick_clips(&self) -> Vec<PickClip> {
        let h = self.ctx.root_size.1;
        self.clip_stack
            .iter()
            .filter_map(|r| {
                let top = h - r.y1;
                let w = (r.x1 - r.x0).max(0.0);
                let bh = (r.y1 - r.y0).max(0.0);
                Rect::new(r.x0, top, w, bh).ok().map(PickClip::Rect)
            })
            .collect()
    }

    fn record_drawn_op(&mut self, op: DrawOp) {
        let Some(tag) = self.tag_stack.last().cloned() else {
            return;
        };
        if tag.is_chrome {
            return;
        }
        let Ok(idx) = u32::try_from(self.ops.len()) else {
            return;
        };
        let scope = self.scope_table.current();
        self.ops.push(op);
        self.op_scopes.push(scope);
        if let Some((slot, id)) = tag.auxiliary_layer.clone() {
            let cap = self.aux_captures.entry((slot, id)).or_default();
            cap.push_op_index(idx);
            cap.push_member_index(
                idx,
                &tag,
                &mut self.group_interner,
                &mut self.member_interner,
            );
            return;
        }
        let panel = tag
            .panel_override
            .clone()
            .unwrap_or_else(|| self.ctx.panel_path.clone());
        self.primary_root_capture.push_op_index(idx);
        let cap = self
            .child_captures
            .entry((tag.role, tag.side, panel))
            .or_default();
        cap.push_op_index(idx);
        cap.push_member_index(
            idx,
            &tag,
            &mut self.group_interner,
            &mut self.member_interner,
        );
    }

    fn record_hidden_tag(&mut self) {
        let Some(tag) = self.tag_stack.last().cloned() else {
            return;
        };
        if tag.is_chrome {
            return;
        }
        if let Some((slot, id)) = tag.auxiliary_layer.clone() {
            self.aux_captures
                .entry((slot, id))
                .or_default()
                .push_hidden(&tag);
            return;
        }
        let panel = tag
            .panel_override
            .clone()
            .unwrap_or_else(|| self.ctx.panel_path.clone());
        self.child_captures
            .entry((tag.role, tag.side, panel))
            .or_default()
            .push_hidden(&tag);
    }

    fn record_scatter_batch(&mut self, batch: CompactScatterBatch) {
        let Some(tag) = self.tag_stack.last().cloned() else {
            return;
        };
        if tag.is_chrome || batch.points.is_empty() {
            return;
        }
        if let Some((slot, id)) = tag.auxiliary_layer {
            self.aux_captures
                .entry((slot, id))
                .or_default()
                .scatter_batches
                .push(batch);
            return;
        }
        let panel = tag
            .panel_override
            .unwrap_or_else(|| self.ctx.panel_path.clone());
        self.primary_root_capture
            .scatter_batches
            .push(batch.clone());
        self.child_captures
            .entry((tag.role, tag.side, panel))
            .or_default()
            .scatter_batches
            .push(batch);
    }

    fn record_pick_shape(
        &mut self,
        path: Path2D,
        filled: bool,
        fill_rule: FillRule,
        stroke_width: Option<f64>,
        geom_kind: GeometryKind,
    ) {
        if !self.capture_picks {
            return;
        }
        let Some(tag) = self.tag_stack.last().cloned() else {
            return;
        };
        if tag.is_chrome {
            return;
        }
        let clips = self.current_pick_clips();
        let pass_order = self.pass_counter;
        self.pass_counter += 1;
        let shape = PickHitShape {
            element_index: 0,
            pass_order,
            path,
            filled,
            fill_rule,
            stroke_width,
            clips,
        };
        let (ink_bounds, visible_bounds) = shape.bounds();
        let panel = tag
            .panel_override
            .unwrap_or_else(|| self.ctx.panel_path.clone());
        let (slot, decl_ref) = if let Some((slot, id)) = tag.auxiliary_layer {
            let r = ElementRef::layer(
                &self.ctx.root_id,
                &self.ctx.placement_id,
                &id,
                slot,
                &panel,
                &self.ctx.declaring_panel,
            )
            .with_domain_revision(Some(id));
            (Some(slot), Some(r))
        } else {
            let obs_rev = self
                .source
                .payload
                .domain_revisions
                .get(&DomainSlot::Observations)
                .cloned()
                .unwrap_or_else(|| self.ctx.placement_id.clone());
            let r = self
                .source
                .payload
                .primary_child_ids
                .get(tag.role, tag.side, 0)
                .map(|cid| {
                    ElementRef::child(
                        &self.ctx.root_id,
                        &self.ctx.placement_id,
                        &self.ctx.placement_id,
                        cid,
                        LayerSlot::Primary,
                        tag.role,
                        tag.side,
                        &panel,
                        &self.ctx.declaring_panel,
                        Some(obs_rev),
                    )
                });
            (Some(LayerSlot::Primary), r)
        };
        let selected_ref = decl_ref.as_ref().map(|d| {
            if let Some(id) = tag.row_id {
                d.row_id(id)
            } else if let Some(mk) = &tag.member_key {
                d.member(mk.clone())
            } else if let Some(slot_i) = tag.row_slot {
                d.row_slot(slot_i)
            } else if let Some(gk) = &tag.group_key {
                d.group(gk.clone())
            } else {
                d.clone()
            }
        });
        let source_rows = tag.row_id.and_then(|id| SourceRows::new([id]).ok());
        let el = PickedElement {
            frame_id: FrameId::new(),
            panel: panel.clone(),
            layer_slot: slot,
            role: tag.role,
            geometry_kinds: vec![geom_kind],
            declaration: decl_ref,
            reference: selected_ref,
            member_key: tag.member_key,
            source_rows,
            data_position: tag.data_pos,
            draw_order: pass_order,
            ink_bounds,
            visible_bounds,
            parts: Vec::new(),
        };
        self.pending_picks.push((panel, el, vec![shape]));
    }

    fn clip_to_svg_path(&self, clip: &DataClip) -> Option<(String, FillRule)> {
        match clip {
            DataClip::Panel | DataClip::Visible => None,
            DataClip::Path { shape, transform } => {
                let raw = shape.to_path2d();
                let h = self.ctx.root_size.1;
                let frame = crate::coordinates::space::FrameContext::from_projection(
                    &self.ctx.projection,
                    self.ctx.root_size.0,
                    self.ctx.root_size.1,
                );
                let tf = transform.as_ref();
                let mapped = if let Some(t) = tf {
                    raw.map_affine(|p| t.resolve_css(p, &frame).unwrap_or((p.0, h - p.1)))
                } else {
                    raw.map_affine(|(x, y)| {
                        let (px, py) = self.ctx.projection.project(x, y);
                        (px, h - py)
                    })
                };
                Some((mapped.to_svg_d(), FillRule::EvenOdd))
            }
        }
    }

    fn apply_path_transform(&self, path_css: Path2D, rec: &LocalEditRecord) -> Path2D {
        let mut out = path_css;
        if let Some(tf) = &rec.transform {
            for aff in tf.before_affines() {
                out = out.map_affine(|p| aff.apply(p));
            }
            for aff in tf.after_affines() {
                out = out.map_affine(|p| aff.apply(p));
            }
        }
        if let Some((dx, dy)) = rec.placement_offset {
            if dx != 0.0 || dy != 0.0 {
                out = out.map_affine(|(x, y)| (x + dx, y + dy));
            }
        }
        out
    }

    fn emit_vector_with_wrappers(
        &mut self,
        path_css: Path2D,
        fill: Option<CanonicalSvgPaint>,
        fill_rule: FillRule,
        stroke: Option<CanonicalSvgStroke>,
        rec: &LocalEditRecord,
        geom_kind: GeometryKind,
    ) -> Result<()> {
        let path_css = self.apply_path_transform(path_css, rec);
        let clip_svg = rec.clip.as_ref().and_then(|c| self.clip_to_svg_path(c));
        if let Some((ref d, rule)) = clip_svg {
            self.inner.begin_path_clip(d, rule)?;
            self.scope_table.push_path_clip(d, rule);
        }
        let needs_group = rec.opacity.is_some()
            || rec.blend.is_some_and(|b| b != BlendMode::Normal)
            || rec.isolation == Some(Isolation::Isolate);
        if needs_group {
            let opacity = rec.opacity.unwrap_or(1.0);
            let blend = rec.blend.unwrap_or(BlendMode::Normal);
            let isolation = rec.isolation.unwrap_or(Isolation::Auto);
            self.inner
                .begin_composite_group(opacity, blend, isolation)?;
            self.scope_table.push_group(opacity, blend, isolation);
        }

        let effects = rec.path_effects.as_deref().unwrap_or(&[]);
        if effects.is_empty() {
            let vp = CanonicalVectorPath {
                svg_d: path_css.to_svg_d(),
                fill: fill.clone(),
                fill_rule,
                stroke: stroke.clone(),
            };
            self.inner.draw_vector_path(&vp)?;
            self.record_drawn_op(DrawOp::Path(vp));
            self.record_pick_shape(
                path_css,
                fill.is_some(),
                fill_rule,
                stroke.as_ref().map(|s| s.width),
                geom_kind,
            );
        } else {
            let mut pick_shapes = Vec::new();
            for fx in effects {
                let (dx, dy) = fx.get_offset();
                let shifted = if dx == 0.0 && dy == 0.0 {
                    path_css.clone()
                } else {
                    path_css.map_affine(|(x, y)| (x + dx, y + dy))
                };
                match fx {
                    PathEffect::Normal => {
                        let vp = CanonicalVectorPath {
                            svg_d: shifted.to_svg_d(),
                            fill: fill.clone(),
                            fill_rule,
                            stroke: stroke.clone(),
                        };
                        self.inner.draw_vector_path(&vp)?;
                        self.record_drawn_op(DrawOp::Path(vp));
                        pick_shapes.push((
                            shifted,
                            fill.is_some(),
                            stroke.as_ref().map(|s| s.width),
                        ));
                    }
                    PathEffect::Shadow { color, .. } => {
                        if color.get_alpha() <= 0.0 {
                            continue;
                        }
                        let shadow_opaque = color.with_alpha(1.0);
                        let shadow_alpha = color.get_alpha();
                        let sf = fill.as_ref().map(|_| {
                            CanonicalSvgPaint::Solid(if shadow_alpha < 1.0 && stroke.is_some() {
                                shadow_opaque
                            } else {
                                *color
                            })
                        });
                        let ss = stroke.as_ref().map(|st| CanonicalSvgStroke {
                            paint: CanonicalSvgPaint::Solid(
                                if shadow_alpha < 1.0 && fill.is_some() {
                                    shadow_opaque
                                } else {
                                    *color
                                },
                            ),
                            width: st.width,
                            dasharray: st.dasharray.clone(),
                            dashoffset: st.dashoffset,
                            gap_paint: None,
                            cap: st.cap,
                            join: st.join,
                            miter_limit: st.miter_limit,
                        });
                        if sf.is_some() || ss.is_some() {
                            let isolate = shadow_alpha < 1.0 && sf.is_some() && ss.is_some();
                            if isolate {
                                self.inner.begin_composite_group(
                                    shadow_alpha,
                                    BlendMode::Normal,
                                    Isolation::Isolate,
                                )?;
                                self.scope_table.push_group(
                                    shadow_alpha,
                                    BlendMode::Normal,
                                    Isolation::Isolate,
                                );
                            }
                            let vp = CanonicalVectorPath {
                                svg_d: shifted.to_svg_d(),
                                fill: sf.clone(),
                                fill_rule,
                                stroke: ss.clone(),
                            };
                            self.inner.draw_vector_path(&vp)?;
                            self.record_drawn_op(DrawOp::Path(vp));
                            if isolate {
                                self.scope_table.pop();
                                self.inner.end_composite_group()?;
                            }
                            pick_shapes.push((shifted, sf.is_some(), ss.as_ref().map(|s| s.width)));
                        }
                    }
                    PathEffect::Stroke { stroke: fx_st, .. } => {
                        if !fx_st.is_invisible() {
                            let st = stroke_to_canonical(
                                fx_st,
                                &self.ctx.projection,
                                self.ctx.root_size,
                            );
                            let vp = CanonicalVectorPath {
                                svg_d: shifted.to_svg_d(),
                                fill: None,
                                fill_rule,
                                stroke: Some(st.clone()),
                            };
                            self.inner.draw_vector_path(&vp)?;
                            self.record_drawn_op(DrawOp::Path(vp));
                            pick_shapes.push((shifted, false, Some(st.width)));
                        }
                    }
                    PathEffect::Paint {
                        fill: fx_fill,
                        stroke: fx_st,
                        ..
                    } => {
                        let f = fx_fill
                            .as_ref()
                            .filter(|p| !p.is_fully_transparent())
                            .map(|p| {
                                paint_to_canonical(p, &self.ctx.projection, self.ctx.root_size)
                            });
                        let st = fx_st.as_ref().filter(|s| !s.is_invisible()).map(|s| {
                            stroke_to_canonical(s, &self.ctx.projection, self.ctx.root_size)
                        });
                        if f.is_some() || st.is_some() {
                            let vp = CanonicalVectorPath {
                                svg_d: shifted.to_svg_d(),
                                fill: f.clone(),
                                fill_rule,
                                stroke: st.clone(),
                            };
                            self.inner.draw_vector_path(&vp)?;
                            self.record_drawn_op(DrawOp::Path(vp));
                            pick_shapes.push((shifted, f.is_some(), st.as_ref().map(|s| s.width)));
                        }
                    }
                }
            }
            if let Some((first_p, first_f, first_sw)) = pick_shapes.first().cloned() {
                // Record once with all pass shapes attached so shifted shadow hits deduplicate.
                self.record_pick_shape(first_p, first_f, fill_rule, first_sw, geom_kind);
                if let Some((_, _, shapes)) = self.pending_picks.last_mut() {
                    let clips = shapes.first().map(|s| s.clips.clone()).unwrap_or_default();
                    for (p, f, sw) in pick_shapes.into_iter().skip(1) {
                        let pass_order = self.pass_counter;
                        self.pass_counter += 1;
                        shapes.push(PickHitShape {
                            element_index: 0,
                            pass_order,
                            path: p,
                            filled: f,
                            fill_rule,
                            stroke_width: sw,
                            clips: clips.clone(),
                        });
                    }
                }
            }
        }

        if needs_group {
            self.scope_table.pop();
            self.inner.end_composite_group()?;
        }
        if clip_svg.is_some() {
            self.scope_table.pop();
            self.inner.end_clip()?;
        }
        Ok(())
    }
}

fn paint_to_canonical(
    paint: &Paint,
    proj: &Projection,
    root_size: (f64, f64),
) -> CanonicalSvgPaint {
    let frame =
        crate::coordinates::space::FrameContext::from_projection(proj, root_size.0, root_size.1);
    match paint {
        Paint::Solid(c) => CanonicalSvgPaint::Solid(*c),
        Paint::Linear(g) => {
            let (p1, p2, user_space) = match &g.space {
                crate::style::PaintSpace::ObjectBoundingBox => (g.start, g.end, false),
                crate::style::PaintSpace::Coordinates(tf) => (
                    tf.resolve_css(g.start, &frame).unwrap_or(g.start),
                    tf.resolve_css(g.end, &frame).unwrap_or(g.end),
                    true,
                ),
            };
            CanonicalSvgPaint::Linear {
                x1: p1.0,
                y1: p1.1,
                x2: p2.0,
                y2: p2.1,
                user_space,
                spread: g.spread,
                stops: g.stops.clone(),
                transform: g.transform,
            }
        }
        Paint::Radial(g) => {
            let (center, radius, focal, user_space) = match &g.space {
                crate::style::PaintSpace::ObjectBoundingBox => (g.center, g.radius, g.focal, false),
                crate::style::PaintSpace::Coordinates(tf) => {
                    let c = tf.resolve_css(g.center, &frame).unwrap_or(g.center);
                    let edge = tf
                        .resolve_css((g.center.0 + g.radius, g.center.1), &frame)
                        .unwrap_or((c.0 + g.radius, c.1));
                    let r = (edge.0 - c.0).hypot(edge.1 - c.1);
                    let f = g.focal.map(|fp| tf.resolve_css(fp, &frame).unwrap_or(fp));
                    (c, r, f, true)
                }
            };
            CanonicalSvgPaint::Radial {
                cx: center.0,
                cy: center.1,
                r: radius,
                fx: focal.map(|f| f.0),
                fy: focal.map(|f| f.1),
                user_space,
                spread: g.spread,
                stops: g.stops.clone(),
                transform: g.transform,
            }
        }
        Paint::Hatch(h) => CanonicalSvgPaint::Hatch {
            angle: h.angle,
            spacing: h.spacing,
            width: h.width,
            color: h.color,
            background: h.background,
            origin: h.origin,
        },
        Paint::Tile(t) => match &t.source {
            crate::style::TileSource::Image(asset) => CanonicalSvgPaint::Tile {
                width: t.size.0,
                height: t.size.1,
                origin: t.origin,
                transform: t.transform,
                image_uri: asset.inline_data_uri(t.size).ok(),
                paths: Vec::new(),
            },
            crate::style::TileSource::Element(tile_el) => CanonicalSvgPaint::Tile {
                width: t.size.0,
                height: t.size.1,
                origin: t.origin,
                transform: t.transform,
                image_uri: None,
                paths: crate::orchestrator::elements_draw::resolve_tile_element_paths(
                    tile_el, t.size,
                ),
            },
        },
    }
}

fn stroke_to_canonical(
    stroke: &Stroke,
    proj: &Projection,
    root_size: (f64, f64),
) -> CanonicalSvgStroke {
    let paint = paint_to_canonical(stroke.get_paint(), proj, root_size);
    let (dasharray, dashoffset) = match stroke
        .get_pattern()
        .svg_dasharray_for_width(stroke.get_width())
    {
        Some((arr, off)) => (Some(arr), off),
        None => (None, 0.0),
    };
    let gap_paint = stroke
        .get_pattern()
        .get_gap_paint()
        .map(|p| paint_to_canonical(p, proj, root_size));
    CanonicalSvgStroke {
        paint,
        width: stroke.get_width(),
        dasharray,
        dashoffset,
        gap_paint,
        cap: stroke.get_cap(),
        join: stroke.get_join(),
        miter_limit: stroke.get_miter_limit(),
    }
}

fn line_style_to_canonical(style: &LineStyle) -> CanonicalSvgStroke {
    let w = f64::from(style.width);
    let (dasharray, dashoffset) = match style.pattern.svg_dasharray_for_width(w) {
        Some((arr, off)) => (Some(arr), off),
        None => (None, 0.0),
    };
    let gap_paint = style
        .pattern
        .get_gap_paint()
        .and_then(Paint::as_solid)
        .map(CanonicalSvgPaint::Solid);
    CanonicalSvgStroke {
        paint: CanonicalSvgPaint::Solid(style.color),
        width: w,
        dasharray,
        dashoffset,
        gap_paint,
        cap: LineCap::Round,
        join: LineJoin::Round,
        miter_limit: 4.0,
    }
}

fn apply_paint_alpha(paint: CanonicalSvgPaint, alpha: f64) -> CanonicalSvgPaint {
    let a = alpha.clamp(0.0, 1.0);
    match paint {
        CanonicalSvgPaint::Solid(c) => CanonicalSvgPaint::Solid(c.with_alpha(a)),
        CanonicalSvgPaint::Linear {
            x1,
            y1,
            x2,
            y2,
            user_space,
            spread,
            mut stops,
            transform,
        } => {
            for s in &mut stops {
                s.scale_alpha(a);
            }
            CanonicalSvgPaint::Linear {
                x1,
                y1,
                x2,
                y2,
                user_space,
                spread,
                stops,
                transform,
            }
        }
        CanonicalSvgPaint::Radial {
            cx,
            cy,
            r,
            fx,
            fy,
            user_space,
            spread,
            mut stops,
            transform,
        } => {
            for s in &mut stops {
                s.scale_alpha(a);
            }
            CanonicalSvgPaint::Radial {
                cx,
                cy,
                r,
                fx,
                fy,
                user_space,
                spread,
                stops,
                transform,
            }
        }
        CanonicalSvgPaint::Hatch {
            angle,
            spacing,
            width,
            color,
            background,
            origin,
        } => CanonicalSvgPaint::Hatch {
            angle,
            spacing,
            width,
            color: color.with_alpha(a),
            background: background.map(|b| b.with_alpha(a)),
            origin,
        },
        CanonicalSvgPaint::Tile {
            width,
            height,
            origin,
            transform,
            image_uri,
            mut paths,
        } => {
            for p in &mut paths {
                if let Some(f) = p.fill.take() {
                    p.fill = Some(apply_paint_alpha(f, a));
                }
                if let Some(ref mut st) = p.stroke {
                    let prev = std::mem::replace(
                        &mut st.paint,
                        CanonicalSvgPaint::Solid(Color::TRANSPARENT),
                    );
                    st.paint = apply_paint_alpha(prev, a);
                    if let Some(gp) = st.gap_paint.take() {
                        st.gap_paint = Some(apply_paint_alpha(gp, a));
                    }
                }
            }
            CanonicalSvgPaint::Tile {
                width,
                height,
                origin,
                transform,
                image_uri,
                paths,
            }
        }
    }
}

fn needs_vector_wrapper(rec: &LocalEditRecord) -> bool {
    rec.opacity.is_some()
        || rec.blend.is_some_and(|b| b != BlendMode::Normal)
        || rec.isolation == Some(Isolation::Isolate)
        || rec.path_effects.as_ref().is_some_and(|v| !v.is_empty())
        || rec.transform.is_some()
        || rec.placement_offset.is_some()
        || matches!(rec.clip, Some(DataClip::Path { .. }))
}

pub(crate) fn build_marker_css(
    shape: &PointShape,
    cx: f64,
    cy: f64,
    r: f64,
    rot_deg: Option<f64>,
) -> Result<Path2D> {
    let mut path = match shape {
        PointShape::Circle => Path2D::circle(cx, cy, r)?,
        PointShape::TriangleUp => {
            let h = r * 1.15;
            Path2D::from_points(
                [(cx, cy - h), (cx - r, cy + h * 0.7), (cx + r, cy + h * 0.7)],
                true,
            )?
        }
        PointShape::Path(custom) => {
            let ext = custom.max_axial_extent_from_origin();
            let scale = if ext > 1e-12 { r / ext } else { 1.0 };
            custom.map_affine(|(lx, ly)| (cx + lx * scale, cy + ly * scale))
        }
    };
    if let Some(deg) = rot_deg {
        if deg.abs() > 1e-12 {
            let rad = deg.to_radians();
            let (s, c) = rad.sin_cos();
            path = path.map_affine(|(x, y)| {
                let dx = x - cx;
                let dy = y - cy;
                (cx + dx * c - dy * s, cy + dx * s + dy * c)
            });
        }
    }
    Ok(path)
}

impl Backend for PrimaryOverrideBackend<'_> {
    fn begin_mark_tag(&mut self, tag: &PrimaryMarkTag) {
        self.tag_stack.push(tag.clone());
    }

    fn end_mark_tag(&mut self) {
        let _ = self.tag_stack.pop();
    }

    fn draw_fixed_content(&mut self, content: &crate::composition::PlacedContent) -> Result<()> {
        self.inner.draw_fixed_content(content)
    }

    fn begin_composite_group(
        &mut self,
        opacity: f64,
        blend: BlendMode,
        isolation: Isolation,
    ) -> Result<()> {
        self.scope_table.push_group(opacity, blend, isolation);
        self.inner.begin_composite_group(opacity, blend, isolation)
    }

    fn end_composite_group(&mut self) -> Result<()> {
        self.scope_table.pop();
        self.inner.end_composite_group()
    }

    fn begin_path_clip(&mut self, svg_d: &str, fill_rule: FillRule) -> Result<()> {
        self.scope_table.push_path_clip(svg_d, fill_rule);
        self.inner.begin_path_clip(svg_d, fill_rule)
    }

    fn draw_vector_path(&mut self, path: &CanonicalVectorPath) -> Result<()> {
        if self.is_suppressed_by_visibility() {
            self.record_hidden_tag();
            return Ok(());
        }
        if let Some(rec) = self.resolve_override() {
            if rec.visible == Some(false) {
                self.record_hidden_tag();
                return Ok(());
            }
        }
        self.record_drawn_op(DrawOp::Path(path.clone()));
        self.inner.draw_vector_path(path)
    }

    fn draw_inline_image(&mut self, image: &CanonicalInlineImage) -> Result<()> {
        if self.is_suppressed_by_visibility() {
            self.record_hidden_tag();
            return Ok(());
        }
        self.record_drawn_op(DrawOp::Image(image.clone()));
        self.inner.draw_inline_image(image)
    }

    fn begin_paint_batch(&mut self, reference: &crate::layout::PaintBatchRef) -> Result<()> {
        self.inner.begin_paint_batch(reference)?;
        if self.paint_batch_depth == 0 {
            if let Some(svg_d) = &self.domain_clip_d {
                self.inner.begin_path_clip(svg_d, FillRule::EvenOdd)?;
                self.scope_table.push_path_clip(svg_d, FillRule::EvenOdd);
            }
        }
        self.paint_batch_depth += 1;
        Ok(())
    }

    fn end_paint_batch(&mut self) -> Result<()> {
        self.paint_batch_depth = self.paint_batch_depth.saturating_sub(1);
        let clip_res = if self.paint_batch_depth == 0 && self.domain_clip_d.is_some() {
            self.scope_table.pop();
            self.inner.end_clip()
        } else {
            Ok(())
        };
        let end_res = self.inner.end_paint_batch();
        clip_res?;
        end_res
    }

    fn draw_canonical_text(&mut self, text: &CanonicalPlannedText) -> Result<()> {
        self.inner.draw_canonical_text(text)
    }

    fn draw_canonical_bracket(&mut self, bracket: &CanonicalPlannedBracket) -> Result<()> {
        self.inner.draw_canonical_bracket(bracket)
    }

    fn draw_canonical_scatter(&mut self, scatter: &CanonicalScatter) -> Result<()> {
        self.inner.draw_canonical_scatter(scatter)
    }

    fn draw_canonical_line(
        &mut self,
        points: &[CanonicalPoint],
        style: &CanonicalLineStyle,
    ) -> Result<()> {
        self.inner.draw_canonical_line(points, style)
    }

    fn draw_canonical_polygon(
        &mut self,
        points: &[CanonicalPoint],
        style: &CanonicalFillStyle,
    ) -> Result<()> {
        self.inner.draw_canonical_polygon(points, style)
    }

    fn draw_canonical_gradient(&mut self, gradient: &CanonicalGradientFill) -> Result<()> {
        self.inner.draw_canonical_gradient(gradient)
    }

    fn begin_canonical_clip(&mut self, region: CanonicalBox) -> Result<()> {
        self.inner.begin_canonical_clip(region)
    }

    fn draw_canonical_surface(
        &mut self,
        bounds: CanonicalBox,
        paint: Color,
        role: SurfaceRole,
    ) -> Result<()> {
        self.inner.draw_canonical_surface(bounds, paint, role)
    }

    fn draw_canonical_rounded_rect(&mut self, rounded: CanonicalRoundedBox) -> Result<()> {
        self.inner.draw_canonical_rounded_rect(rounded)
    }

    fn begin(&mut self, width: f64, height: f64) -> Result<()> {
        self.inner.begin(width, height)
    }

    fn begin_layer(&mut self, name: &str) -> Result<()> {
        self.inner.begin_layer(name)
    }

    fn begin_layer_with_role(&mut self, name: &str, role: LayerRole) -> Result<()> {
        self.inner.begin_layer_with_role(name, role)
    }

    fn end_layer(&mut self) -> Result<()> {
        self.inner.end_layer()
    }

    fn begin_clip(&mut self, region: PixelRect) -> Result<()> {
        self.clip_stack.push(region);
        self.scope_table.push_rect_clip(region);
        self.inner.begin_clip(region)
    }

    fn end_clip(&mut self) -> Result<()> {
        let _ = self.clip_stack.pop();
        self.scope_table.pop();
        self.inner.end_clip()
    }

    fn draw_surface(&mut self, bounds: PixelRect, paint: Color, role: SurfaceRole) -> Result<()> {
        self.inner.draw_surface(bounds, paint, role)
    }

    fn draw_line(&mut self, points: &[Point2D], style: &LineStyle) -> Result<()> {
        if self.is_suppressed_by_visibility() {
            return Ok(());
        }
        if points.len() < 2 {
            return self.inner.draw_line(points, style);
        }
        let rec = self.resolve_override();
        if let Some(ref r) = rec {
            if r.visible == Some(false) || matches!(r.stroke, StyleOverride::Disabled) {
                return Ok(());
            }
            let use_vector = needs_vector_wrapper(r)
                || r.line_cap.is_some()
                || r.line_join.is_some()
                || r.miter_limit.is_some()
                || matches!(&r.stroke, StyleOverride::Set(st) if !matches!(st.get_paint(), Paint::Solid(_)) || st.get_cap() != LineCap::Round || st.get_join() != LineJoin::Round || (st.get_miter_limit() - 4.0).abs() > 1e-9 || st.get_pattern().get_gap_paint().is_some())
                || r.line_pattern
                    .as_ref()
                    .is_some_and(|p| p.get_gap_paint().is_some());
            if use_vector {
                let mut st = match &r.stroke {
                    StyleOverride::Set(s) => {
                        stroke_to_canonical(s, &self.ctx.projection, self.ctx.root_size)
                    }
                    StyleOverride::Inherited => line_style_to_canonical(style),
                    StyleOverride::Disabled => return Ok(()),
                };
                if let Some(c) = r.line_color.as_ref().and_then(ColorChannel::fixed_color) {
                    st.paint = CanonicalSvgPaint::Solid(c);
                }
                if let Some(w) = r.line_width {
                    st.width = w;
                }
                if let Some(pat) = &r.line_pattern {
                    match pat.svg_dasharray_for_width(st.width) {
                        Some((arr, off)) => {
                            st.dasharray = Some(arr);
                            st.dashoffset = off;
                        }
                        None => {
                            st.dasharray = None;
                            st.dashoffset = 0.0;
                        }
                    }
                    st.gap_paint = pat
                        .get_gap_paint()
                        .map(|p| paint_to_canonical(p, &self.ctx.projection, self.ctx.root_size));
                }
                if let Some(a) = r
                    .line_alpha
                    .as_ref()
                    .and_then(crate::alpha::AlphaEncoding::get_fixed)
                {
                    st.paint = apply_paint_alpha(st.paint, a);
                }
                if let Some(cap) = r.line_cap {
                    st.cap = cap;
                }
                if let Some(join) = r.line_join {
                    st.join = join;
                }
                if let Some(ml) = r.miter_limit {
                    st.miter_limit = ml;
                }
                let css_pts: Vec<(f64, f64)> =
                    points.iter().map(|p| (p.x, self.y_css(p.y))).collect();
                let path = Path2D::from_points(css_pts, false)?;
                let kind = if points.len() == 2 {
                    GeometryKind::Segment
                } else {
                    GeometryKind::Line
                };
                return self.emit_vector_with_wrappers(
                    path,
                    None,
                    FillRule::NonZero,
                    Some(st),
                    r,
                    kind,
                );
            }
            let mut modified = style.clone();
            if let StyleOverride::Set(s) = &r.stroke {
                if let Some(c) = s.get_paint().as_solid() {
                    modified.color = c;
                }
                modified.width = s.get_width() as f32;
                modified.pattern = s.get_pattern().clone();
            }
            if let Some(c) = r.line_color.as_ref().and_then(ColorChannel::fixed_color) {
                modified.color = c;
            }
            if let Some(w) = r.line_width {
                modified.width = w as f32;
            }
            if let Some(pat) = &r.line_pattern {
                modified.pattern = pat.clone();
            }
            if let Some(a) = r
                .line_alpha
                .as_ref()
                .and_then(crate::alpha::AlphaEncoding::get_fixed)
            {
                modified.color = modified.color.with_alpha(a);
            }
            let css_pts: Vec<(f64, f64)> = points.iter().map(|p| (p.x, self.y_css(p.y))).collect();
            if let Ok(path) = Path2D::from_points(css_pts, false) {
                let vp = CanonicalVectorPath {
                    svg_d: path.to_svg_d(),
                    fill: None,
                    fill_rule: FillRule::NonZero,
                    stroke: Some(line_style_to_canonical(&modified)),
                };
                self.record_drawn_op(DrawOp::Path(vp));
                let kind = if points.len() == 2 {
                    GeometryKind::Segment
                } else {
                    GeometryKind::Line
                };
                self.record_pick_shape(
                    path,
                    false,
                    FillRule::NonZero,
                    Some(f64::from(modified.width)),
                    kind,
                );
            }
            return self.inner.draw_line(points, &modified);
        }

        // Unedited fast path: forward verbatim + passively capture drawn/pick shapes.
        if self.current_tag().is_some_and(|t| !t.is_chrome) {
            let css_pts: Vec<(f64, f64)> = points.iter().map(|p| (p.x, self.y_css(p.y))).collect();
            if let Ok(path) = Path2D::from_points(css_pts, false) {
                let vp = CanonicalVectorPath {
                    svg_d: path.to_svg_d(),
                    fill: None,
                    fill_rule: FillRule::NonZero,
                    stroke: Some(line_style_to_canonical(style)),
                };
                self.record_drawn_op(DrawOp::Path(vp));
                let kind = if points.len() == 2 {
                    GeometryKind::Segment
                } else {
                    GeometryKind::Line
                };
                self.record_pick_shape(
                    path,
                    false,
                    FillRule::NonZero,
                    Some(f64::from(style.width)),
                    kind,
                );
            }
        }
        self.inner.draw_line(points, style)
    }

    fn draw_polygon(&mut self, points: &[Point2D], style: &FillStyle) -> Result<()> {
        if self.is_suppressed_by_visibility() {
            return Ok(());
        }
        if points.len() < 3 {
            return self.inner.draw_polygon(points, style);
        }
        let rec = self.resolve_override();
        if let Some(ref r) = rec {
            if r.visible == Some(false) {
                return Ok(());
            }
            let use_vector = needs_vector_wrapper(r)
                || r.fill_pattern.is_some()
                || r.hatch_spacing.is_some()
                || r.fill_rule.is_some()
                || matches!(&r.fill, StyleOverride::Set(p) if !matches!(p, Paint::Solid(_)))
                || matches!(&r.outline, StyleOverride::Set(st) if !matches!(st.get_paint(), Paint::Solid(_)) || *st.get_pattern() != LinePattern::Solid || st.get_cap() != LineCap::Butt || st.get_join() != LineJoin::Miter);
            if use_vector {
                let mut fill_opt = match &r.fill {
                    StyleOverride::Disabled => None,
                    StyleOverride::Set(p) => Some(paint_to_canonical(
                        p,
                        &self.ctx.projection,
                        self.ctx.root_size,
                    )),
                    StyleOverride::Inherited => (style.color.get_alpha() > 0.0)
                        .then_some(CanonicalSvgPaint::Solid(style.color)),
                };
                if let Some(c) = r.fill_color.as_ref().and_then(ColorChannel::fixed_color) {
                    fill_opt = Some(CanonicalSvgPaint::Solid(c));
                }
                if let Some(pat) = &r.fill_pattern {
                    fill_opt = Some(paint_to_canonical(
                        pat,
                        &self.ctx.projection,
                        self.ctx.root_size,
                    ));
                }
                if let Some(sp) = r.hatch_spacing {
                    if let Some(CanonicalSvgPaint::Hatch { spacing, .. }) = fill_opt.as_mut() {
                        *spacing = sp;
                    }
                }
                if let Some(a) = r
                    .fill_alpha
                    .as_ref()
                    .and_then(crate::alpha::AlphaEncoding::get_fixed)
                {
                    fill_opt = fill_opt.map(|p| apply_paint_alpha(p, a));
                }
                let mut stroke_opt = match &r.outline {
                    StyleOverride::Disabled => None,
                    StyleOverride::Set(st) => (!st.is_invisible())
                        .then(|| stroke_to_canonical(st, &self.ctx.projection, self.ctx.root_size)),
                    StyleOverride::Inherited => {
                        (style.stroke_width > 0.0).then_some(CanonicalSvgStroke {
                            paint: CanonicalSvgPaint::Solid(style.stroke),
                            width: f64::from(style.stroke_width),
                            dasharray: None,
                            dashoffset: 0.0,
                            gap_paint: None,
                            cap: LineCap::Butt,
                            join: LineJoin::Miter,
                            miter_limit: 4.0,
                        })
                    }
                };
                if let Some(st) = stroke_opt.as_mut() {
                    if let Some(c) = r.edge_color.as_ref().and_then(ColorChannel::fixed_color) {
                        st.paint = CanonicalSvgPaint::Solid(c);
                    }
                    if let Some(w) = r.edge_width {
                        st.width = w;
                    }
                    if let Some(a) = r
                        .edge_alpha
                        .as_ref()
                        .and_then(crate::alpha::AlphaEncoding::get_fixed)
                    {
                        st.paint = apply_paint_alpha(st.paint.clone(), a);
                    }
                }
                if fill_opt.is_none() && stroke_opt.is_none() {
                    return Ok(());
                }
                let fill_rule = r.fill_rule.unwrap_or(FillRule::NonZero);
                let css_pts: Vec<(f64, f64)> =
                    points.iter().map(|p| (p.x, self.y_css(p.y))).collect();
                let path = Path2D::from_points(css_pts, true)?;
                return self.emit_vector_with_wrappers(
                    path,
                    fill_opt,
                    fill_rule,
                    stroke_opt,
                    r,
                    GeometryKind::Polygon,
                );
            }
            let mut color = match &r.fill {
                StyleOverride::Disabled => Color::TRANSPARENT,
                StyleOverride::Set(p) => p.as_solid().unwrap_or(style.color),
                StyleOverride::Inherited => style.color,
            };
            if let Some(c) = r.fill_color.as_ref().and_then(ColorChannel::fixed_color) {
                color = c;
            }
            if let Some(a) = r
                .fill_alpha
                .as_ref()
                .and_then(crate::alpha::AlphaEncoding::get_fixed)
            {
                if !matches!(r.fill, StyleOverride::Disabled) {
                    color = color.with_alpha(a);
                }
            }
            let (mut stroke, mut sw) = match &r.outline {
                StyleOverride::Disabled => (Color::TRANSPARENT, 0.0_f32),
                StyleOverride::Set(st) => (
                    st.get_paint().as_solid().unwrap_or(style.stroke),
                    st.get_width() as f32,
                ),
                StyleOverride::Inherited => (style.stroke, style.stroke_width),
            };
            if sw > 0.0 {
                if let Some(c) = r.edge_color.as_ref().and_then(ColorChannel::fixed_color) {
                    stroke = c;
                }
                if let Some(w) = r.edge_width {
                    sw = w as f32;
                }
                if let Some(a) = r
                    .edge_alpha
                    .as_ref()
                    .and_then(crate::alpha::AlphaEncoding::get_fixed)
                {
                    stroke = stroke.with_alpha(a);
                }
            }
            let modified = FillStyle::new(color, stroke, sw);
            let css_pts: Vec<(f64, f64)> = points.iter().map(|p| (p.x, self.y_css(p.y))).collect();
            if let Ok(path) = Path2D::from_points(css_pts, true) {
                let vp = CanonicalVectorPath {
                    svg_d: path.to_svg_d(),
                    fill: (modified.color.get_alpha() > 0.0)
                        .then_some(CanonicalSvgPaint::Solid(modified.color)),
                    fill_rule: FillRule::NonZero,
                    stroke: (modified.stroke_width > 0.0).then_some(CanonicalSvgStroke {
                        paint: CanonicalSvgPaint::Solid(modified.stroke),
                        width: f64::from(modified.stroke_width),
                        dasharray: None,
                        dashoffset: 0.0,
                        gap_paint: None,
                        cap: LineCap::Butt,
                        join: LineJoin::Miter,
                        miter_limit: 4.0,
                    }),
                };
                self.record_drawn_op(DrawOp::Path(vp));
                self.record_pick_shape(
                    path,
                    modified.color.get_alpha() > 0.0,
                    FillRule::NonZero,
                    (modified.stroke_width > 0.0).then_some(f64::from(modified.stroke_width)),
                    GeometryKind::Polygon,
                );
            }
            return self.inner.draw_polygon(points, &modified);
        }

        if self.current_tag().is_some_and(|t| !t.is_chrome) {
            let css_pts: Vec<(f64, f64)> = points.iter().map(|p| (p.x, self.y_css(p.y))).collect();
            if let Ok(path) = Path2D::from_points(css_pts, true) {
                let vp = CanonicalVectorPath {
                    svg_d: path.to_svg_d(),
                    fill: (style.color.get_alpha() > 0.0)
                        .then_some(CanonicalSvgPaint::Solid(style.color)),
                    fill_rule: FillRule::NonZero,
                    stroke: (style.stroke_width > 0.0).then_some(CanonicalSvgStroke {
                        paint: CanonicalSvgPaint::Solid(style.stroke),
                        width: f64::from(style.stroke_width),
                        dasharray: None,
                        dashoffset: 0.0,
                        gap_paint: None,
                        cap: LineCap::Butt,
                        join: LineJoin::Miter,
                        miter_limit: 4.0,
                    }),
                };
                self.record_drawn_op(DrawOp::Path(vp));
                self.record_pick_shape(
                    path,
                    style.color.get_alpha() > 0.0,
                    FillRule::NonZero,
                    (style.stroke_width > 0.0).then_some(f64::from(style.stroke_width)),
                    GeometryKind::Polygon,
                );
            }
        }
        self.inner.draw_polygon(points, style)
    }

    fn draw_scatter(&mut self, points: &[Point2D], style: &PointStyle) -> Result<()> {
        if self.is_suppressed_by_visibility() {
            return Ok(());
        }
        let rec = self.resolve_override();
        if let Some(ref r) = rec {
            if r.visible == Some(false) {
                return Ok(());
            }
            let radius_f = r.point_size.unwrap_or_else(|| f64::from(style.radius));
            if radius_f <= 0.0 {
                return Ok(());
            }
            let shape = r.point_shape.clone().unwrap_or_else(|| style.shape.clone());
            let mut fill_col = r
                .point_color
                .as_ref()
                .and_then(ColorChannel::fixed_color)
                .unwrap_or(style.color);
            if let Some(a) = r
                .point_alpha
                .as_ref()
                .and_then(crate::alpha::AlphaEncoding::get_fixed)
            {
                fill_col = fill_col.with_alpha(a);
            }
            let use_vector = needs_vector_wrapper(r)
                || matches!(shape, PointShape::Path(_))
                || matches!(r.point_outline, StyleOverride::Set(_))
                || r.edge_color.is_some()
                || r.edge_width.is_some()
                || r.edge_alpha.is_some()
                || r.rotation.is_some()
                || (radius_f - radius_f.round()).abs() > 1e-6;
            if use_vector {
                let mut stroke_opt = match &r.point_outline {
                    StyleOverride::Disabled => None,
                    StyleOverride::Set(st) => (!st.is_invisible())
                        .then(|| stroke_to_canonical(st, &self.ctx.projection, self.ctx.root_size)),
                    StyleOverride::Inherited => style.outline.as_ref().and_then(|o| {
                        let w = o
                            .width_for_radius(radius_f.round().max(1.0) as u32)
                            .ok()?
                            .value();
                        (w > 0.0).then_some(CanonicalSvgStroke {
                            paint: CanonicalSvgPaint::Solid(o.color),
                            width: w,
                            dasharray: None,
                            dashoffset: 0.0,
                            gap_paint: None,
                            cap: LineCap::Round,
                            join: LineJoin::Round,
                            miter_limit: 4.0,
                        })
                    }),
                };
                if let Some(st) = stroke_opt.as_mut() {
                    if let Some(c) = r.edge_color.as_ref().and_then(ColorChannel::fixed_color) {
                        st.paint = CanonicalSvgPaint::Solid(c);
                    }
                    if let Some(w) = r.edge_width {
                        st.width = w;
                    }
                    if let Some(a) = r
                        .edge_alpha
                        .as_ref()
                        .and_then(crate::alpha::AlphaEncoding::get_fixed)
                    {
                        st.paint = apply_paint_alpha(st.paint.clone(), a);
                    }
                }
                for pt in points {
                    let cx = pt.x;
                    let cy = self.y_css(pt.y);
                    let marker = build_marker_css(&shape, cx, cy, radius_f, r.rotation)?;
                    self.emit_vector_with_wrappers(
                        marker,
                        (fill_col.get_alpha() > 0.0).then_some(CanonicalSvgPaint::Solid(fill_col)),
                        FillRule::NonZero,
                        stroke_opt.clone(),
                        r,
                        GeometryKind::Point,
                    )?;
                }
                return Ok(());
            }
            let mut modified = style.clone();
            modified.color = fill_col;
            modified.radius = radius_f.round().max(1.0) as u32;
            modified.shape = shape;
            if matches!(r.point_outline, StyleOverride::Disabled) {
                modified.outline = None;
            }
            for pt in points {
                let cx = pt.x;
                let cy = self.y_css(pt.y);
                if let Ok(marker) =
                    build_marker_css(&modified.shape, cx, cy, f64::from(modified.radius), None)
                {
                    let st = modified.outline.as_ref().and_then(|o| {
                        let w = o.width_for_radius(modified.radius).ok()?.value();
                        (w > 0.0).then_some(CanonicalSvgStroke {
                            paint: CanonicalSvgPaint::Solid(o.color),
                            width: w,
                            dasharray: None,
                            dashoffset: 0.0,
                            gap_paint: None,
                            cap: LineCap::Round,
                            join: LineJoin::Round,
                            miter_limit: 4.0,
                        })
                    });
                    let sw = st.as_ref().map(|s| s.width);
                    self.record_drawn_op(DrawOp::Path(CanonicalVectorPath {
                        svg_d: marker.to_svg_d(),
                        fill: Some(CanonicalSvgPaint::Solid(modified.color)),
                        fill_rule: FillRule::NonZero,
                        stroke: st,
                    }));
                    self.record_pick_shape(
                        marker,
                        true,
                        FillRule::NonZero,
                        sw,
                        GeometryKind::Point,
                    );
                }
            }
            return self.inner.draw_scatter(points, &modified);
        }

        if self.current_tag().is_some_and(|t| !t.is_chrome) {
            let scope = self.scope_table.current();
            let batch = if let Some(tag) = self.tag_stack.last() {
                if tag.row_slot.is_some()
                    || tag.row_id.is_some()
                    || tag.group_key.is_some()
                    || tag.member_key.is_some()
                {
                    let m = ScatterPointMeta {
                        row_slot: tag.row_slot,
                        row_id: tag.row_id,
                        group_key: tag.group_key.clone(),
                        member_key: tag.member_key.clone(),
                    };
                    let metas = vec![m; points.len()];
                    CompactScatterBatch::try_from_tagged(
                        scope,
                        style.clone(),
                        points,
                        &metas,
                        &mut self.group_interner,
                        &mut self.member_interner,
                    )?
                } else {
                    CompactScatterBatch::from_untagged(scope, style.clone(), points)?
                }
            } else {
                CompactScatterBatch::from_untagged(scope, style.clone(), points)?
            };
            self.record_scatter_batch(batch);
            if self.capture_picks {
                let r_f = f64::from(style.radius);
                let sw = style.outline.as_ref().and_then(|o| {
                    let w = o.width_for_radius(style.radius).ok()?.value();
                    (w > 0.0).then_some(w)
                });
                for pt in points {
                    let cx = pt.x;
                    let cy = self.y_css(pt.y);
                    if let Ok(marker) = build_marker_css(&style.shape, cx, cy, r_f, None) {
                        self.record_pick_shape(
                            marker,
                            style.color.get_alpha() > 0.0,
                            FillRule::NonZero,
                            sw,
                            GeometryKind::Point,
                        );
                    }
                }
            }
        }
        self.inner.draw_scatter(points, style)
    }

    fn draw_scatter_tagged(
        &mut self,
        points: &[Point2D],
        style: &PointStyle,
        meta: &[ScatterPointMeta],
    ) -> Result<()> {
        if points.is_empty() {
            return Ok(());
        }
        if self.is_suppressed_by_visibility() {
            if let Some(base) = self.tag_stack.last().cloned() {
                for m in meta {
                    let mut t = base.clone();
                    if let Some(s) = m.row_slot {
                        t = t.with_row(s, m.row_id);
                    }
                    if m.group_key.is_some() {
                        t = t.with_group(m.group_key.clone());
                    }
                    if let Some(mk) = &m.member_key {
                        t = t.with_member(mk.clone());
                    }
                    self.tag_stack.push(t);
                    self.record_hidden_tag();
                    let _ = self.tag_stack.pop();
                }
            }
            return Ok(());
        }
        if !self.has_overrides {
            if self.current_tag().is_some_and(|t| !t.is_chrome) {
                let scope = self.scope_table.current();
                let batch = CompactScatterBatch::try_from_tagged(
                    scope,
                    style.clone(),
                    points,
                    meta,
                    &mut self.group_interner,
                    &mut self.member_interner,
                )?;
                self.record_scatter_batch(batch);
                if self.capture_picks {
                    let base = self.tag_stack.last().cloned().expect("active tag");
                    let r_f = f64::from(style.radius);
                    let sw = style.outline.as_ref().and_then(|o| {
                        let w = o.width_for_radius(style.radius).ok()?.value();
                        (w > 0.0).then_some(w)
                    });
                    for (idx, pt) in points.iter().enumerate() {
                        let mut t = base.clone();
                        if let Some(m) = meta.get(idx) {
                            if let Some(s) = m.row_slot {
                                t = t.with_row(s, m.row_id);
                            }
                            if m.group_key.is_some() {
                                t = t.with_group(m.group_key.clone());
                            }
                            if let Some(mk) = &m.member_key {
                                t = t.with_member(mk.clone());
                            }
                        }
                        self.tag_stack.push(t);
                        let cx = pt.x;
                        let cy = self.y_css(pt.y);
                        if let Ok(marker) = build_marker_css(&style.shape, cx, cy, r_f, None) {
                            self.record_pick_shape(
                                marker,
                                style.color.get_alpha() > 0.0,
                                FillRule::NonZero,
                                sw,
                                GeometryKind::Point,
                            );
                        }
                        let _ = self.tag_stack.pop();
                    }
                }
            }
            return self.inner.draw_scatter(points, style);
        }
        let base = self.tag_stack.last().cloned();
        for (idx, pt) in points.iter().enumerate() {
            if let Some(mut t) = base.clone() {
                if let Some(m) = meta.get(idx) {
                    if let Some(s) = m.row_slot {
                        t = t.with_row(s, m.row_id);
                    }
                    if m.group_key.is_some() {
                        t = t.with_group(m.group_key.clone());
                    }
                    if let Some(mk) = &m.member_key {
                        t = t.with_member(mk.clone());
                    }
                }
                self.tag_stack.push(t);
                let res = self.draw_scatter(std::slice::from_ref(pt), style);
                let _ = self.tag_stack.pop();
                res?;
            } else {
                self.draw_scatter(std::slice::from_ref(pt), style)?;
            }
        }
        Ok(())
    }

    fn draw_linear_gradient(
        &mut self,
        bounds: PixelRect,
        start: Point2D,
        end: Point2D,
        stops: &[GradientStop],
    ) -> Result<()> {
        if self.is_suppressed_by_visibility() {
            return Ok(());
        }
        let record_grad = |this: &mut Self| {
            if this.current_tag().is_none_or(|t| t.is_chrome) {
                return;
            }
            let top = this.y_css(bounds.y1);
            let w = (bounds.x1 - bounds.x0).max(0.0);
            let h = (bounds.y1 - bounds.y0).max(0.0);
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let Ok(rect) = Path2D::rect(bounds.x0, top, w, h) else {
                return;
            };
            let canonical_stops: Vec<crate::style::ColorStop> = stops
                .iter()
                .filter_map(|s| {
                    let (r, g, b) = s.color;
                    crate::style::ColorStop::new(s.offset, Color::rgb(r, g, b)).ok()
                })
                .collect();
            this.record_drawn_op(DrawOp::Path(CanonicalVectorPath {
                svg_d: rect.to_svg_d(),
                fill: Some(CanonicalSvgPaint::Linear {
                    x1: start.x,
                    y1: this.y_css(start.y),
                    x2: end.x,
                    y2: this.y_css(end.y),
                    user_space: true,
                    spread: crate::style::SpreadMode::Pad,
                    stops: canonical_stops,
                    transform: None,
                }),
                fill_rule: FillRule::NonZero,
                stroke: None,
            }));
        };
        if let Some(r) = self.resolve_override() {
            if r.visible == Some(false) {
                self.record_hidden_tag();
                return Ok(());
            }
            let needs_group = r.opacity.is_some()
                || r.blend.is_some_and(|b| b != BlendMode::Normal)
                || r.isolation == Some(Isolation::Isolate);
            if needs_group {
                let op = r.opacity.unwrap_or(1.0);
                let bl = r.blend.unwrap_or(BlendMode::Normal);
                let iso = r.isolation.unwrap_or(Isolation::Auto);
                self.inner.begin_composite_group(op, bl, iso)?;
                self.scope_table.push_group(op, bl, iso);
            }
            record_grad(self);
            let res = self.inner.draw_linear_gradient(bounds, start, end, stops);
            if needs_group {
                self.scope_table.pop();
                self.inner.end_composite_group()?;
            }
            return res;
        }
        record_grad(self);
        self.inner.draw_linear_gradient(bounds, start, end, stops)
    }

    fn draw_text(&mut self, position: Point2D, text: &str, style: &TextStyle) -> Result<()> {
        if self.is_suppressed_by_visibility() {
            return Ok(());
        }
        if let Some(r) = self.resolve_override() {
            if r.visible == Some(false) {
                return Ok(());
            }
            let mut modified = style.clone();
            let mut pos = position;
            if let Some(ts) = &r.text_style {
                modified.color = ts.paint;
                modified.font_size = ts.font_size;
                modified.font_family = ts.stack.clone();
                modified.weight = ts.weight;
            }
            if let Some(c) = r.text_color.as_ref().and_then(ColorChannel::fixed_color) {
                modified.color = c;
            }
            if let Some(a) = r
                .text_alpha
                .as_ref()
                .and_then(crate::alpha::AlphaEncoding::get_fixed)
            {
                modified.color = modified.color.with_alpha(a);
            }
            if let Some(fs) = r.font_size {
                modified.font_size = fs;
            }
            if let Some(fam) = &r.family {
                modified.font_family = fam.clone();
            }
            if let Some(w) = r.weight {
                modified.weight = w;
            }
            if let Some(rot) = r.rotation {
                modified.rotation = rot;
            }
            if let Some((dx, dy)) = r.text_offset.or(r.placement_offset) {
                pos.x += dx;
                pos.y -= dy;
            }
            let needs_group = r.opacity.is_some()
                || r.blend.is_some_and(|b| b != BlendMode::Normal)
                || r.isolation == Some(Isolation::Isolate);
            if needs_group {
                self.inner.begin_composite_group(
                    r.opacity.unwrap_or(1.0),
                    r.blend.unwrap_or(BlendMode::Normal),
                    r.isolation.unwrap_or(Isolation::Auto),
                )?;
            }
            let res = self.inner.draw_text(pos, text, &modified);
            if needs_group {
                self.inner.end_composite_group()?;
            }
            return res;
        }
        self.inner.draw_text(position, text, style)
    }

    fn draw_planned_text(
        &mut self,
        mut placement: PlannedTextPlacement,
        plan: &ResolvedTextPlan,
    ) -> Result<()> {
        if self.is_suppressed_by_visibility() {
            return Ok(());
        }
        let rec = self.resolve_override();
        if let Some(ref r) = rec {
            if r.visible == Some(false) {
                return Ok(());
            }
            if let Some(rot) = r.rotation {
                placement.rotation = rot;
            }
            if let Some((dx, dy)) = r.text_offset.or(r.placement_offset) {
                placement.position.x += dx;
                placement.position.y -= dy;
            }
            let needs_color_or_font = r.text_style.is_some()
                || r.text_color.is_some()
                || r.text_alpha.is_some()
                || r.font_size.is_some()
                || r.family.is_some()
                || r.weight.is_some();
            let needs_group = r.opacity.is_some()
                || r.blend.is_some_and(|b| b != BlendMode::Normal)
                || r.isolation == Some(Isolation::Isolate);
            if needs_group {
                self.inner.begin_composite_group(
                    r.opacity.unwrap_or(1.0),
                    r.blend.unwrap_or(BlendMode::Normal),
                    r.isolation.unwrap_or(Isolation::Auto),
                )?;
            }
            let box_w = plan.width().max(4.0);
            let box_h = plan.height().max(4.0);
            let cx = placement.position.x;
            let cy = self.y_css(placement.position.y);
            if let Ok(rect) = Path2D::rect(cx - box_w * 0.5, cy - box_h * 0.5, box_w, box_h) {
                self.record_pick_shape(rect, true, FillRule::NonZero, None, GeometryKind::Text);
            }
            let res = if needs_color_or_font {
                let mut modified = crate::render::backend::planned_text_style(placement, plan)?;
                if let Some(ts) = &r.text_style {
                    modified.color = ts.paint;
                    modified.font_size = ts.font_size;
                    modified.font_family = ts.stack.clone();
                    modified.weight = ts.weight;
                }
                if let Some(c) = r.text_color.as_ref().and_then(ColorChannel::fixed_color) {
                    modified.color = c;
                }
                if let Some(a) = r
                    .text_alpha
                    .as_ref()
                    .and_then(crate::alpha::AlphaEncoding::get_fixed)
                {
                    modified.color = modified.color.with_alpha(a);
                }
                if let Some(fs) = r.font_size {
                    modified.font_size = fs;
                }
                if let Some(fam) = &r.family {
                    modified.font_family = fam.clone();
                }
                if let Some(w) = r.weight {
                    modified.weight = w;
                }
                self.record_drawn_op(DrawOp::Text(PlacedText {
                    placement,
                    plan: plan.clone(),
                }));
                self.inner
                    .draw_text(placement.position, &plan.source, &modified)
            } else {
                self.record_drawn_op(DrawOp::Text(PlacedText {
                    placement,
                    plan: plan.clone(),
                }));
                self.inner.draw_planned_text(placement, plan)
            };
            if needs_group {
                self.inner.end_composite_group()?;
            }
            return res;
        }
        if self.current_tag().is_some_and(|t| !t.is_chrome) {
            self.record_drawn_op(DrawOp::Text(PlacedText {
                placement,
                plan: plan.clone(),
            }));
            let box_w = plan.width().max(4.0);
            let box_h = plan.height().max(4.0);
            let cx = placement.position.x;
            let cy = self.y_css(placement.position.y);
            if let Ok(rect) = Path2D::rect(cx - box_w * 0.5, cy - box_h * 0.5, box_w, box_h) {
                self.record_pick_shape(rect, true, FillRule::NonZero, None, GeometryKind::Text);
            }
        }
        self.inner.draw_planned_text(placement, plan)
    }

    fn draw_rounded_rect(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        r: f64,
        style: &FillStyle,
    ) -> Result<()> {
        if self.is_suppressed_by_visibility() {
            return Ok(());
        }
        let record_rrect = |this: &mut Self, st: &FillStyle| {
            if this.current_tag().is_none_or(|t| t.is_chrome) || w <= 0.0 || h <= 0.0 {
                return;
            }
            let top = this.y_css(y + h);
            let Ok(path) = Path2D::rect(x, top, w, h) else {
                return;
            };
            let stroke = (st.stroke_width > 0.0 && st.stroke.get_alpha() > 0.0).then_some(
                CanonicalSvgStroke {
                    paint: CanonicalSvgPaint::Solid(st.stroke),
                    width: f64::from(st.stroke_width),
                    dasharray: None,
                    dashoffset: 0.0,
                    gap_paint: None,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    miter_limit: 4.0,
                },
            );
            this.record_drawn_op(DrawOp::Path(CanonicalVectorPath {
                svg_d: path.to_svg_d(),
                fill: (st.color.get_alpha() > 0.0).then_some(CanonicalSvgPaint::Solid(st.color)),
                fill_rule: FillRule::NonZero,
                stroke,
            }));
        };
        if let Some(rec) = self.resolve_override() {
            if rec.visible == Some(false) {
                self.record_hidden_tag();
                return Ok(());
            }
            let mut modified = style.clone();
            if let Some(c) = rec.fill_color.as_ref().and_then(ColorChannel::fixed_color) {
                modified.color = c;
            }
            if let Some(a) = rec
                .fill_alpha
                .as_ref()
                .and_then(crate::alpha::AlphaEncoding::get_fixed)
            {
                modified.color = modified.color.with_alpha(a.clamp(0.0, 1.0));
            }
            if let Some(ec) = rec.edge_color.as_ref().and_then(ColorChannel::fixed_color) {
                modified.stroke = ec;
                if modified.stroke_width <= 0.0 {
                    modified.stroke_width = 1.0;
                }
            }
            if let Some(ew) = rec.edge_width {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "FillStyle stroke_width is f32"
                )]
                {
                    modified.stroke_width = ew as f32;
                }
            }
            if matches!(rec.outline, StyleOverride::Disabled) {
                modified.stroke = Color::TRANSPARENT;
                modified.stroke_width = 0.0;
            }
            let needs_group = rec.opacity.is_some()
                || rec.blend.is_some_and(|b| b != BlendMode::Normal)
                || rec.isolation == Some(Isolation::Isolate);
            if needs_group {
                let op = rec.opacity.unwrap_or(1.0);
                let bl = rec.blend.unwrap_or(BlendMode::Normal);
                let iso = rec.isolation.unwrap_or(Isolation::Auto);
                self.inner.begin_composite_group(op, bl, iso)?;
                self.scope_table.push_group(op, bl, iso);
            }
            record_rrect(self, &modified);
            let res = self.inner.draw_rounded_rect(x, y, w, h, r, &modified);
            if needs_group {
                self.scope_table.pop();
                self.inner.end_composite_group()?;
            }
            return res;
        }
        record_rrect(self, style);
        self.inner.draw_rounded_rect(x, y, w, h, r, style)
    }

    fn draw_bracket(&mut self, bracket: &SignificanceBracket, style: &BracketStyle) -> Result<()> {
        if let Some(r) = self.resolve_override() {
            if r.visible == Some(false) {
                return Ok(());
            }
        }
        self.inner.draw_bracket(bracket, style)
    }

    fn draw_planned_bracket(&mut self, call: PlannedSignificanceCall<'_>) -> Result<()> {
        if let Some(r) = self.resolve_override() {
            if r.visible == Some(false) {
                return Ok(());
            }
        }
        self.inner.draw_planned_bracket(call)
    }

    fn end(&mut self) -> Result<()> {
        self.inner.end()
    }
}
