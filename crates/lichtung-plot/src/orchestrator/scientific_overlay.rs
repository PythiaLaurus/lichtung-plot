//! Native scientific overlay preparation, projection mapping, mark measurement,
//! automatic domain/category extraction, and scientific result collection (`B04` / `02` / `01a`).
//!
//! Every compatible single-panel scientific family reuses its exact native `Prepared*`
//! semantics and native `measure_marks` / `measure_overlay_marks` emitter through
//! [`crate::elements::primary_emit::PrimaryOverrideBackend`] — never flattening statistics
//! into ad-hoc authored shapes.

use std::sync::Arc;

pub(crate) mod stat;

use crate::builder::{AddedLayerContent, PlotDescription, ScientificLayer};
use crate::coordinates::space::HostCategoryMap;
use crate::coordinates::{AxisRef, AxisScale, SecondaryAxisKind};
use crate::decorations::legend::discrete::scoped::SUPPRESSED_GUIDES;
use crate::elements::model::LocalEditRecord;
use crate::elements::overlay::{
    facet_mask_for_spec, independent_secondary_auto_bounds, plot_axis_domain_kinds,
    split_mask_for_cols, AxisDomainKind,
};
use crate::elements::primary_emit::{PrimaryOverrideBackend, PrimaryRenderContext};
use crate::elements::ElementScope;
use crate::elements::{ElementQuery, ElementRef, LayerSlot};
use crate::font::canonical::OperationContext;
use crate::layout::fit::PlanError;
use crate::layout::interior::{measure_selected_interior, SelectedMarkPlan};
use crate::layout::{
    AddressRole, Axis, DisplayTick, FacetCell, Layout, PanelPath, Projection, RangeProvenance,
    TickSource,
};
use crate::orchestrator::assignment::{
    AxisDomainAssignment, AxisDomainAssignments, RootPlotAssignmentRef,
};
use crate::orchestrator::registration::{
    select_rows, CategoricalBinding, DisplayExtent, ParentOrders, PlotOccurrenceId,
    PlotRegistration, PlotRegistrationBuild, PlotScopePolicy, PreparedFamily, RowSelection, Scope,
};
use crate::plots::shared_x::prepared::{
    finish_panel, prepare_pair_axes, prepare_panel_axes, prepare_plot_registration,
};
use crate::render::backend::Backend;
use crate::spec::{PlotKind, PlotMeasureContext};
use crate::stats::ScientificResultEntry;
use crate::style::{BlendMode, Isolation};
use crate::text::TextRequestContext;
use crate::theme::{AccentColors, AccentPalette, OpaqueColor, ResolvedTheme};
use crate::{Error, Result};

#[cfg(test)]
thread_local! {
    pub(crate) static SCIENTIFIC_OVERLAY_PREPARATIONS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// One prepared native scientific overlay occurrence owned by its host [`PlotRegistration`].
///
/// Prepared once during `Root::prepare` under the host operation context and reused across
/// automatic domain/category extraction, secondary axis bounds, guide preparation,
/// mark measurement, and [`ScientificResultEntry`] collection.
pub(crate) struct PreparedScientificOverlay<'src> {
    pub(crate) slot: usize,
    pub(crate) target_panels: Vec<PanelPath>,
    pub(crate) registration: PlotRegistration<'src>,
    pub(crate) raw_bounds: [Option<(f64, f64)>; 2],
}

/// Authoritative root-owned preparation outcome for one visible, panel-matching scientific overlay.
pub(crate) enum ScientificOverlaySlot<'src> {
    /// Authored elements sharing a single statistical preparation.
    Stat {
        slot: usize,
        prepared: Box<stat::PreparedStat>,
    },
    /// Matched zero source rows after `source_view`/`split` filtering in this occurrence.
    Empty { slot: usize },
    /// Prepared once under the host operation and ready for all downstream consumers.
    Prepared(Box<PreparedScientificOverlay<'src>>),
}

impl<'src> ScientificOverlaySlot<'src> {
    pub(crate) const fn slot(&self) -> usize {
        match self {
            Self::Empty { slot } | Self::Stat { slot, .. } => *slot,
            Self::Prepared(ov) => ov.slot,
        }
    }

    pub(crate) fn prepared(&self) -> Option<&PreparedScientificOverlay<'src>> {
        match self {
            Self::Empty { .. } | Self::Stat { .. } => None,
            Self::Prepared(ov) => Some(ov),
        }
    }

    pub(crate) fn prepared_mut(&mut self) -> Option<&mut PreparedScientificOverlay<'src>> {
        match self {
            Self::Empty { .. } | Self::Stat { .. } => None,
            Self::Prepared(ov) => Some(ov),
        }
    }
}

pub(crate) fn find_overlay_slot<'a, 'src>(
    overlays: &'a [ScientificOverlaySlot<'src>],
    slot: usize,
) -> Option<&'a ScientificOverlaySlot<'src>> {
    overlays.iter().find(|entry| entry.slot() == slot)
}

pub(crate) fn find_prepared_overlay<'a, 'src>(
    overlays: &'a [ScientificOverlaySlot<'src>],
    slot: usize,
) -> Option<&'a PreparedScientificOverlay<'src>> {
    find_overlay_slot(overlays, slot).and_then(ScientificOverlaySlot::prepared)
}

/// Frozen native scientific mark plan ready for replay inside `AuthoredElementsSnapshot`
/// in exact interleaved `layer_draw_order`.
#[derive(Clone)]
pub(crate) struct MeasuredScientificDraw {
    pub(crate) source: PlotDescription,
    pub(crate) marks: Arc<SelectedMarkPlan>,
    pub(crate) primary_context: PrimaryRenderContext,
    pub(crate) owner: PanelPath,
    pub(crate) layer_group: Option<(f64, BlendMode, Isolation)>,
}

impl std::fmt::Debug for MeasuredScientificDraw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeasuredScientificDraw")
            .field("kind", &self.source.kind())
            .field("mount", &self.primary_context.mount)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl MeasuredScientificDraw {
    pub(super) fn mount(
        &mut self,
        capture: &super::elements_draw::PanelCapture<'_>,
        operation: &OperationContext,
    ) {
        let o = &capture.owner;
        let ctx = &mut self.primary_context;
        ctx.root_id.clone_from(&o.root);
        ctx.ancestors.clone_from(&o.ancestors);
        ctx.placement_id.clone_from(&o.placement);
        ctx.declaring_panel.clone_from(&o.declaring_panel);
        ctx.panel_path.clone_from(capture.active_panel);
        self.owner.clone_from(capture.active_panel);
        let entry = &capture.host.added_layers_spec()[0];
        ctx.mount = capture.host.layer_mount(LayerSlot::Added(entry.slot));
        ctx.layer_name = entry.name().map(Arc::from);
        ctx.pick_collector.clone_from(&operation.pick_collector);
        ctx.drawn_collector.clone_from(&operation.drawn_collector);
    }

    /// Replay the frozen native scientific marks through [`PrimaryOverrideBackend`].
    pub(crate) fn draw(
        &self,
        backend: &mut dyn Backend,
        gaps: Option<&crate::elements::primary_emit::LineGaps>,
    ) -> Result<()> {
        use crate::output::accessibility::capture::{description, Owner};
        let name = match &self.source.payload.series_key {
            crate::elements::LayerKey::Label(key) => {
                let reading = key.reading()?;
                (!reading.missing).then(|| Arc::from(reading.text))
            }
            _ => self.primary_context.layer_name.clone(),
        };
        backend.semantic_owner(Some(Owner::Overlay {
            layer: self.primary_context.mount.layer_slot(),
            name,
            alt: description(self.source.alt_text.provided())?,
        }))?;
        if let Some((opacity, blend, isolation)) = self.layer_group {
            backend.begin_composite_group(opacity, blend, isolation)?;
        }
        // Bottom-up marks are converted to CSS at emission. Use the accepted
        // height for captured paths and row batches, just like the paint backend.
        let mut placed;
        let mut context = &self.primary_context;
        if context.mount.layer_slot().is_none() {
            let size = context
                .drawn_collector
                .lock()
                .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?
                .placement_size;
            if let Some(size) = size {
                placed = context.clone();
                placed.root_size = size;
                context = &placed;
            }
        }
        if let Some(name) = &context.layer_name {
            backend.declaration(Some(&Arc::new(crate::render::backend::Declaration {
                panel: context.panel_path.clone(),
                layer: context.mount.layer_slot(),
                ordinal: None,
                name: name.clone(),
            })))?;
        }
        let mut wrapped =
            PrimaryOverrideBackend::new(backend, &self.source, context).with_line_gaps(gaps);
        let drawn = self.marks.draw(&self.owner, &self.source, &mut wrapped);
        wrapped.finish();
        if context.layer_name.is_some() {
            backend.declaration(None)?;
        }
        if self.layer_group.is_some() {
            backend.end_composite_group()?;
        }
        backend.semantic_owner(None)?;
        drawn
    }
}

/// Resolve the effective appearance for `sci`:
/// - Explicit `.theme(...)` on `sci.source` stays strictly owned by the overlaid layer.
/// - Default / context `default_theme` was stripped on attachment so un-themed layers
///   inherit `host_appearance`.
/// - When `sci.color_offset > 0` and the layer carries no explicit theme, color mapping,
///   hue, series, or fixed color override, rotate default accents so single-series overlays
///   remain visually distinct without flattening styling.
pub(crate) fn resolve_overlay_appearance(
    sci: &ScientificLayer,
    host_appearance: &ResolvedTheme,
) -> Result<ResolvedTheme> {
    let panel_theme = sci.source_view.as_ref().and_then(|cell| {
        sci.source
            .payload
            .panel_themes
            .get(&crate::layout::PanelPath::root().facet(cell.clone()))
    });
    if let Some(explicit) = panel_theme.or_else(|| sci.source.theme_spec()) {
        return explicit.resolve();
    }
    let mut appearance = host_appearance.clone();
    let unstyled_single_series = sci.color_offset > 0
        && !sci.from_read_element
        && sci.source.point_color_spec().is_none()
        && sci.source.hue_col().is_none()
        && sci.source.payload.series.is_none()
        && sci.source.categorical_color_scale_spec().is_none()
        && sci.source.continuous_color_scale_spec().is_none()
        && sci.source.beeswarm_fixed_color().is_none()
        && sci.source.input_ref().continuous_color().is_none()
        && sci.source.input_ref().required_series().is_none();
    if unstyled_single_series {
        let palette = appearance.marks.get_accents();
        let seeds = palette.seeds();
        if !seeds.is_empty() {
            let count = seeds.len().max(sci.color_offset.saturating_add(1)).max(6);
            let resolved = AccentColors::resolve(palette, count)?;
            let mut rotated = Vec::with_capacity(count);
            for i in 0..count {
                let (r, g, b) = resolved.color((i + sci.color_offset) % count)?;
                rotated.push(OpaqueColor::rgb(r, g, b));
            }
            appearance.set_rotated_accents(AccentPalette::new(rotated)?);
        }
    }
    Ok(appearance)
}

/// Build the native [`RowSelection`] combining `source_view` (if faceted source) and
/// `split`/`split_col` (or an explicit `row_mask`). Returns `Ok(None)` when zero rows match
/// (meaning the layer is validly empty in this facet panel).
pub(crate) fn build_row_selection(
    sci: &ScientificLayer,
    active_facet: Option<&FacetCell>,
    explicit_mask: Option<&[bool]>,
) -> Result<Option<RowSelection>> {
    let source_mask = match (sci.source.facet_spec(), sci.source_view.as_ref()) {
        (Some(spec), Some(cell)) => Some(facet_mask_for_spec(spec, cell)),
        _ => None,
    };
    let split_mask = if explicit_mask.is_some() {
        None
    } else {
        active_facet
            .and_then(|cell| split_mask_for_cols(sci.split.as_ref(), sci.split_col.as_ref(), cell))
    };
    let effective_split = explicit_mask.or(split_mask.as_deref());
    let inherited = sci.source.payload.overlay_row_mask.as_deref();
    if inherited.is_none() && source_mask.is_none() && effective_split.is_none() {
        return Ok(Some(RowSelection::Full));
    }
    let n = sci.source.input_ref().len();
    let mut input_slots = Vec::new();
    for i in 0..n {
        let keep_src = source_mask
            .as_deref()
            .is_none_or(|m| m.get(i).copied().unwrap_or(false));
        let keep_split = effective_split.is_none_or(|m| m.get(i).copied().unwrap_or(false));
        if keep_src && keep_split && inherited.is_none_or(|m| m.get(i) == Some(&true)) {
            input_slots.push(i);
        }
    }
    if input_slots.is_empty() {
        return Ok(None);
    }
    Ok(Some(select_rows(&sci.source, input_slots)?))
}

fn build_overlay_scope(
    host_scope: &Scope,
    host_secondary_temporal: &std::collections::HashMap<
        AxisRef,
        crate::coordinates::time::PreparedTemporalAxis,
    >,
    sci: &ScientificLayer,
    entry_slot: usize,
    source: &PlotDescription,
    rows: RowSelection,
) -> Result<Scope> {
    let mut numeric_owner = host_scope.numeric_owner.try_copy()?;
    numeric_owner.kind = Some(source.kind());
    numeric_owner.layer_slot = LayerSlot::Added(entry_slot);
    numeric_owner.alpha_guide = None;
    numeric_owner.matrix_variable = None;
    let mut axis_numeric_owner = host_scope.axis_numeric_owner.try_copy()?;
    axis_numeric_owner.kind = Some(source.kind());
    axis_numeric_owner.layer_slot = LayerSlot::Added(entry_slot);
    axis_numeric_owner.alpha_guide = None;
    axis_numeric_owner.matrix_variable = None;
    let slot_u32 = u32::try_from(entry_slot)
        .map_err(|_| Error::Render(format!("added layer slot {entry_slot} exceeds u32").into()))?;
    let resolve_temporal = |assigned: Option<&AxisRef>, side: usize| {
        if let Some(sec @ AxisRef::Secondary { .. }) = assigned {
            host_secondary_temporal.get(sec).cloned()
        } else {
            host_scope.temporal_axes[side].clone()
        }
    };
    let temporal_axes = [
        resolve_temporal(sci.x_axis.as_ref(), 0),
        resolve_temporal(sci.y_axis.as_ref(), 1),
    ];
    Ok(Scope {
        id: PlotOccurrenceId {
            root: host_scope.id.root.clone(),
            slot: host_scope.id.slot,
            layer_slot: Some(entry_slot),
        },
        address: host_scope.address.child(AddressRole::MarkLayer, slot_u32)?,
        panel_prefix: host_scope.panel_prefix.clone(),
        canvas_slot: host_scope.canvas_slot,
        inset_partition: host_scope.inset_partition,
        occurrence: host_scope.occurrence.clone(),
        numeric_owner,
        axis_numeric_owner,
        rows,
        // A host switch covers every participating layer without editing
        // the independent declaration or its selected rows.
        facet_shrink: host_scope.facet_shrink.or(source.facet_shrink),
        render_name: host_scope.render_name.clone(),
        temporal_axes,
        scales: host_scope.scales.for_added_slot(entry_slot, source),
    })
}

/// Collect exact `i128` temporal domain, display zone, and effective explicit window for one
/// primary axis (`side`: `0 = X`, `1 = Y`) across `source` and all eligible attached
/// `Authored` and `Scientific` layers before any floating conversion.
#[expect(
    clippy::too_many_lines,
    reason = "collects host, panel-local axis_in overrides, authored columns, and scientific overlays cohesively"
)]
pub(crate) fn collect_primary_temporal_domain(
    source: &PlotDescription,
    side: usize,
    host_rows: Option<&RowSelection>,
    facet_cell: Option<&FacetCell>,
    panel_path: Option<&PanelPath>,
    overlays: &[ScientificOverlaySlot<'_>],
) -> Result<(
    crate::coordinates::time::TemporalDomainCollector,
    Option<(i128, i128)>,
)> {
    use crate::coordinates::time::TemporalDomainCollector;
    let is_x = side == 0;
    let axis_name = if is_x { "x-axis" } else { "y-axis" };
    let spec = if is_x {
        source.x_axis_spec()
    } else {
        source.y_axis_spec()
    };
    let mut collector = TemporalDomainCollector::default();
    if let Some(values) = source.temporal_axis_values(is_x) {
        let selected = host_rows.and_then(RowSelection::selected).map(|(s, _)| s);
        let _ = collector.observe_axis_values(values, selected, None, true, axis_name)?;
    } else if source.kind() == PlotKind::Drawing {
        if let Some(win) = &spec.temporal_window {
            collector.observe_kind(win.kind(), axis_name)?;
        }
        if let Some(ticks) = &spec.temporal_exact_ticks {
            if let Some(k) = ticks.first().and_then(|t| t.position.temporal_kind()) {
                collector.observe_kind(k, axis_name)?;
            }
        }
    }
    let default_path = PanelPath::root();
    let active_path = panel_path.unwrap_or(&default_path);
    let is_composite_host = matches!(source.kind(), PlotKind::Marginal | PlotKind::Matrix);
    let target_axis = if is_x { AxisRef::X } else { AxisRef::Y };
    let host_accepts_temporal = collector.kind.is_some() || source.kind() == PlotKind::Drawing;
    for entry in source.added_layers_spec() {
        if !entry.visible() {
            continue;
        }
        if !is_composite_host && (facet_cell.is_some() || panel_path.is_some()) {
            if let Some(target) = entry.content.facet_target() {
                if !target.matches_panel(facet_cell, active_path) {
                    continue;
                }
            }
        }
        match &entry.content {
            AddedLayerContent::Authored(layer) => {
                for layer in stat::views(overlays, entry.slot, layer) {
                    let row_mask = layer.row_mask(facet_cell);
                    layer.visit_axis_values(is_x, &target_axis, |col, include_bounds| {
                    if let Some(tk) = col.temporal_kind() {
                        if !host_accepts_temporal {
                            return Err(Error::Data(
                                format!(
                                    "{axis_name}: cannot add {} authored data onto a non-temporal host axis (assign an independent secondary axis instead)",
                                    tk.label()
                                )
                                .into(),
                            ));
                        }
                        let _ = collector.observe_axis_values(
                            col,
                            None,
                            row_mask.as_deref(),
                            include_bounds,
                            axis_name,
                        )?;
                    }
                    Ok(())
                })?;
                }
            }
            AddedLayerContent::Scientific(sci) if host_accepts_temporal => {
                let assigned = if is_x {
                    entry.content.x_axis()
                } else {
                    entry.content.y_axis()
                };
                if matches!(assigned, Some(AxisRef::Secondary { .. })) {
                    continue;
                }
                let include_bounds = if is_x {
                    entry.content.domain_use().includes_x()
                } else {
                    entry.content.domain_use().includes_y()
                };
                if let Some(values) = sci.source.temporal_axis_values(is_x) {
                    if let Some(ov_rows) = build_row_selection(sci, facet_cell, None)? {
                        let selected = ov_rows.selected().map(|(s, _)| s);
                        let _ = collector.observe_axis_values(
                            values,
                            selected,
                            None,
                            include_bounds,
                            axis_name,
                        )?;
                    }
                }
            }
            AddedLayerContent::Scientific(_) => {}
        }
    }
    let mut explicit_window = source.validate_primary_temporal_spec(side, collector.kind)?;
    if let Some(kind) = collector.kind {
        let target_axis = if is_x { AxisRef::X } else { AxisRef::Y };
        if panel_path.is_some() || facet_cell.is_some() {
            for (target, axis, edit) in source.local_axis_overrides_spec() {
                if *axis != target_axis || !target.matches_panel(facet_cell, active_path) {
                    continue;
                }
                if edit.patch.window_auto {
                    explicit_window = None;
                } else if let Some(tw) = &edit.temporal_window {
                    if tw.kind() != kind {
                        return Err(Error::Data(
                            format!(
                                "axis_in temporal window kind {} does not match axis kind {}",
                                tw.kind().label(),
                                kind.label()
                            )
                            .into(),
                        ));
                    }
                    tw.validate(axis_name)?;
                    explicit_window = Some(tw.exact_pair());
                }
            }
        }
    }
    Ok((collector, explicit_window))
}

type CollectedTemporal = (
    crate::coordinates::time::TemporalDomainCollector,
    Option<(i128, i128)>,
);

pub(crate) fn collect_secondary_temporal_domain(
    source: &PlotDescription,
    sec: &crate::coordinates::SecondaryAxis,
    index: usize,
    facet_cell: Option<&FacetCell>,
    panel_path: &PanelPath,
    overlays: &[ScientificOverlaySlot<'_>],
) -> Result<(
    crate::coordinates::time::TemporalDomainCollector,
    Option<(i128, i128)>,
)> {
    use crate::coordinates::time::TemporalDomainCollector;
    let mut collector = TemporalDomainCollector::default();
    let eff = source.effective_secondary_axis_cow(sec, index, facet_cell, panel_path)?;
    if !matches!(eff.kind(), SecondaryAxisKind::Independent) {
        return Ok((collector, None));
    }
    let side = eff.side();
    let horiz = side.is_horizontal();
    let axis_ref = AxisRef::Secondary { side, index };
    let axis_name = format!("secondary axis {side:?}[{index}]");
    let opts = eff.get_options();
    if let Some(win) = &opts.temporal_window {
        collector.observe_kind(win.kind(), &axis_name)?;
    }
    if let Some(ticks) = &opts.temporal_exact_ticks {
        if let Some(k) = ticks.first().and_then(|t| t.position.temporal_kind()) {
            collector.observe_kind(k, &axis_name)?;
        }
    }
    let is_composite_host = matches!(source.kind(), PlotKind::Marginal | PlotKind::Matrix);
    for entry in source.added_layers_spec() {
        if !entry.visible() {
            continue;
        }
        if !is_composite_host && facet_cell.is_some() {
            if let Some(target) = entry.content.facet_target() {
                if !target.matches_panel(facet_cell, panel_path) {
                    continue;
                }
            }
        }
        match &entry.content {
            AddedLayerContent::Authored(layer) => {
                for layer in stat::views(overlays, entry.slot, layer) {
                    let row_mask = layer.row_mask(facet_cell);
                    layer.visit_axis_values(horiz, &axis_ref, |col, include_bounds| {
                        let _ = collector.observe_axis_values(
                            col,
                            None,
                            row_mask.as_deref(),
                            include_bounds,
                            &axis_name,
                        )?;
                        Ok(())
                    })?;
                }
            }
            AddedLayerContent::Scientific(sci) => {
                let assigned = if horiz {
                    entry.content.x_axis()
                } else {
                    entry.content.y_axis()
                };
                if assigned != Some(&axis_ref) {
                    continue;
                }
                let include_bounds = if horiz {
                    entry.content.domain_use().includes_x()
                } else {
                    entry.content.domain_use().includes_y()
                };
                if let Some(values) = sci.source.temporal_axis_values(horiz) {
                    if let Some(ov_rows) = build_row_selection(sci, facet_cell, None)? {
                        let selected = ov_rows.selected().map(|(s, _)| s);
                        let _ = collector.observe_axis_values(
                            values,
                            selected,
                            None,
                            include_bounds,
                            &axis_name,
                        )?;
                    }
                }
            }
        }
    }
    let explicit_window = match (&collector.kind, &opts.temporal_window) {
        (Some(kind), Some(win)) => {
            if win.kind() != *kind {
                return Err(Error::Data(
                    format!(
                        "{axis_name}: {} limits do not match {} axis",
                        win.kind().label(),
                        kind.label()
                    )
                    .into(),
                ));
            }
            win.validate(&axis_name)?;
            Some(win.exact_pair())
        }
        _ => None,
    };
    if let (Some(kind), Some(policy)) = (collector.kind, &opts.time_generation) {
        policy.validate_for(kind, &axis_name)?;
    }
    Ok((collector, explicit_window))
}

pub(crate) fn secondary_refs(source: &PlotDescription) -> impl Iterator<Item = AxisRef> + '_ {
    let mut counts = [0_usize; 4];
    source.secondary_axes_spec().iter().map(move |sec| {
        use crate::coordinates::AxisSide;
        let side = sec.side();
        let bucket = match side {
            AxisSide::Top => 0,
            AxisSide::Right => 1,
            AxisSide::Bottom => 2,
            AxisSide::Left => 3,
        };
        let index = counts[bucket];
        counts[bucket] += 1;
        AxisRef::Secondary { side, index }
    })
}

fn visit_secondary_temporal(
    panel: &PlotRegistrationBuild<'_>,
    mut visit: impl FnMut(AxisRef, CollectedTemporal) -> Result<()>,
) -> Result<()> {
    if panel.source.secondary_axes_spec().is_empty() {
        return Ok(());
    }
    let path = panel.scope.local_panel_path();
    for (sec, axis) in panel
        .source
        .secondary_axes_spec()
        .iter()
        .zip(secondary_refs(panel.source))
    {
        crate::operation::check()?;
        let AxisRef::Secondary { index, .. } = axis else {
            unreachable!()
        };
        let domain = collect_secondary_temporal_domain(
            panel.source,
            sec,
            index,
            panel.scope.numeric_owner.original_facet.as_ref(),
            &path,
            &panel.scientific_overlays,
        )?;
        if domain.0.kind.is_some() {
            visit(axis, domain)?;
        }
    }
    Ok(())
}
pub(crate) fn unify_plot_temporal_axes(
    panels: &mut [PlotRegistrationBuild<'_>],
    composition: &crate::orchestrator::root::PreparedComposition,
    frame: Option<&crate::animation::FrameTraining>,
) -> Result<()> {
    let partition = 0..panels.len();
    let partitions = if matches!(
        composition,
        crate::orchestrator::root::PreparedComposition::Facets(_)
    ) {
        std::slice::from_ref(&partition)
    } else {
        &[]
    };
    unify_temporal_axes(panels, std::iter::empty(), partitions, frame)
}

/// Apply the partition's fixed axes and empty-domain fallback before
/// combining the resulting local observations across Canvas mounts.
fn pool_partition(
    collected: &mut CanvasTemporal,
    panels: &[PlotRegistrationBuild<'_>],
) -> Result<()> {
    let source = panels[0].source;
    let shared = source.facet_scales_spec().shared();
    for axis in [AxisRef::X, AxisRef::Y]
        .into_iter()
        .chain(secondary_refs(source))
    {
        let (side, primary) = match &axis {
            AxisRef::X => (0, true),
            AxisRef::Y => (1, true),
            AxisRef::Secondary { side, .. } => (usize::from(!side.is_horizontal()), false),
            AxisRef::Floating(_) => unreachable!(),
        };
        let mut pooled = crate::coordinates::time::TemporalDomainCollector::default();
        for panel in panels {
            crate::operation::check()?;
            if let Some((local, _)) = collected.get(&(panel.scope.id.slot, axis.clone())) {
                pooled.merge_from(local, true, ["x-axis", "y-axis"][side])?;
            }
        }
        if pooled.kind.is_none() {
            continue;
        }
        for panel in panels {
            crate::operation::check()?;
            let key = (panel.scope.id.slot, axis.clone());
            if let Some((local, window)) = collected.get_mut(&key) {
                if shared[side] || local.bounds.is_none() && (primary || window.is_none()) {
                    local.clone_from(&pooled);
                }
            } else if primary {
                collected.try_reserve(1).map_err(|error| {
                    Error::Render(format!("facet temporal sources: {error}").into())
                })?;
                collected.insert(key, (pooled.clone(), None));
            }
        }
    }
    Ok(())
}

// Temporal members must use the same origin and divisor *before* their
// observations and scientific overlays are projected. Keep only temporal
// declarations keyed by the registered occurrence; numeric panels need no entries.
type CanvasTemporal = std::collections::HashMap<(usize, AxisRef), CollectedTemporal>;

pub(crate) fn unify_temporal_axes<'a>(
    panels: &mut [PlotRegistrationBuild<'_>],
    groups: impl Iterator<Item = (&'a AxisRef, &'a [PlotOccurrenceId], &'a [PlotOccurrenceId])>,
    partitions: &[std::ops::Range<usize>],
    frame: Option<&crate::animation::FrameTraining>,
) -> Result<()> {
    let mut collected = CanvasTemporal::new();
    let mut populations = stat::Populations::new(partitions);
    for index in 0..panels.len() {
        populations.prepare_panel(panels, index)?;
        let panel = &mut panels[index];
        let index = panel.scope.id.slot;
        let path = panel.scope.local_panel_path();
        let mut insert = |axis, domain: CollectedTemporal| -> Result<()> {
            if domain.0.kind.is_some() {
                collected.try_reserve(1).map_err(|error| {
                    Error::Render(format!("Canvas temporal sources: {error}").into())
                })?;
                collected.insert((index, axis), domain);
            }
            Ok(())
        };
        for (side, axis) in [AxisRef::X, AxisRef::Y].into_iter().enumerate() {
            crate::operation::check()?;
            insert(
                axis,
                collect_primary_temporal_domain(
                    panel.source,
                    side,
                    Some(&panel.scope.rows),
                    panel.scope.numeric_owner.original_facet.as_ref(),
                    Some(&path),
                    &panel.scientific_overlays,
                )?,
            )?;
        }
        visit_secondary_temporal(panel, insert)?;
    }
    if collected.is_empty() {
        return Ok(());
    }
    for partition in partitions {
        pool_partition(&mut collected, &panels[partition.clone()])?;
    }
    if let Some(frame) = frame {
        for panel in panels.iter() {
            for axis in [AxisRef::X, AxisRef::Y]
                .into_iter()
                .chain(secondary_refs(panel.source))
            {
                if let Some(local) = collected.get_mut(&(panel.scope.id.slot, axis.clone())) {
                    frame.pool_time(panel, axis, local)?;
                }
            }
        }
    }
    for (axis, members, readers) in groups {
        pool_temporal(&mut collected, axis, members, readers)
            .map_err(|err| crate::canvas::range_context(panels, members, axis, err))?;
    }
    // Install in panel/declaration order so diagnostics are deterministic.
    for panel in panels {
        let index = panel.scope.id.slot;
        for (side, axis) in [AxisRef::X, AxisRef::Y].into_iter().enumerate() {
            let Some((domain, window)) = collected.remove(&(index, axis)) else {
                continue;
            };
            let prepared = domain.build(window)?.expect("temporal source");
            let spec = crate::orchestrator::registration::PrimaryInput::new(
                [panel.source.x_axis_spec(), panel.source.y_axis_spec()][side],
                panel.canvas_axes[side].as_ref(),
            )
            .spec;
            if let Some(ticks) = spec.temporal_exact_ticks.as_deref() {
                prepared.check_exact_ticks(
                    ticks,
                    prepared.exact_bounds(),
                    ["x-axis", "y-axis"][side],
                )?;
            }
            panel.scope.temporal_axes[side] = Some(prepared);
        }
        for axis in secondary_refs(panel.source) {
            let Some((domain, window)) = collected.remove(&(index, axis.clone())) else {
                continue;
            };
            let prepared = domain.build(window)?.expect("temporal source");
            panel.secondary_temporal.try_reserve(1).map_err(|error| {
                Error::Render(format!("Canvas secondary temporal sources: {error}").into())
            })?;
            panel.secondary_temporal.insert(axis, prepared);
        }
    }
    Ok(())
}

fn pool_temporal(
    collected: &mut CanvasTemporal,
    axis: &AxisRef,
    members: &[PlotOccurrenceId],
    readers: &[PlotOccurrenceId],
) -> Result<()> {
    let mut pooled = crate::coordinates::time::TemporalDomainCollector::default();
    let mut explicit = None;
    let mut numeric = false;
    for member in members {
        let index = member.slot;
        crate::operation::check()?;
        let Some((domain, window)) = collected.get(&(index, axis.clone())) else {
            numeric = true;
            continue;
        };
        if let (Some(a), Some(b)) = (pooled.duration_unit, domain.duration_unit) {
            if a != b {
                return Err(Error::Data(
                    format!("canvas range group for {axis:?} has conflicting duration units")
                        .into(),
                ));
            }
        }
        pooled.merge_from(domain, false, "Canvas range group")?;
        if let Some(bounds) = window {
            if explicit.is_some_and(|prev| prev != *bounds) {
                return Err(Error::Data(
                    format!(
                        "canvas range group for {axis:?} has conflicting explicit temporal limits"
                    )
                    .into(),
                ));
            }
            explicit = Some(*bounds);
        }
    }
    // Detail plots consume the exact context domain before conversion,
    // without contributing their bounds or inheriting its display zone.
    for reader in readers {
        crate::operation::check()?;
        let key = (reader.slot, axis.clone());
        if let Some((domain, window)) = collected.get_mut(&key) {
            if domain.kind != pooled.kind {
                return Err(Error::Data(
                    format!("zoom {axis:?} axis kinds differ").into(),
                ));
            }
            domain.bounds = pooled.bounds;
            domain.duration_unit = pooled.duration_unit;
            *window = explicit;
        } else if pooled.kind.is_some() {
            return Err(Error::Data(
                format!("zoom {axis:?} axis kinds differ").into(),
            ));
        }
    }
    if pooled.kind.is_none() {
        return Ok(());
    }
    if numeric {
        return Err(Error::Data(
            format!("canvas range group for {axis:?} cannot mix numeric and temporal axes").into(),
        ));
    }
    for member in members {
        let index = member.slot;
        if let Some((domain, window)) = collected.get_mut(&(index, axis.clone())) {
            // Zone is a member's display choice, never a source of instants.
            domain.bounds = pooled.bounds;
            domain.duration_unit = pooled.duration_unit;
            *window = explicit;
        }
    }
    Ok(())
}
fn extract_raw_bounds(
    source: &PlotDescription,
    panel: &PlotRegistrationBuild<'_>,
) -> [Option<(f64, f64)>; 2] {
    let kinds = plot_axis_domain_kinds(source);
    let windows = [source.x_axis_spec(), source.y_axis_spec()]
        .map(|spec| spec.window.map(crate::layout::RawWindow::pair));
    let mut out = [None, None];
    for (side, slot) in out.iter_mut().enumerate() {
        if kinds[side].is_categorical() {
            continue;
        }
        if panel.scope.facet_shrink.is_some() {
            // The destination scale owns the margin. A donor's linear padding
            // can be invalid on a logarithmic host even for positive marks.
            *slot = panel
                .family
                .as_ref()
                .and_then(|family| family.statistical_extent(side));
            if slot.is_some() {
                continue;
            }
        }
        let pair: Option<(f64, f64)> = match panel.family.as_ref() {
            Some(PreparedFamily::Density(marks)) => marks.ranges(windows).ok().map(|r| r[side]),
            Some(PreparedFamily::Qq(marks)) => marks.ranges(windows).ok().map(|r| r[side]),
            _ => panel
                .axes
                .as_ref()
                .and_then(crate::orchestrator::registration::PreparedAxesOwner::coordinate)
                .and_then(|c| c.sources()[side].base_seed)
                .map(DisplayExtent::pair),
        };
        if let Some((lo, hi)) = pair {
            include_bound(slot, lo);
            include_bound(slot, hi);
        }
    }
    if let Some(band) = source.payload.line_band.as_ref() {
        let selected = panel.scope.rows.selected().map(|(slots, _)| slots);
        let push_row = |acc: &mut Option<(f64, f64)>, row: usize| {
            if let Some(lo) = band.lower().get(row).flatten() {
                include_bound(acc, lo);
            }
            if let Some(hi) = band.upper().get(row).flatten() {
                include_bound(acc, hi);
            }
        };
        if let Some(slots) = selected {
            for &row in slots {
                push_row(&mut out[1], row);
            }
        } else {
            let len = band.lower().len().min(band.upper().len());
            for row in 0..len {
                push_row(&mut out[1], row);
            }
        }
    }
    out
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "single-pass native scientific overlay registration covering Stage 1 family prep, unpadded bounds, Stage 2 axis prep, and guide prep"
)]
fn prepare_overlay_registration<'src>(
    entry_slot: usize,
    host_scope: &Scope,
    host_secondary_temporal: &std::collections::HashMap<
        AxisRef,
        crate::coordinates::time::PreparedTemporalAxis,
    >,
    sci: &'src ScientificLayer,
    target_panels: Vec<PanelPath>,
    appearance: ResolvedTheme,
    destination: Option<&ResolvedTheme>,
    rows: RowSelection,
    operation: &OperationContext,
    background: Option<crate::theme::CategoricalBackgrounds>,
    channel_guides_visible: bool,
) -> Result<PreparedScientificOverlay<'src>> {
    #[cfg(test)]
    SCIENTIFIC_OVERLAY_PREPARATIONS.with(|count| count.set(count.get() + 1));

    let source = &sci.source;
    source.validate_value_alignment()?;
    source.validate_channel_configuration(source.kind())?;
    source.configured_source_rows()?;
    let mut scope = build_overlay_scope(
        host_scope,
        host_secondary_temporal,
        sci,
        entry_slot,
        source,
        rows,
    )?;
    scope
        .scales
        .install_local_continuous(source, &appearance, destination)?;
    let row_source = crate::data::source::RowSourceContext::new(source, &scope, operation);
    row_source.check(source, &scope, operation)?;
    let mut policy = PlotScopePolicy::for_source(source, None);
    policy.discrete_guide_use = crate::decorations::legend::discrete::scoped::GuideUse::Hidden;
    let mut panel = PlotRegistrationBuild {
        canvas_axes: Default::default(),
        source,
        scope,
        row_source,
        policy,
        appearance,
        parent_orders: ParentOrders::default(),
        categorical: CategoricalBinding::for_source(source),
        family: None,
        axes: None,
        guide: None,
        scientific_overlays: Vec::new(),
        shared_secondary_ranges: std::collections::HashMap::new(),
        secondary_auto_ranges: std::collections::HashMap::new(),
        secondary_temporal: std::collections::HashMap::new(),
    };
    let shared_cat = panel.scope.scales.primary_categorical_scale_arc().cloned();
    let shared_order = panel.scope.scales.primary_categorical_order().cloned();
    let shared_auxiliary = panel.scope.scales.primary_categorical_auxiliary_cue();
    if let Some(binding) = panel.categorical.as_mut() {
        binding.install_shared(shared_cat, shared_order, shared_auxiliary);
    }
    crate::scales::resolve::install_facet_channels(source, &mut panel.scope)?;
    match source.kind() {
        PlotKind::Scatter => {
            let data = panel.data(operation)?;
            let (marks, ranges) = crate::plots::scatter::PreparedScatter::new(source, data)?;
            panel.axes = Some(prepare_pair_axes(&panel, ranges.map(Some), [None, None])?);
            panel.family = Some(PreparedFamily::Scatter(marks));
        }
        PlotKind::Line | PlotKind::Trajectory | PlotKind::LinePath => {
            let data = panel.data(operation)?;
            let (marks, ranges, conditions, hues) = crate::plots::line::PreparedLine::new(
                source,
                data,
                None,
                panel
                    .parent_orders
                    .collectives
                    .as_deref()
                    .map(Vec::as_slice),
            )?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(
                &panel,
                ranges.map(Some),
                [conditions, None],
            )?);
            panel.family = Some(PreparedFamily::Line {
                kind: source.kind(),
                marks,
            });
        }
        PlotKind::Table | PlotKind::Marginal | PlotKind::Matrix | PlotKind::Drawing => {
            return Err(Error::Data(
                format!(
                    "scientific overlay layer expected a single-panel scientific family, got {}",
                    source.kind().name()
                )
                .into(),
            ));
        }
        _ => {
            prepare_plot_registration(&mut panel, operation)?;
        }
    }
    let raw_bounds = extract_raw_bounds(source, &panel);
    prepare_panel_axes(&mut panel, false)?;
    finish_panel(&mut panel, operation)?;
    // A mounted layer's native discrete legend is suppressed, but its
    // independent channel key is placed by the host.
    crate::orchestrator::registration::prepare_panel_categorical_colors_over(
        &mut panel,
        operation,
        background,
        channel_guides_visible,
    )?;
    let guide = crate::layout::interior::guide::prepare_guide_contribution(
        source,
        &panel.scope,
        &panel.policy,
        panel.family.as_ref().expect("prepared family").as_ref(),
        panel.axes.as_ref().expect("prepared axes"),
        panel.categorical.as_ref(),
        &panel.parent_orders,
        &panel.appearance,
        &[],
        operation,
        None,
    )?;
    let family = panel
        .family
        .ok_or_else(|| Error::Render("prepared overlay family is missing".into()))?;
    let registration = PlotRegistration {
        native_lines: super::elements_draw::NativePartitions::default(),
        source: panel.source,
        scope: panel.scope,
        row_source: panel.row_source,
        policy: panel.policy,
        appearance: panel.appearance,
        parent_orders: panel.parent_orders,
        categorical: panel.categorical,
        axes: panel.axes.expect("completed overlay axes"),
        family,
        guide,
        scientific_overlays: Vec::new(),
        shared_secondary_ranges: std::collections::HashMap::new(),
        secondary_auto_ranges: std::collections::HashMap::new(),
        secondary_temporal: std::collections::HashMap::new(),
        fixed_raw_windows: None,
    };
    Ok(PreparedScientificOverlay {
        slot: entry_slot,
        target_panels,
        registration,
        raw_bounds,
    })
}

/// Prepare every visible, panel-matching native [`ScientificLayer`] attached to `panel`
/// exactly once under the host operation context, propagating all validation errors.
pub(crate) fn prepare_panel_scientific_overlays(
    panel: &mut PlotRegistrationBuild<'_>,
    operation: &OperationContext,
) -> Result<()> {
    let added = panel.source.added_layers_spec();
    if added.is_empty() {
        return Ok(());
    }
    let host_panel = panel.scope.panel_path();
    let facet_cell = panel.scope.numeric_owner.original_facet.as_ref();
    let is_composite_host = matches!(panel.source.kind(), PlotKind::Marginal | PlotKind::Matrix);
    // Statistical coordinates already participated in time-axis training.
    // Interleave their frozen results with the native overlay registrations.
    let mut statistics = std::mem::take(&mut panel.scientific_overlays)
        .into_iter()
        .peekable();
    let mut overlays = Vec::new();
    crate::data::source::reserve_source(&mut overlays, statistics.len())?;
    for entry in added {
        if let Some(stat) = statistics.next_if(|stat| stat.slot() == entry.slot) {
            overlays.push(stat);
            continue;
        }
        let AddedLayerContent::Scientific(sci) = &entry.content else {
            continue;
        };
        if !sci.visible {
            continue;
        }
        let target_panels = if is_composite_host {
            match &sci.facet_target {
                Some(crate::elements::ViewTarget::Members(paths)) => paths
                    .iter()
                    .map(|p| {
                        let mut steps = host_panel.steps().to_vec();
                        steps.extend_from_slice(p.steps());
                        PanelPath::from_steps(&steps)
                    })
                    .collect(),
                _ => vec![host_panel.clone()],
            }
        } else {
            if let Some(target) = &sci.facet_target {
                if !target.matches_panel(facet_cell, &panel.scope.local_panel_path()) {
                    continue;
                }
            }
            vec![host_panel.clone()]
        };
        let Some(rows) = build_row_selection(sci, facet_cell, None)? else {
            overlays.push(ScientificOverlaySlot::Empty { slot: entry.slot });
            continue;
        };
        let appearance = resolve_overlay_appearance(sci, &panel.appearance)?;
        // Composite, heatmap and authored drawing hosts do not provide one known
        // structural panel for the entire overlay.
        let background = (!is_composite_host
            && !panel.source.has_element_root()
            && !sci.from_read_element
            && !matches!(
                panel.source.kind(),
                PlotKind::Drawing | PlotKind::Table | PlotKind::Heatmap
            ))
        .then(|| panel.appearance.categorical_backgrounds())
        .flatten();
        let channel_guides_visible = sci.source.kind() == PlotKind::Scatter
            && crate::orchestrator::registration::channel_guides_visible(panel)
            && !matches!(entry.content.layer_key(), crate::elements::LayerKey::Hidden)
            && sci.source.legend_policy_spec() != crate::guides::LegendPolicy::Hidden;
        let destination = (panel.source.kind() != PlotKind::Heatmap
            && panel.source.payload.element_overrides.is_empty())
        .then_some(&panel.appearance);
        let prepared = prepare_overlay_registration(
            entry.slot,
            &panel.scope,
            &panel.secondary_temporal,
            sci,
            target_panels,
            appearance,
            destination,
            rows,
            operation,
            background,
            channel_guides_visible,
        )?;
        overlays.push(ScientificOverlaySlot::Prepared(Box::new(prepared)));
    }
    panel.scientific_overlays = overlays;
    Ok(())
}

/// Propagate a host panel's resolved `render_name` (`axis_numeric_owner.scope`) onto its owned
/// scientific overlays without re-preparing them.
pub(crate) fn sync_overlay_render_name(panel: &mut PlotRegistrationBuild<'_>) -> Result<()> {
    let Some(name) = panel.scope.render_name.as_deref() else {
        return Ok(());
    };
    for slot in &mut panel.scientific_overlays {
        if let Some(ov) = slot.prepared_mut() {
            ov.registration
                .scope
                .set_render_name(crate::data::source::copy_source_string(name)?)?;
        }
    }
    Ok(())
}

/// Precompute and store automatic bounds for every `Independent` secondary axis on `panels`
/// directly from their already-prepared scientific overlays (pooling sibling facet panels when
/// `FacetScales` fixes that axis).
pub(crate) fn populate_secondary_auto_ranges(
    panels: &mut [PlotRegistrationBuild<'_>],
) -> Result<()> {
    for slot in 0..panels.len() {
        let panel = &panels[slot];
        let source = panel.source;
        if source.secondary_axes_spec().is_empty() {
            continue;
        }
        let facet_cell = panel.scope.numeric_owner.original_facet.as_ref();
        let panel_path = panel.scope.local_panel_path();
        let mut map = std::collections::HashMap::new();
        for (sec, axis) in source
            .secondary_axes_spec()
            .iter()
            .zip(secondary_refs(source))
        {
            let AxisRef::Secondary { side, index } = axis else {
                unreachable!()
            };
            if !matches!(sec.kind(), SecondaryAxisKind::Independent)
                || panel.secondary_temporal.contains_key(&axis)
            {
                continue;
            }
            let effective =
                source.effective_secondary_axis_cow(sec, index, facet_cell, &panel_path)?;
            let opts = effective.get_options();
            if panel.shared_secondary_ranges.contains_key(&axis) || opts.window.is_some() {
                if opts.scale.is_nonlinear() && panel.shared_secondary_ranges.contains_key(&axis) {
                    if let Some(raw) = crate::elements::overlay::independent_secondary_bounds(
                        source,
                        side,
                        index,
                        OverlayBounds::Observed,
                        facet_cell,
                        Some(&panel_path),
                        &[&panel.scientific_overlays],
                    )? {
                        opts.scale.validate_observations(raw)?;
                    }
                }
                continue;
            }
            let horizontal = side.is_horizontal();
            let filter_by_facet = facet_cell.is_some()
                && source.facet_spec().is_some_and(|spec| {
                    use crate::spec::FacetScales;
                    match spec.scale_policy() {
                        FacetScales::Fixed => false,
                        FacetScales::Free => true,
                        FacetScales::FreeX => horizontal,
                        FacetScales::FreeY => !horizontal,
                    }
                });
            let overlay_slices: Vec<&[ScientificOverlaySlot<'_>]> =
                if facet_cell.is_some() && !filter_by_facet {
                    panels
                        .iter()
                        .filter(|other| {
                            std::ptr::eq(other.source, source)
                                || (other.source.identity == source.identity
                                    && other
                                        .scope
                                        .panel_path()
                                        .steps()
                                        .split_last()
                                        .map(|(_, parent)| parent)
                                        == panel
                                            .scope
                                            .panel_path()
                                            .steps()
                                            .split_last()
                                            .map(|(_, parent)| parent))
                        })
                        .map(|other| other.scientific_overlays.as_slice())
                        .collect()
                } else {
                    vec![panel.scientific_overlays.as_slice()]
                };
            if let Some(bounds) = independent_secondary_auto_bounds(
                source,
                side,
                index,
                &opts.scale,
                facet_cell,
                Some(&panel_path),
                &overlay_slices,
            )? {
                map.try_reserve(1)
                    .map_err(|error| Error::Render(format!("secondary bounds: {error}").into()))?;
                map.insert(axis, bounds);
            }
        }
        panels[slot].secondary_auto_ranges = map;
    }
    Ok(())
}

/// Automatic training keeps the layer's own support. A configured host
/// validates observations, never padding from the layer's display seed.
#[derive(Clone, Copy)]
pub(crate) enum OverlayBounds {
    Automatic,
    Observed,
}

pub(crate) fn overlay_axis_bounds(
    kind: OverlayBounds,
    ov: &PreparedScientificOverlay<'_>,
    horizontal: bool,
    acc: &mut Option<(f64, f64)>,
) {
    let side = usize::from(!horizontal);
    let bounds = match kind {
        OverlayBounds::Automatic => ov.raw_bounds[side],
        OverlayBounds::Observed => match &ov.registration.family {
            PreparedFamily::Line { marks, .. } => Some(marks.mark_ranges[side]),
            family => family.statistical_extent(side).or(ov.raw_bounds[side]),
        },
    };
    if let Some((lo, hi)) = bounds {
        include_bound(acc, lo);
        include_bound(acc, hi);
    }
}

/// Borrow the already-prepared ordered category metadata (`raw`, `keys`, `source_displays`)
/// contributed by `ov` on `horizontal`.
pub(crate) fn overlay_categories<'a>(
    ov: &'a PreparedScientificOverlay<'_>,
    horizontal: bool,
) -> Option<&'a crate::orchestrator::registration::PreparedCategorySource> {
    let side = usize::from(!horizontal);
    ov.registration.axes.categories(side)
}

fn include_bound(acc: &mut Option<(f64, f64)>, value: f64) {
    if !value.is_finite() {
        return;
    }
    *acc = Some(match *acc {
        Some((lo, hi)) => (lo.min(value), hi.max(value)),
        None => (value, value),
    });
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "maps host projection, optional independent secondary axes, and categorical slot remapping"
)]
fn build_overlay_projection(
    host_registered: &PlotRegistration<'_>,
    host_source: &PlotDescription,
    host_proj: &Projection,
    host_categories: [Option<&HostCategoryMap>; 2],
    shared_secondary: &std::collections::HashMap<
        AxisRef,
        crate::orchestrator::assignment::SharedSecondaryRange,
    >,
    facet_cell: Option<&FacetCell>,
    active_panel: &PanelPath,
    sci: &ScientificLayer,
    registered: &PlotRegistration<'_>,
) -> Result<Projection> {
    type ProjectedAxis = (
        (f64, f64),
        AxisScale,
        bool,
        Vec<crate::coordinates::AxisInterval>,
    );
    let resolve_axis = |assigned: Option<&AxisRef>, horizontal: bool| -> Result<ProjectedAxis> {
        let default = if horizontal {
            (
                host_proj.x_range(),
                host_proj.x_scale(),
                host_proj.x_reversed(),
                host_proj.x_breaks().to_vec(),
            )
        } else {
            (
                host_proj.y_range(),
                host_proj.y_scale(),
                host_proj.y_reversed(),
                host_proj.y_breaks().to_vec(),
            )
        };
        let Some(axis @ AxisRef::Secondary { side, index }) = assigned else {
            return Ok(default);
        };
        let Some(base_sec) = host_source
            .secondary_axes_spec()
            .iter()
            .filter(|s| s.side() == *side)
            .nth(*index)
        else {
            return Ok(default);
        };
        let Ok(sec) =
            host_source.effective_secondary_axis(base_sec, *index, facet_cell, active_panel)
        else {
            return Ok(default);
        };
        if !matches!(sec.kind(), SecondaryAxisKind::Independent) {
            return Ok(default);
        }
        let opts = sec.get_options();
        let side_idx = usize::from(!horizontal);
        let src_fallback = registered
            .axes
            .coordinate()
            .and_then(|c| c.sources()[side_idx].base_seed)
            .map(DisplayExtent::pair);
        let range = host_registered
            .secondary_temporal
            .get(axis)
            .and_then(|t| t.display_extent().ok())
            .or_else(|| {
                shared_secondary
                    .get(axis)
                    .and_then(|entry| entry.independent)
            })
            .or(opts.window)
            .or_else(|| host_registered.secondary_auto_ranges.get(axis).copied())
            .map_or_else(
                || {
                    let slices = [host_registered.scientific_overlays.as_slice()];
                    independent_secondary_auto_bounds(
                        host_source,
                        *side,
                        *index,
                        &opts.scale,
                        facet_cell,
                        Some(active_panel),
                        &slices,
                    )
                },
                |range| Ok(Some(range)),
            )?
            .or(src_fallback)
            .unwrap_or(default.0);
        Ok((
            range,
            opts.scale.clone(),
            opts.reversed,
            opts.breaks.clone(),
        ))
    };

    let (x_range, x_scale, x_rev, x_breaks) = resolve_axis(sci.x_axis.as_ref(), true)?;
    let (y_range, y_scale, y_rev, y_breaks) = resolve_axis(sci.y_axis.as_ref(), false)?;
    let mut proj = Projection::new(x_range, y_range, host_proj.pixel_box()).with_axis_transforms(
        x_scale,
        y_scale,
        x_rev,
        y_rev,
        x_breaks,
        y_breaks,
        host_source.aspect_spec(),
    )?;
    if let Some(coords) = host_proj.coordinates() {
        proj = proj.with_coordinates(coords)?;
    }

    // Build category slot remapping whenever a shared primary axis is categorical on source.
    let src_kinds = plot_axis_domain_kinds(&sci.source);
    let skip_sides = [
        matches!(sci.x_axis, Some(AxisRef::Secondary { .. })),
        matches!(sci.y_axis, Some(AxisRef::Secondary { .. })),
    ];
    project_overlay_categories(
        proj,
        src_kinds,
        registered,
        host_categories,
        skip_sides,
        false,
    )
}

/// Reuse the attached-overlay category mechanism for standalone layers on a frozen
/// projection, rejecting original keys absent from the donor category mapping.
pub(crate) fn project_standalone_categories(
    projection: Projection,
    source: &PlotDescription,
    registered: &PlotRegistration<'_>,
    host_categories: [Option<&HostCategoryMap>; 2],
) -> Result<Projection> {
    let src_kinds = plot_axis_domain_kinds(source);
    project_overlay_categories(
        projection,
        src_kinds,
        registered,
        host_categories,
        [false, false],
        true,
    )
}

fn project_overlay_categories(
    mut proj: Projection,
    src_kinds: [AxisDomainKind; 2],
    registered: &PlotRegistration<'_>,
    host_categories: [Option<&HostCategoryMap>; 2],
    skip_sides: [bool; 2],
    reject_unknown: bool,
) -> Result<Projection> {
    let mut slot_remap: [Option<Arc<[f64]>>; 2] = [None, None];
    let mut cat_counts: [Option<usize>; 2] = [None, None];
    for side in 0..2 {
        if skip_sides[side] || !src_kinds[side].is_categorical() {
            continue;
        }
        let Some(src_cats) = registered.axes.categories(side) else {
            if reject_unknown {
                return Err(Error::Data(
                    format!(
                        "projected scientific layer has no prepared {} categories",
                        if side == 0 { "x-axis" } else { "y-axis" }
                    )
                    .into(),
                ));
            }
            continue;
        };
        let n = src_cats.raw.len();
        if n == 0 {
            continue;
        }
        cat_counts[side] = Some(n);
        if reject_unknown && host_categories[side].is_none() {
            return Err(Error::Data(
                format!(
                    "frozen panel has no {} category projection metadata",
                    if side == 0 { "x-axis" } else { "y-axis" }
                )
                .into(),
            ));
        }
        if let Some(host_map) = host_categories[side] {
            let mut host_index: std::collections::HashMap<&crate::data::RawKey, f64> =
                std::collections::HashMap::new();
            crate::operation::check()?;
            host_index.try_reserve(host_map.len()).map_err(|error| {
                Error::Render(format!("projected category key index reservation: {error}").into())
            })?;
            for (key, position) in host_map {
                crate::operation::check()?;
                host_index.entry(key).or_insert(*position);
            }
            let src_reversed = side == 1 && src_kinds[1].is_reversed_categorical();
            let mut centers = Vec::new();
            crate::layout::fit::reserve(&mut centers, n, "projected category slot centers")?;
            centers.resize(n, 0.0_f64);
            let mut needs_remap = false;
            for (i, src_key) in src_cats.keys.iter().enumerate() {
                crate::operation::check()?;
                let local_slot = if src_reversed { n - 1 - i } else { i };
                #[expect(clippy::cast_precision_loss, reason = "bounded category index")]
                let default_center = local_slot as f64 + 0.5;
                let host_center = match host_index.get(src_key).copied() {
                    Some(position) => position,
                    None if reject_unknown => {
                        return Err(Error::Data(
                            format!(
                                "projected scientific layer references {} category key {src_key:?} absent from the frozen panel",
                                if side == 0 { "x-axis" } else { "y-axis" }
                            )
                            .into(),
                        ));
                    }
                    None => default_center,
                };
                if (host_center - default_center).abs() > 1e-12 {
                    needs_remap = true;
                }
                centers[local_slot] = host_center;
            }
            if needs_remap {
                slot_remap[side] = Some(Arc::from(centers));
            }
        }
    }
    proj = proj.with_categories(cat_counts);
    if slot_remap[0].is_some() || slot_remap[1].is_some() {
        proj = proj.with_category_slot_remap(slot_remap);
    }
    Ok(proj)
}

fn minimal_axis(source: &PlotDescription, registered: &PlotRegistration<'_>, side: usize) -> Axis {
    let ticks = registered
        .axes
        .categories(side)
        .map(|c| {
            c.ticks
                .iter()
                .map(|t| DisplayTick::new(t.position, t.label.clone()))
                .collect()
        })
        .unwrap_or_default();
    let spec = if side == 0 {
        source.x_axis_spec()
    } else {
        source.y_axis_spec()
    };
    Axis {
        label: None,
        ticks,
        minor_ticks: Vec::new(),
        minor_numeric: None,
        tick_labels_visible: false,
        category_labels: spec.category_labels.clone(),
        source: TickSource::SUPPLIED,
        numeric: None,
        temporal_context: None,
        explicit_ticks: false,
        assigned_tick_width: None,
        assigned_cells: None,
    }
}

impl PreparedScientificOverlay<'_> {
    /// Apply the same host visibility edits as mark measurement before
    /// admitting text that belongs only to this layer.
    pub(crate) fn has_visible_target(&self, host: &PlotRegistration<'_>) -> bool {
        let scoped = host.scope.numeric_owner.original_facet.is_some()
            || matches!(host.source.kind(), PlotKind::Marginal | PlotKind::Matrix);
        self.target_panels.iter().any(|target| {
            let local = scoped.then(|| target.local_to(&host.scope.occurrence.declaring_panel));
            host_layer_group_override(
                host.source,
                &self.registration.source.identity,
                local.as_ref(),
            )
            .0
        })
    }
}

fn host_layer_group_override(
    host_source: &PlotDescription,
    layer_id: &crate::data::InstanceId,
    occ: Option<&PanelPath>,
) -> (bool, Option<(f64, BlendMode, Isolation)>) {
    if host_source.payload.element_overrides.is_empty() {
        return (true, None);
    }
    let mut rec = LocalEditRecord::default();
    for panel_opt in [None, occ] {
        if let Some(found) =
            host_source
                .payload
                .element_overrides
                .get(&crate::elements::model::OverrideKey {
                    instance: layer_id.clone(),
                    occurrence: panel_opt.cloned(),
                    selection: None,
                })
        {
            rec.merge_from(found);
        }
    }
    let visible = rec.visible.unwrap_or(true);
    let opacity = rec.opacity.unwrap_or(1.0);
    let blend = rec.blend.unwrap_or(BlendMode::Normal);
    let isolation = rec.isolation.unwrap_or(Isolation::Auto);
    let group = ((opacity - 1.0).abs() > 1e-12
        || blend != BlendMode::Normal
        || isolation != Isolation::Auto)
        .then_some((opacity, blend, isolation));
    (visible, group)
}

/// Dispatch a prepared native scientific registration to its canonical family
/// geometry producer under either a host panel or a frozen standalone projection.
fn measure_registered_marks(
    registered: &PlotRegistration<'_>,
    projection: &Projection,
    request: &TextRequestContext<'_, '_>,
    context: &PlotMeasureContext<'_, '_>,
    layout: &Layout,
    destination: &ResolvedTheme,
    bare_surface: Option<&ResolvedTheme>,
) -> std::result::Result<Arc<SelectedMarkPlan>, PlanError> {
    let source = registered.source;
    match source.kind() {
        PlotKind::Scatter => crate::plots::scatter::measure_overlay_marks(
            source,
            context,
            request,
            layout,
            bare_surface,
        )
        .map(|m| m.marks),
        PlotKind::Beeswarm => {
            let PreparedFamily::Beeswarm(ref prepared) = registered.family else {
                return Err(Error::Render("Beeswarm overlay preparation missing".into()).into());
            };
            let levels = &registered
                .axes
                .categories(1)
                .ok_or_else(|| Error::Render("Beeswarm overlay categories missing".into()))?
                .raw;
            crate::plots::beeswarm::measure_overlay_marks(
                source,
                prepared,
                levels,
                projection,
                request,
                bare_surface,
            )
        }
        PlotKind::Heatmap => {
            let PreparedFamily::Heatmap(ref prepared) = registered.family else {
                return Err(Error::Render("Heatmap overlay preparation missing".into()).into());
            };
            let x_levels = &registered
                .axes
                .categories(0)
                .ok_or_else(|| Error::Render("Heatmap overlay x categories missing".into()))?
                .raw;
            let y_levels = &registered
                .axes
                .categories(1)
                .ok_or_else(|| Error::Render("Heatmap overlay y categories missing".into()))?
                .raw;
            crate::plots::heatmap::measure_overlay_marks(
                source,
                prepared,
                [x_levels.as_slice(), y_levels.as_slice()],
                projection,
                request,
                &request.text_contrast_over(destination)?,
                context.fit_scope(),
            )
        }
        PlotKind::Waterfall => {
            let PreparedFamily::Waterfall(ref prepared) = registered.family else {
                return Err(Error::Render("Waterfall overlay preparation missing".into()).into());
            };
            crate::plots::waterfall::measure_overlay_marks(source, prepared, projection, request)
        }
        _ => measure_selected_interior(context, layout, request).map(|m| m.marks),
    }
}

/// Measure one overlaid/added native [`ScientificLayer`] in the host panel's coordinates,
/// returning `Ok(None)` when the layer is hidden or has zero rows in this facet panel.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "bridges host measure context, secondary axes, category maps, and picking context"
)]
pub(crate) fn measure_scientific_layer(
    host_source: &PlotDescription,
    host_context: &PlotMeasureContext<'_, '_>,
    entry_slot: usize,
    sci: &ScientificLayer,
    host_proj: &Projection,
    root_size: (f64, f64),
    facet_cell: Option<&FacetCell>,
    pick_ref: Option<ElementScope<'_>>,
    shared_secondary: &std::collections::HashMap<
        AxisRef,
        crate::orchestrator::assignment::SharedSecondaryRange,
    >,
    host_categories: [Option<&HostCategoryMap>; 2],
) -> Result<Option<MeasuredScientificDraw>> {
    if !sci.visible {
        return Ok(None);
    }
    let default_panel = PanelPath::root();
    let active_panel = pick_ref.map_or(&default_panel, |ctx| ctx.active_panel);
    let target_panel =
        active_panel.local_to(&host_context.registered.scope.occurrence.declaring_panel);
    let occ = (facet_cell.is_some()
        || matches!(host_source.kind(), PlotKind::Marginal | PlotKind::Matrix))
    .then_some(&target_panel);
    let (ov_visible, layer_group) =
        host_layer_group_override(host_source, &sci.source.identity, occ);
    if !ov_visible {
        return Ok(None);
    }
    if let Some(target) = &sci.facet_target {
        if !target.matches_panel(facet_cell, &target_panel) {
            return Ok(None);
        }
    }
    let registered =
        match find_overlay_slot(&host_context.registered.scientific_overlays, entry_slot) {
            Some(ScientificOverlaySlot::Prepared(ov)) => &ov.registration,
            Some(ScientificOverlaySlot::Empty { .. }) => return Ok(None),
            Some(ScientificOverlaySlot::Stat { .. }) | None => {
                return Err(Error::Render(
                    format!(
                        "prepared scientific overlay registration missing for slot {entry_slot}"
                    )
                    .into(),
                ));
            }
        };
    let overlay_proj = build_overlay_projection(
        host_context.registered,
        host_source,
        host_proj,
        host_categories,
        shared_secondary,
        facet_cell,
        active_panel,
        sci,
        registered,
    )?;
    let ov_request = TextRequestContext::new(&registered.appearance, host_context.text);
    let panel_box = overlay_proj.panel_box();
    let ov_layout = Layout {
        projection: overlay_proj.clone(),
        x_axis: minimal_axis(&sci.source, registered, 0),
        y_axis: minimal_axis(&sci.source, registered, 1),
    };
    let mut local_assign = host_context.assignment.local.clone();
    local_assign.plot_id = registered.scope.id.clone();
    local_assign.body = panel_box;
    local_assign.frame = panel_box;
    let xr = overlay_proj.x_range();
    let yr = overlay_proj.y_range();
    local_assign.domains = AxisDomainAssignments::Pair([
        AxisDomainAssignment {
            extent: DisplayExtent {
                lower: xr.0,
                upper: xr.1,
            },
            provenance: RangeProvenance::Configured,
            shared_tick_span: None,
        },
        AxisDomainAssignment {
            extent: DisplayExtent {
                lower: yr.0,
                upper: yr.1,
            },
            provenance: RangeProvenance::Configured,
            shared_tick_span: None,
        },
    ]);
    let ov_ctx = PlotMeasureContext {
        registered,
        assignment: RootPlotAssignmentRef {
            root: host_context.assignment.root,
            local: &local_assign,
        },
        canvas: host_context.canvas,
        text: host_context.text,
        operation: host_context.operation,
        intrinsic: host_context.intrinsic,
        guides: SUPPRESSED_GUIDES,
        fit_scope: host_context.fit_scope,
    };
    let bare_surface = host_source
        .is_first_paint_layer(LayerSlot::Added(entry_slot))
        .then_some(&host_context.registered.appearance);
    let marks_res = measure_registered_marks(
        registered,
        &overlay_proj,
        &ov_request,
        &ov_ctx,
        &ov_layout,
        &host_context.registered.appearance,
        bare_surface,
    );
    let marks = marks_res.map_err(PlanError::into_error)?;

    let (root_id, ancestors, placement_id, declaring_panel, panel_path) = match pick_ref {
        Some(ctx) => (
            ctx.root.clone(),
            ctx.ancestors.clone(),
            ctx.placement.clone(),
            ctx.declaring_panel.clone(),
            ctx.active_panel.clone(),
        ),
        None => (
            host_source.identity.clone(),
            crate::elements::AncestorChain::EMPTY,
            host_source.identity.clone(),
            PanelPath::root(),
            PanelPath::root(),
        ),
    };
    let layer_axis = sci
        .y_axis
        .as_ref()
        .filter(|a| matches!(a, AxisRef::Secondary { .. }))
        .or_else(|| {
            sci.x_axis
                .as_ref()
                .filter(|a| matches!(a, AxisRef::Secondary { .. }))
        })
        .cloned();
    let primary_context = PrimaryRenderContext {
        root_id,
        ancestors,
        placement_id,
        declaring_panel,
        panel_path: panel_path.clone(),
        source_facet: registered.scope.source_facet_path(registered.source),
        local_facet: facet_cell.map(|_| host_context.registered.scope.local_panel_path()),
        root_size,
        projection: overlay_proj,
        pick_collector: host_context.operation.pick_collector.clone(),
        drawn_collector: Arc::clone(&host_context.operation.drawn_collector),
        mount: host_source.layer_mount(LayerSlot::Added(entry_slot)),
        direct_element: host_source.has_element_root(),
        layer_identity: sci.source.identity.clone(),
        layer_name: sci.name.as_deref().map(Arc::from),
        layer_axis,
        clip_override: sci.clip.clone(),
    };
    Ok(Some(MeasuredScientificDraw {
        source: sci.source.clone(),
        marks,
        primary_context,
        owner: panel_path,
        layer_group,
    }))
}

/// Prepare one standalone scientific layer under a new operation without a host Plot.
pub(crate) fn prepare_standalone_scientific_layer<'src>(
    sci: &'src ScientificLayer,
    rows: RowSelection,
    temporal_axes: &[Option<crate::coordinates::time::PreparedTemporalAxis>; 2],
    appearance: ResolvedTheme,
    operation: &OperationContext,
) -> Result<PreparedScientificOverlay<'src>> {
    let mut host_scope = Scope::new(
        &sci.source,
        operation,
        0,
        crate::layout::ComponentAddress::root(),
        RowSelection::Full,
        None,
        None,
    )?;
    host_scope.temporal_axes.clone_from(temporal_axes);
    let secondary_temporal = std::collections::HashMap::new();
    prepare_overlay_registration(
        0,
        &host_scope,
        &secondary_temporal,
        sci,
        vec![PanelPath::root()],
        appearance,
        // The frozen supplier establishes coordinates, not the destination's paper.
        None,
        rows,
        operation,
        None,
        false,
    )
}

/// Measure one standalone scientific layer on an already frozen projection,
/// reusing the same native family/geometry producers as attached overlays.
#[expect(
    clippy::too_many_lines,
    reason = "standalone native layers consume frozen projection, prepared registration, operation fonts and source theme"
)]
pub(crate) fn measure_standalone_scientific_layer(
    sci: &ScientificLayer,
    registered: &PlotRegistration<'_>,
    projection: &Projection,
    root_size: (f64, f64),
    operation: &OperationContext,
    text: &crate::text::TextService,
) -> Result<Option<MeasuredScientificDraw>> {
    if !sci.visible {
        return Ok(None);
    }
    let (visible, layer_group) = host_layer_group_override(&sci.source, &sci.source.identity, None);
    if !visible {
        return Ok(None);
    }
    let panel_box = projection.panel_box();
    let size = crate::layout::RootSize::new(root_size.0, root_size.1);
    let xr = projection.x_range();
    let yr = projection.y_range();
    let root_assignment = crate::orchestrator::assignment::RootAssignment {
        candidate: crate::orchestrator::registration::CandidateId {
            root: operation.root_identity(),
            serial: 0,
        },
        request: crate::layout::RootRequest::ExactSize(size),
        measurement_size: size,
    };
    let local_assign = crate::orchestrator::assignment::PlotMeasureAssignment {
        plot_id: registered.scope.id.clone(),
        round: 0,
        candidate: root_assignment.candidate.clone(),
        dimensions: crate::orchestrator::assignment::PlotMeasureDimensions {
            canvas: size,
            output_override: Some(size),
        },
        cell: panel_box,
        frame: panel_box,
        body: panel_box,
        axis_label_width: panel_box.width(),
        content_height: false,
        fill_content_height: false,
        content_preference: None,
        insets: crate::orchestrator::assignment::ParentInsets {
            axis_gutter: [0; 4],
            owned_ink: [0; 4],
            shared_alignment: [0; 4],
        },
        domains: AxisDomainAssignments::Pair([
            AxisDomainAssignment {
                extent: DisplayExtent {
                    lower: xr.0,
                    upper: xr.1,
                },
                provenance: RangeProvenance::Configured,
                shared_tick_span: None,
            },
            AxisDomainAssignment {
                extent: DisplayExtent {
                    lower: yr.0,
                    upper: yr.1,
                },
                provenance: RangeProvenance::Configured,
                shared_tick_span: None,
            },
        ]),
        guide: crate::orchestrator::assignment::GuideTrialAssignment {
            edge: crate::spec::LegendPosition::Auto,
            compact: false,
            allocation: None,
        },
        shared_secondary_ranges: std::collections::HashMap::new(),
    };
    let intrinsic = crate::orchestrator::root::PlotIntrinsics::for_kind(sci.source.kind());
    let fit_scope = crate::layout::fit::FitScope::new(&registered.scope.address, 0);
    let ov_context = PlotMeasureContext {
        registered,
        assignment: RootPlotAssignmentRef {
            root: &root_assignment,
            local: &local_assign,
        },
        canvas: None,
        text,
        operation,
        intrinsic: &intrinsic,
        guides: SUPPRESSED_GUIDES,
        fit_scope: &fit_scope,
    };
    let ov_request = TextRequestContext::new(&registered.appearance, text);
    let ov_layout = Layout {
        projection: projection.clone(),
        x_axis: minimal_axis(&sci.source, registered, 0),
        y_axis: minimal_axis(&sci.source, registered, 1),
    };
    let marks_res = measure_registered_marks(
        registered,
        projection,
        &ov_request,
        &ov_context,
        &ov_layout,
        &registered.appearance,
        None,
    );
    let marks = marks_res.map_err(PlanError::into_error)?;
    let primary_context = PrimaryRenderContext {
        root_id: sci.source.identity.clone(),
        ancestors: crate::elements::AncestorChain::EMPTY,
        placement_id: sci.source.identity.clone(),
        declaring_panel: PanelPath::root(),
        panel_path: PanelPath::root(),
        source_facet: registered.scope.source_facet_path(registered.source),
        local_facet: None,
        root_size,
        projection: projection.clone(),
        pick_collector: operation.pick_collector.clone(),
        drawn_collector: Arc::new(std::sync::Mutex::new(
            crate::elements::drawn::DrawnCollector::new(),
        )),
        mount: LayerSlot::Primary.into(),
        direct_element: false,
        layer_identity: sci.source.identity.clone(),
        layer_name: None,
        layer_axis: None,
        clip_override: sci.clip.clone(),
    };
    Ok(Some(MeasuredScientificDraw {
        source: sci.source.clone(),
        marks,
        primary_context,
        owner: PanelPath::root(),
        layer_group,
    }))
}

/// Collect exact owning [`ScientificResultEntry`] readbacks for every visible overlaid/added
/// [`ScientificLayer`] across `plots`, keyed by `LayerSlot::Added(slot)` [`ElementRef`].
pub(crate) fn collect_scientific_overlay_results(
    plots: &[PlotRegistration<'_>],
    operation: &OperationContext,
    results: &mut Vec<ScientificResultEntry>,
) -> Result<()> {
    for registered in plots {
        for slot in &registered.scientific_overlays {
            if let ScientificOverlaySlot::Stat { prepared, .. } = slot {
                crate::data::source::reserve_source(results, prepared.results.len())?;
                for value in &prepared.results {
                    let group =
                        crate::stats::results::layer_group(&prepared.owner, value.domains())?;
                    results.push(ScientificResultEntry::new(
                        prepared.owner.clone(),
                        group,
                        crate::stats::ScientificResult::Stat(value.clone()),
                    ));
                }
                continue;
            }
            let Some(ov) = slot.prepared() else {
                continue;
            };
            for target_panel in &ov.target_panels {
                let layer_ref = added_layer_ref(registered, target_panel, ov.slot)?;
                super::science::collect_family_results(
                    &ov.registration,
                    &layer_ref,
                    operation,
                    results,
                )?;
            }
        }
    }
    Ok(())
}

fn added_layer_ref(
    panel_registered: &PlotRegistration<'_>,
    panel: &PanelPath,
    slot: usize,
) -> Result<ElementRef> {
    let occurrence = &panel_registered.scope.occurrence;
    let rel = panel
        .steps()
        .strip_prefix(occurrence.declaring_panel.steps())
        .ok_or_else(|| Error::Render("added layer panel lies outside its declaration".into()))?;
    panel_registered.source.check_panel(rel)?;
    let query = ElementQuery::root()
        .slot(LayerSlot::Added(slot))
        .panel(panel.clone());
    let mut found = crate::elements::ops::query_elements(
        panel_registered.source,
        &occurrence.root,
        &occurrence.ancestors,
        &occurrence.placement,
        &occurrence.declaring_panel,
        panel,
        &query,
    )?;
    if found.len() == 1 {
        Ok(found.remove(0))
    } else {
        Err(Error::Render(
            format!("expected unique ElementRef for added layer slot {slot}").into(),
        ))
    }
}

#[cfg(test)]
#[expect(
    clippy::too_many_lines,
    reason = "integration witnesses for scientific overlay identity, 1ns time, prepare counts, raw keys, and scale sharing"
)]
mod tests {
    use crate::coordinates::{AxisScale, AxisSide, SecondaryAxis, UnitTransform};
    use crate::data::{Date, DateValues, SourceRows, TimeValues, Timestamp};
    use crate::elements::{
        DrawnSelector, Element, ElementEdit, ElementQuery, ElementRole, LayerOrder, LayerSlot,
        Overlay,
    };
    use crate::layout::PanelPath;
    use crate::output::Format;
    use crate::plots::BarInput;
    use crate::spec::FacetSpec;
    use crate::stats::ScientificResult;
    use crate::style::Stroke;
    use crate::{CategoryValues, Color, Drawing, NumericValues, Plot};

    fn svg_contains_rgb(svg: &str, r: u8, g: u8, b: u8) -> bool {
        let lower = svg.to_lowercase();
        lower.contains(&format!("#{r:02x}{g:02x}{b:02x}"))
            || lower.contains(&format!("rgb({r},{g},{b})"))
            || lower.contains(&format!("rgb({r}, {g}, {b})"))
    }

    fn svg_str(out: &crate::Output) -> String {
        let bytes = out
            .encode(Format::svg().preserve_text(true))
            .expect("svg encode");
        String::from_utf8(bytes.to_vec()).expect("utf8 svg")
    }

    fn fit_slope_intercept(fit: &crate::stats::FitResult) -> (f64, f64) {
        let coef = fit.groups()[0]
            .parameters()
            .get_coefficients()
            .expect("ols coefficients");
        let keys = coef.keys();
        let vals = coef.values();
        let slope_idx = keys
            .iter()
            .position(|k| matches!(k, crate::data::RawKey::String(s) if s == "slope"))
            .expect("slope key");
        let intercept_idx = keys
            .iter()
            .position(|k| matches!(k, crate::data::RawKey::String(s) if s == "intercept"))
            .expect("intercept key");
        (
            vals.get(slope_idx).flatten().expect("slope"),
            vals.get(intercept_idx).flatten().expect("intercept"),
        )
    }

    fn check_err<T>(res: crate::Result<T>, needle: &str) {
        let Err(err_val) = res else {
            panic!("expected incompatibility error containing {needle:?}");
        };
        let err = err_val.to_string();
        assert!(
            !err.contains("does not yet support"),
            "must emit specific incompatibility diagnostic, not placeholder: {err}"
        );
        assert!(
            err.to_lowercase().contains(&needle.to_lowercase()),
            "expected diagnostic containing {needle:?}, got: {err}"
        );
    }

    #[test]
    fn regression_overlay_and_read_add_preserve_science_stats_edits_and_picking() {
        let host = Plot::scatter(
            NumericValues::new("x", [1.0, 2.0, 3.0, 4.0, 5.0]),
            NumericValues::new("y", [1.0, 1.5, 2.5, 2.8, 4.0]),
        )
        .size(360, 240);
        let reg = Plot::regression(
            NumericValues::new("x", [1.0, 2.0, 3.0, 4.0, 5.0]),
            // Keep row_id 103 (x=3, y=3.0) distinctly off the OLS line so it is not occluded by the opaque FitLine.
            NumericValues::new("y", [2.5, 4.8, 3.0, 8.6, 10.2]),
        )
        .source_rows(SourceRows::new([101, 102, 103, 104, 105]).expect("source rows"));
        let (exp_slope, exp_intercept) =
            fit_slope_intercept(&reg.stat_result().expect("standalone fit"));

        let prim = reg
            .element_ref(ElementQuery::root().slot(LayerSlot::Primary))
            .expect("reg primary ref");
        let snap = reg.read_element(&prim).expect("read reg primary");
        let combined = host.add(snap).expect("add reg primary");

        let added_ref = combined
            .element_ref(ElementQuery::root().slot(LayerSlot::Added(0)))
            .expect("added reg layer");
        let fit_ref = combined
            .element_ref(
                ElementQuery::default()
                    .parent(added_ref)
                    .role(ElementRole::FitLine),
            )
            .expect("fit line ref");

        let with_res = combined
            .render_with_results()
            .expect("render with overlay results");
        let out_svg = svg_str(with_res.output());

        let fit_entry = with_res
            .results()
            .iter()
            .find(|entry| {
                entry
                    .layers()
                    .first()
                    .is_some_and(|l| l.layer_slot() == Some(LayerSlot::Added(0)))
            })
            .expect("ScientificResultEntry for overlaid regression");
        let ScientificResult::Fit(fit) = fit_entry.value() else {
            panic!("expected Fit result for overlaid regression");
        };
        let (slope, intercept) = fit_slope_intercept(fit);
        assert!(
            (slope - exp_slope).abs() < 1e-9,
            "overlaid fit slope {slope} != {exp_slope}"
        );
        assert!(
            (intercept - exp_intercept).abs() < 1e-9,
            "overlaid fit intercept {intercept} != {exp_intercept}"
        );

        let row_drawn = with_res
            .output()
            .select_drawn(
                &DrawnSelector::new()
                    .slot(LayerSlot::Added(0))
                    .role(ElementRole::Point)
                    .row_id(103),
            )
            .expect("extract overlaid regression row_id 103");
        let bounds = row_drawn
            .ink_bounds()
            .expect("row_id 103 should have visible bounds");

        let frame = combined.render_for_picking().expect("pick frame");
        let cx = bounds.left() + bounds.width() * 0.5;
        let cy = bounds.top() + bounds.height() * 0.5;
        let hits = frame.hit_test((cx, cy)).expect("hit test");
        assert!(
            hits.iter().any(|h| {
                h.element().is_some_and(|el| {
                    el.layer_slot() == Some(LayerSlot::Added(0))
                        && el
                            .source_rows()
                            .is_some_and(|sr| sr.as_slice().contains(&103))
                })
            }),
            "expected hit on re-attached regression row_id 103, got {hits:?}"
        );

        let edited = combined
            .edit_elements(
                [fit_ref],
                [ElementEdit::stroke(
                    Stroke::new(Color::rgb(220, 20, 60), 4.0).expect("s"),
                )],
            )
            .expect("edit overlaid fit line");
        let edited_svg = svg_str(&edited.render().expect("edited render"));
        assert_ne!(out_svg, edited_svg);
        assert!(
            svg_contains_rgb(&edited_svg, 220, 20, 60),
            "expected crimson stroke in edited SVG"
        );
    }

    #[test]
    fn faceted_source_view_split_and_composite_marginal_matrix() {
        let host = Plot::scatter(
            NumericValues::new("x", [1.0, 2.0, 3.0, 4.0]),
            NumericValues::new("y", [1.0, 2.0, 3.0, 4.0]),
        )
        .size(340, 240);
        let faceted_reg = Plot::regression(
            NumericValues::new("x", [1.0, 2.0, 3.0, 1.0, 2.0, 3.0]),
            NumericValues::new("y", [1.0, 2.0, 3.0, 10.0, 20.0, 30.0]),
        )
        .source_rows(SourceRows::new([10, 20, 30, 40, 50, 60]).expect("sr"))
        .facet(
            FacetSpec::wrap(
                CategoryValues::new("f", ["A", "A", "A", "B", "B", "B"]).expect("f"),
                2,
            )
            .expect("wrap"),
        );

        assert!(host.clone().overlay(faceted_reg.clone()).is_err());

        let with_b = host
            .overlay_with(faceted_reg, Overlay::default().source_view("B"))
            .expect("source_view B");
        let res = with_b.render_with_results().expect("render B");
        let fit = res
            .results()
            .iter()
            .find_map(|e| match e.value() {
                ScientificResult::Fit(f)
                    if e.layers()
                        .first()
                        .is_some_and(|l| l.layer_slot() == Some(LayerSlot::Added(0))) =>
                {
                    Some(f)
                }
                _ => None,
            })
            .expect("facet B fit result");
        let (slope_b, _) = fit_slope_intercept(fit);
        assert!(
            (slope_b - 10.0).abs() < 1e-6,
            "expected facet B slope 10.0, got {slope_b}"
        );
        assert!(res
            .output()
            .select_drawn(
                &DrawnSelector::new()
                    .slot(LayerSlot::Added(0))
                    .role(ElementRole::Point)
                    .row_id(50)
            )
            .expect("row 50")
            .ink_bounds()
            .is_some());

        let faceted_host = Plot::scatter(
            NumericValues::new("x", [1.0, 2.0, 3.0, 1.0, 2.0, 3.0]),
            NumericValues::new("y", [1.0, 2.0, 3.0, 1.0, 2.0, 3.0]),
        )
        .facet(
            FacetSpec::wrap(
                CategoryValues::new("f", ["A", "A", "A", "B", "B", "B"]).expect("f"),
                2,
            )
            .expect("wrap"),
        )
        .size(480, 240);
        let split_reg = Plot::regression(
            NumericValues::new("x", [1.0, 2.0, 3.0, 1.0, 2.0, 3.0]),
            NumericValues::new("y", [2.0, 4.0, 6.0, 3.0, 6.0, 9.0]),
        );
        let split_out = faceted_host
            .overlay_with(
                split_reg,
                Overlay::split(
                    CategoryValues::new("f", ["A", "A", "A", "B", "B", "B"]).expect("f"),
                ),
            )
            .expect("split regression")
            .render_with_results()
            .expect("render split");
        let slopes: Vec<f64> = split_out
            .results()
            .iter()
            .filter_map(|e| match e.value() {
                ScientificResult::Fit(f) => Some(fit_slope_intercept(f).0),
                _ => None,
            })
            .collect();
        assert_eq!(slopes.len(), 2);
        assert!((slopes[0] - 2.0).abs() < 1e-6);
        assert!((slopes[1] - 3.0).abs() < 1e-6);
    }

    #[test]
    fn temporal_secondary_axis_and_explicit_compatibility_rejections() {
        let num_host = Plot::line(
            NumericValues::new("step", [0.0, 1.0, 2.0, 3.0]),
            NumericValues::new("y", [1.0, 2.0, 3.0, 4.0]),
        )
        .size(400, 260);
        let dates = DateValues::new(
            "day",
            [
                Date::new(2025, 1, 1).expect("d"),
                Date::new(2025, 2, 1).expect("d"),
            ],
        )
        .expect("dates");
        let date_line = Plot::line(dates, NumericValues::new("y", [4.0, 3.0]));

        let bar_host = Plot::bar(
            CategoryValues::new("c", ["A", "B"]).expect("c"),
            BarInput::estimates(NumericValues::new("v", [1.0, 2.0])),
        );
        check_err(
            bar_host.overlay(num_host.clone()),
            "incompatible x-axis domain",
        );

        let inst_line = Plot::line(
            TimeValues::new(
                "ts",
                [
                    Timestamp::from_unix(1_700_000_000, 0).expect("t"),
                    Timestamp::from_unix(1_700_086_400, 0).expect("t"),
                ],
            )
            .expect("tv"),
            NumericValues::new("y", [1.0, 2.0]),
        );
        check_err(date_line.overlay(inst_line), "incompatible x-axis domain");

        check_err(Drawing::new().overlay(num_host.clone()), "axisless");

        let conv_host = num_host
            .clone()
            .secondary_axis(
                SecondaryAxis::converted(
                    AxisSide::Right,
                    UnitTransform::affine(2.0, 0.0).expect("affine"),
                )
                .expect("converted"),
            )
            .expect("sec");
        check_err(
            conv_host.overlay_with(num_host.clone(), Overlay::default().y_axis(AxisSide::Right)),
            "converted secondary axis",
        );

        let log_line = Plot::line(
            NumericValues::new("x", [1.0, 10.0, 100.0]),
            NumericValues::new("y", [1.0, 2.0, 3.0]),
        )
        .x_scale(AxisScale::Log10);
        check_err(num_host.overlay(log_line), "incompatible x-axis scale");

        let marg = Plot::marginal(
            NumericValues::new("x", [1.0, 2.0, 3.0]),
            NumericValues::new("y", [1.0, 2.0, 3.0]),
        );
        check_err(
            marg.overlay(Plot::scatter(
                NumericValues::new("x", [1.0, 2.0]),
                NumericValues::new("y", [1.0, 2.0]),
            )),
            "target",
        );
    }

    #[test]
    fn scientific_overlay_prepares_once_per_occurrence_and_propagates_errors() {
        use super::SCIENTIFIC_OVERLAY_PREPARATIONS;
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        let host = Plot::scatter(
            NumericValues::new("x", [0.0, 1.0, 2.0]),
            NumericValues::new("y", [1.0, 2.0, 3.0]),
        )
        .size(400, 300);
        let reg = Plot::regression(
            NumericValues::new("x", [0.0, 1.0, 2.0, 3.0]),
            NumericValues::new("y", [1.0, 3.5, 4.0, 8.0]),
        );
        let expected_fit = reg.stat_result().expect("standalone fit");
        let hued_line = Plot::line(
            NumericValues::new("x", [0.0, 1.0, 0.0, 1.0]),
            NumericValues::new("y", [2.0, 4.0, 1.5, 3.0]),
        )
        .hue(CategoryValues::new("g", ["a", "a", "b", "b"]).expect("g"));
        let combined = host
            .clone()
            .overlay(reg)
            .expect("attach regression")
            .overlay(hued_line)
            .expect("attach hued line");
        let road = combined
            .element_ref(LayerSlot::Added(1))
            .expect("installed line");
        let combined = combined
            .add_with(
                Element::pathtext(&road, "I").repeat_groups(true),
                Overlay::default().order(LayerOrder::Below),
            )
            .expect("label before its carrier");

        // 1. render_with_results prepares each overlay occurrence strictly ONCE
        //    (covering bounds, auto legend keys, measure, and result collection).
        SCIENTIFIC_OVERLAY_PREPARATIONS.with(|c| c.set(0));
        let with_res = combined.render_with_results().expect("render_with_results");
        assert_eq!(
            SCIENTIFIC_OVERLAY_PREPARATIONS.with(std::cell::Cell::get),
            2,
            "render_with_results must prepare each of the 2 scientific overlay occurrences exactly once"
        );
        // Frozen output replay invokes zero additional preparations.
        let svg_a = svg_str(with_res.output());
        let svg_b = svg_str(with_res.output());
        assert_eq!(svg_a, svg_b);
        assert_eq!(
            SCIENTIFIC_OVERLAY_PREPARATIONS.with(std::cell::Cell::get),
            2,
            "output replay must not re-prepare scientific overlays"
        );
        let overlay_fit = with_res
            .results()
            .iter()
            .find(|e| {
                e.layers()
                    .first()
                    .is_some_and(|l| l.layer_slot() == Some(LayerSlot::Added(0)))
            })
            .expect("overlay fit result");
        let ScientificResult::Fit(actual_fit) = overlay_fit.value() else {
            panic!("expected Fit result");
        };
        assert_eq!(
            fit_slope_intercept(actual_fit),
            fit_slope_intercept(&expected_fit)
        );

        // 2. render_for_picking prepares strictly once per overlay and hit_test prepares zero times.
        SCIENTIFIC_OVERLAY_PREPARATIONS.with(|c| c.set(0));
        let frame = combined.render_for_picking().expect("render_for_picking");
        assert_eq!(
            SCIENTIFIC_OVERLAY_PREPARATIONS.with(std::cell::Cell::get),
            2
        );
        let _ = frame.hit_test((200.0, 150.0)).expect("hit_test");
        assert_eq!(
            SCIENTIFIC_OVERLAY_PREPARATIONS.with(std::cell::Cell::get),
            2
        );

        // 3. Invalid overlay preparation (e.g. constant regression X) fails immediately
        //    during Root::prepare rather than being silently ignored in bounds extraction.
        let bad_reg = Plot::regression(
            NumericValues::new("x", [2.0, 2.0, 2.0]),
            NumericValues::new("y", [1.0, 2.0, 3.0]),
        );
        let with_bad = host
            .clone()
            .overlay(bad_reg)
            .expect("attach bad regression");
        assert!(
            with_bad.render().is_err(),
            "degenerate regression overlay must return an error, not silently drop"
        );

        // 4. Independent secondary axis + formatter callback count remains bounded & zero on replay.
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_cb = Arc::clone(&calls);
        let sec_fmt = crate::NumericFormat::default().set_function(move |ctx| {
            calls_cb.fetch_add(1, Ordering::Relaxed);
            Ok(crate::formatting::NumericLabels::new(
                ctx.values()
                    .iter()
                    .map(|v| {
                        let x = match v.operand() {
                            crate::formatting::NumericOperand::Binary64(x) => x,
                            _ => 0.0,
                        };
                        format!("S:{x:.1}")
                    })
                    .collect::<Vec<_>>(),
            ))
        });
        let sec_src = Plot::line(
            NumericValues::new("x", [0.0, 1.0, 2.0]),
            NumericValues::new("y", [100.0, 150.0, 200.0]),
        )
        .y_tick_format(sec_fmt);
        let sec_host = host
            .overlay_with(sec_src, Overlay::default().y_axis(AxisSide::Right))
            .expect("secondary overlay");
        SCIENTIFIC_OVERLAY_PREPARATIONS.with(|c| c.set(0));
        let sec_out = sec_host.render().expect("secondary render");
        assert_eq!(
            SCIENTIFIC_OVERLAY_PREPARATIONS.with(std::cell::Cell::get),
            1,
            "secondary-axis overlay must also prepare strictly once"
        );
        let after_render = calls.load(Ordering::Relaxed);
        assert!(after_render >= 1);
        let _ = svg_str(&sec_out);
        assert_eq!(
            calls.load(Ordering::Relaxed),
            after_render,
            "replay must invoke zero formatter callbacks"
        );
    }

    #[test]
    fn exact_temporal_overlay_unifies_origin_and_automatic_domain_across_scopes() {
        use crate::coordinates::{TimeTickPositions, TimeTicks};
        use crate::elements::DomainUse;
        use std::sync::{Arc, Mutex};

        const T: i128 = 1_800_000_000_000_000_000;
        let tv = |offsets: &[i128]| {
            let ns: Vec<Option<i128>> = offsets.iter().map(|d| Some(T + d)).collect();
            TimeValues::unix_ns("t", ns).expect("time values")
        };
        let point_center_x = |frame: &crate::elements::PickFrame, row_id: usize| -> f64 {
            let rec = frame
                .elements()
                .iter()
                .find(|e| {
                    e.role() == ElementRole::Point
                        && e.source_rows().is_some_and(|sr| sr.as_slice() == [row_id])
                        && e.ink_bounds().is_some()
                })
                .expect("point record");
            let b = rec.ink_bounds().expect("bounds");
            b.left() + b.width() * 0.5
        };

        // 1. Explicit window [T, T+100 ns] with distinct-origin overlay [T+50, T+75 ns].
        let host = Plot::scatter(tv(&[0, 100]), NumericValues::new("y", [1.0, 2.0]))
            .source_rows(SourceRows::new([1, 2]).expect("sr"))
            .x_limits(
                Timestamp::from_unix_ns(T).expect("lo"),
                Timestamp::from_unix_ns(T + 100).expect("hi"),
            )
            .y_limits(0.0, 5.0)
            .size(850, 640);
        let ov_tv = tv(&[50, 75]);
        let src = Plot::scatter(ov_tv.clone(), NumericValues::new("y", [3.0, 4.0]))
            .source_rows(SourceRows::new([17, 42]).expect("sr"));
        let frame = host
            .overlay(src)
            .expect("overlay")
            .render_for_picking()
            .expect("pick");
        let x0 = point_center_x(&frame, 1);
        let x1 = point_center_x(&frame, 2);
        assert!(x1 - x0 > 100.0);
        assert!((point_center_x(&frame, 17) - (x0 + 0.5 * (x1 - x0))).abs() < 0.002);
        assert!((point_center_x(&frame, 42) - (x0 + 0.75 * (x1 - x0))).abs() < 0.002);
        assert_eq!(ov_tv.get(0).flatten().expect("t0").unix_ns(), T + 50);
        assert_eq!(ov_tv.get(1).flatten().expect("t1").unix_ns(), T + 75);

        // 2. Automatic host [T, T+2 ns] + overlay [T+100, T+102 ns]: TimeTicks::function sees exact union.
        let seen = Arc::new(Mutex::new(Vec::<(i128, i128)>::new()));
        let seen_cb = Arc::clone(&seen);
        let locator = TimeTicks::function(move |ctx| {
            let (lo, hi) = ctx.instant_domain().expect("instant domain");
            seen_cb
                .lock()
                .expect("lock")
                .push((lo.unix_ns(), hi.unix_ns()));
            Ok(TimeTickPositions::Instants(vec![lo.clone(), hi.clone()]))
        });
        let auto_host = Plot::scatter(tv(&[0, 2]), NumericValues::new("y", [1.0, 2.0]))
            .x_tick_generation(locator)
            .size(640, 420);
        let _ = auto_host
            .overlay(Plot::scatter(
                tv(&[100, 102]),
                NumericValues::new("y", [3.0, 4.0]),
            ))
            .expect("overlay")
            .render()
            .expect("render");
        let domains = seen.lock().expect("lock").clone();
        assert!(!domains.is_empty());
        assert!(domains.iter().all(|&(lo, hi)| lo <= T && hi >= T + 102));

        // 3. DomainUse::Ignore does NOT expand automatic host temporal domain.
        let seen_ign = Arc::new(Mutex::new(Vec::<(i128, i128)>::new()));
        let seen_ign_cb = Arc::clone(&seen_ign);
        let ign_host = Plot::scatter(tv(&[0, 2]), NumericValues::new("y", [1.0, 2.0]))
            .x_tick_generation(TimeTicks::function(move |ctx| {
                let (lo, hi) = ctx.instant_domain().expect("instant domain");
                seen_ign_cb
                    .lock()
                    .expect("lock")
                    .push((lo.unix_ns(), hi.unix_ns()));
                Ok(TimeTickPositions::Instants(vec![lo.clone(), hi.clone()]))
            }))
            .size(640, 420);
        let _ = ign_host
            .overlay_with(
                Plot::scatter(tv(&[100, 102]), NumericValues::new("y", [3.0, 4.0])),
                Overlay::default().domain(DomainUse::Ignore),
            )
            .expect("overlay ignore")
            .render()
            .expect("render ignore");
        assert!(seen_ign
            .lock()
            .expect("lock")
            .iter()
            .all(|&(lo, hi)| lo == T && hi == T + 2));

        // 4. Two distinct-origin temporal overlays sharing one independent secondary top axis.
        let num_host = Plot::scatter(
            NumericValues::new("x", [0.0, 10.0]),
            NumericValues::new("y", [0.0, 5.0]),
        )
        .size(640, 420);
        let s1 = Plot::scatter(tv(&[0, 100]), NumericValues::new("y", [1.0, 1.0]))
            .source_rows(SourceRows::new([10, 20]).expect("sr"))
            .x_limits(
                Timestamp::from_unix_ns(T).expect("lo"),
                Timestamp::from_unix_ns(T + 100).expect("hi"),
            );
        let s2 = Plot::scatter(tv(&[50]), NumericValues::new("y", [2.0]))
            .source_rows(SourceRows::new([30]).expect("sr"));
        let sec_frame = num_host
            .overlay_with(s1, Overlay::default().x_axis(AxisSide::Top))
            .expect("sec 1")
            .overlay_with(s2, Overlay::default().x_axis(AxisSide::Top))
            .expect("sec 2")
            .render_for_picking()
            .expect("sec pick");
        let sx0 = point_center_x(&sec_frame, 10);
        let sx1 = point_center_x(&sec_frame, 20);
        assert!((point_center_x(&sec_frame, 30) - 0.5 * (sx0 + sx1)).abs() < 0.002);
    }

    #[test]
    fn typed_data_position_picking_and_exact_1ns_project_unproject() {
        use crate::coordinates::Inverse2D;

        const T: i128 = 1_800_000_000_000_000_000;
        let p = Plot::scatter(
            TimeValues::unix_ns("t", [Some(T), Some(T + 50), Some(T + 100)]).expect("tv"),
            NumericValues::new("y", [1.0, 2.0, 3.0]),
        )
        .source_rows(SourceRows::new([1, 2, 3]).expect("sr"))
        .x_limits(
            Timestamp::from_unix_ns(T).expect("lo"),
            Timestamp::from_unix_ns(T + 100).expect("hi"),
        )
        .y_limits(0.0, 4.0)
        .size(850, 640);
        let frame = p.render_for_picking().expect("pick");
        let rec = frame
            .elements()
            .iter()
            .find(|e| {
                e.role() == ElementRole::Point
                    && e.source_rows().is_some_and(|sr| sr.as_slice() == [2])
            })
            .expect("row 2");
        let pos = rec.data_position().expect("data_position");
        assert_eq!(
            pos.get_x().get_instant_value().expect("ts").unix_ns(),
            T + 50
        );
        assert_eq!(pos.get_y().get_numeric_value(), Some(2.0));
        let b = rec.ink_bounds().expect("bounds");
        let (px, py) = (b.left() + b.width() * 0.5, b.top() + b.height() * 0.5);
        let exact = frame
            .project((Timestamp::from_unix_ns(T + 50).expect("ts"), 2.0))
            .expect("project")
            .expect("in bounds");
        assert!((exact.0 - px).abs() < 0.002 && (exact.1 - py).abs() < 0.002);
        assert!(frame.project((50.0, 2.0)).is_err());
        let Inverse2D::Unique(inv) = frame.unproject(exact).expect("unproject") else {
            panic!("expected unique inverse");
        };
        assert_eq!(
            inv.get_x().get_instant_value().expect("ts").unix_ns(),
            T + 50
        );
        assert!((inv.get_y().get_numeric_value().expect("y") - 2.0).abs() < 1e-6);

        // Exact 1 ns window [T, T+1]: endpoints invert identically.
        let p1 = Plot::scatter(
            TimeValues::unix_ns("t", [Some(T), Some(T + 1)]).expect("tv"),
            NumericValues::new("y", [1.0, 2.0]),
        )
        .x_limits(
            Timestamp::from_unix_ns(T).expect("lo"),
            Timestamp::from_unix_ns(T + 1).expect("hi"),
        )
        .y_limits(0.0, 3.0)
        .size(850, 640);
        let f1 = p1.render_for_picking().expect("1ns pick");
        for offset in [0_i128, 1_i128] {
            let ts = Timestamp::from_unix_ns(T + offset).expect("ts");
            let css = f1.project((ts, 1.5)).expect("proj 1ns").expect("in bounds");
            let Inverse2D::Unique(back) = f1.unproject(css).expect("unproj 1ns") else {
                panic!("expected unique 1ns inverse");
            };
            assert_eq!(
                back.get_x().get_instant_value().expect("ts").unix_ns(),
                T + offset
            );
        }
    }

    #[test]
    fn raw_key_category_union_disambiguation_geometry_and_zero_token_leaks() {
        use crate::data::{KeyValues, RawKey, RawKeyValues};
        use crate::formatting::Labels;

        let k_7 = RawKey::from(7_i64);
        let k_both = RawKey::Tuple(vec![RawKey::from("both"), RawKey::from(2_i64)]);
        let k_9 = RawKey::from(9_i64);

        // 1. Overlapping non-string keys from distinct synthetic token namespaces.
        let host_cat = CategoryValues::new(
            "cat",
            ["__lichtung_python_key_0", "__lichtung_python_key_1"],
        )
        .expect("cat")
        .with_key_values(KeyValues::Raw(
            RawKeyValues::new("cat", [k_7.clone(), k_both.clone()]).expect("rk"),
        ))
        .expect("with keys");
        let host_labels = Labels::humanized()
            .capture_alias("__lichtung_python_key_0", Some(k_7.clone()), "7")
            .capture_alias(
                "__lichtung_python_key_1",
                Some(k_both.clone()),
                "('both', 2)",
            );
        let host = Plot::bar(
            host_cat,
            BarInput::estimates(NumericValues::new("est", [1.0, 2.0])),
        )
        .labels(host_labels)
        .size(900, 520);

        let other_cat = CategoryValues::new(
            "cat",
            ["__lichtung_python_key_8", "__lichtung_python_key_9"],
        )
        .expect("cat")
        .with_key_values(KeyValues::Raw(
            RawKeyValues::new("cat", [k_9.clone(), k_both.clone()]).expect("rk"),
        ))
        .expect("with keys");
        let other_labels = Labels::humanized()
            .capture_alias("__lichtung_python_key_8", Some(k_9.clone()), "9")
            .capture_alias(
                "__lichtung_python_key_9",
                Some(k_both.clone()),
                "('both', 2)",
            );
        let other = Plot::bar(
            other_cat,
            BarInput::estimates(NumericValues::new("est", [3.0, 4.0])),
        )
        .labels(other_labels);

        let combined = host.clone().overlay(other).expect("overlay");
        let frame = combined.render_for_picking().expect("pick");
        let svg = svg_str(frame.output());
        assert!(
            !svg.contains("__lichtung_python_key_"),
            "leaked token in {svg}"
        );
        assert!(
            !svg.to_ascii_lowercase().contains("lichtung python key"),
            "humanized token leaked in {svg}"
        );
        assert_eq!(svg.matches(">7<").count(), 1, "expected single '7' tick");
        assert_eq!(
            svg.matches(">(&apos;both&apos;, 2)<").count() + svg.matches(">('both', 2)<").count(),
            1,
            "expected single ('both', 2) tick"
        );
        assert_eq!(svg.matches(">9<").count(), 1, "expected single '9' tick");

        let x7 = frame
            .project((k_7.clone(), 1.0))
            .expect("p7")
            .expect("vis")
            .0;
        let xboth = frame
            .project((k_both.clone(), 1.0))
            .expect("pb")
            .expect("vis")
            .0;
        let x9 = frame.project((k_9, 1.0)).expect("p9").expect("vis").0;
        assert!(
            x7 < xboth && xboth < x9,
            "expected ordered slots: {x7} {xboth} {x9}"
        );

        // 2. int 7 vs str "7" collide cleanly without leaking internal tokens, then disambiguate via alias.
        let str_other = Plot::bar(
            CategoryValues::new("cat", ["7"]).expect("cat"),
            BarInput::estimates(NumericValues::new("est", [5.0])),
        );
        let err = host
            .clone()
            .overlay(str_other.clone())
            .expect("overlay")
            .render()
            .expect_err("int 7 vs str '7' must diagnose display collision");
        let msg = err.to_string();
        assert!(msg.contains("label collision"), "unexpected error: {msg}");
        assert!(msg.contains("integer 7"), "missing integer identity: {msg}");
        assert!(
            !msg.contains("__lichtung_python_key_"),
            "token leaked in error: {msg}"
        );
        assert!(
            msg.contains("does not change identical display text"),
            "misleading guidance: {msg}"
        );

        let disambig_labels = Labels::humanized()
            .capture_alias("__lichtung_python_key_0", Some(k_7), "7")
            .capture_alias(
                "__lichtung_python_key_1",
                Some(k_both.clone()),
                "('both', 2)",
            )
            .alias("7", "str-7");
        let ok_disambig = host
            .labels(disambig_labels)
            .overlay(str_other)
            .expect("overlay")
            .render()
            .expect("disambiguated int 7 vs str '7' should render");
        let svg_d = svg_str(&ok_disambig);
        assert!(svg_d.contains("str-7"));
        assert!(!svg_d.contains("__lichtung_python_key_"));

        // 3. Heatmap host extended by overlay + permuted slot_remap does not panic OOB.
        let hm_host = Plot::heatmap(
            CategoryValues::new("x", ["a", "b", "a", "b"]).expect("x"),
            CategoryValues::new("y", ["r1", "r1", "r2", "r2"]).expect("y"),
            NumericValues::new("v", [1.0, 2.0, 3.0, 4.0]),
        )
        .size(640, 400);
        let hm_over = Plot::heatmap(
            CategoryValues::new("x", ["c", "a"]).expect("x"),
            CategoryValues::new("y", ["r2", "r2"]).expect("y"),
            NumericValues::new("v", [5.0, 6.0]),
        );
        hm_host
            .overlay(hm_over)
            .expect("overlay")
            .render()
            .expect("heatmap extended union");

        // 4. Boxplot mark picking tag preserves exact RawKey rather than private token.
        let bp_cat = CategoryValues::new(
            "cat",
            [
                "__lichtung_python_key_50",
                "__lichtung_python_key_50",
                "__lichtung_python_key_50",
            ],
        )
        .expect("c")
        .with_key_values(KeyValues::Raw(
            RawKeyValues::new("cat", [k_both.clone(), k_both.clone(), k_both.clone()]).expect("rk"),
        ))
        .expect("wk");
        let bp = Plot::boxplot(bp_cat, NumericValues::new("v", [1.0, 2.0, 3.0]))
            .labels(Labels::raw().capture_alias(
                "__lichtung_python_key_50",
                Some(k_both.clone()),
                "('both', 2)",
            ))
            .size(640, 400);
        let bp_frame = bp.render_for_picking().expect("bp pick");
        let box_el = bp_frame
            .elements()
            .iter()
            .find(|e| e.role() == crate::elements::ElementRole::BoxBody)
            .expect("box body");
        assert_eq!(
            box_el.member_key(),
            Some(
                &crate::elements::MemberKey::aggregate(crate::data::GroupKey::single(k_both))
                    .expect("mk")
            )
        );
    }

    #[test]
    fn multi_scale_guides_scoped_formats_and_full_forwarding_across_consumers() {
        use crate::formatting::NumericTarget;
        use crate::guides::LegendPolicy;
        use crate::scales::{ColorChannel, ScaleChannel, ScaleRef, ScaleShare};
        use crate::NumericFormat;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        // 1. Two independent same-panel native Scatter point_color guides with own titles,
        // local formatters, and real LayerSlot::Added(0) owner passed to callback;
        // scoped ColorLabelFor using ScaleChannel::Color alias overrides overlay guide only.
        let ov_slot_hits = Arc::new(AtomicUsize::new(0));
        let ov_slot_ref = Arc::clone(&ov_slot_hits);
        let ov_fmt = NumericFormat::default().set_function(move |ctx| {
            if ctx.owner().layer_slot() == LayerSlot::Added(0) {
                ov_slot_ref.fetch_add(1, Ordering::Relaxed);
            }
            let vals: Vec<String> = ctx
                .values()
                .iter()
                .map(|v| match v.operand() {
                    crate::formatting::NumericOperand::Binary64(x) => format!("O:{x:.0}"),
                    other => format!("O:{other:?}"),
                })
                .collect();
            Ok(crate::formatting::NumericLabels::new(vals))
        });
        let host = Plot::scatter(
            NumericValues::new("x", [0.0, 1.0, 2.0]),
            NumericValues::new("y", [0.0, 1.0, 0.0]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new(
            "h",
            [0.0, 5.0, 10.0],
        )))
        .color_label("HostMeasure")
        .color_label_format(NumericFormat::default().prefix("H:").expect("p"))
        .size(1400, 900);
        let other = Plot::scatter(
            NumericValues::new("x", [0.0, 1.0, 2.0]),
            NumericValues::new("y", [2.0, 3.0, 2.0]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new(
            "o",
            [100.0, 150.0, 200.0],
        )))
        .color_label("OtherMeasure")
        .color_label_format(ov_fmt);
        let svg = svg_str(
            &host
                .clone()
                .overlay(other.clone())
                .expect("overlay")
                .render()
                .expect("render"),
        );
        assert!(svg.contains("HostMeasure") && svg.contains("OtherMeasure"));
        assert!(svg.contains("H:") && svg.contains("O:"));
        assert!(
            ov_slot_hits.load(Ordering::Relaxed) > 0,
            "overlay formatter did not receive LayerSlot::Added(0)"
        );

        let scoped_ref = ScaleRef::at(PanelPath::root(), LayerSlot::Added(0), ScaleChannel::Color);
        let sc_fmt = NumericFormat::default().prefix("SC:").expect("p");
        let scoped_svg = svg_str(
            &host
                .overlay(other)
                .expect("overlay")
                .numeric_format(&sc_fmt, NumericTarget::color_label_for(scoped_ref))
                .expect("scoped fmt")
                .render()
                .expect("render"),
        );
        assert!(
            scoped_svg.contains("H:") && scoped_svg.contains("SC:") && !scoped_svg.contains("O:")
        );

        // 2. ScaleShare::Full union (0, 100) gives identical RGBA pixels for raw value 50.
        let sh_host = Plot::scatter(
            NumericValues::new("x", [1.0, 2.0]),
            NumericValues::new("y", [1.0, 1.0]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new("v", [0.0, 50.0])))
        .source_rows(SourceRows::new([17, 42]).expect("sr"))
        .size(850, 640)
        .legend(LegendPolicy::Hidden);
        let sh_other = Plot::scatter(
            NumericValues::new("x", [1.0, 2.0]),
            NumericValues::new("y", [2.0, 2.0]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new(
            "v",
            [50.0, 100.0],
        )))
        .source_rows(SourceRows::new([71, 99]).expect("sr"));
        let ref_a = ScaleRef::at(
            PanelPath::root(),
            LayerSlot::Primary,
            ScaleChannel::PointColor,
        );
        let ref_b = ScaleRef::at(
            PanelPath::root(),
            LayerSlot::Added(0),
            ScaleChannel::PointColor,
        );
        let shared = sh_host
            .overlay(sh_other)
            .expect("overlay")
            .scale_group_with(ScaleShare::Full, [ref_a.clone(), ref_b.clone()])
            .expect("scale_group");
        assert_eq!(shared.get_scale(&ref_a), Some((0.0, 100.0)));
        assert_eq!(shared.get_scale(&ref_b), Some((0.0, 100.0)));
        let frame = shared.render_for_picking().expect("pick");
        let pixels = frame.output().pixels().expect("pixels");
        let w = pixels.width() as usize;
        let bytes = pixels.as_bytes();
        let pixel_at = |row: usize| -> [u8; 4] {
            let el = frame
                .elements()
                .iter()
                .find(|e| {
                    e.role() == crate::elements::ElementRole::Point
                        && e.source_rows().is_some_and(|sr| sr.as_slice() == [row])
                })
                .expect("point");
            let b = el.ink_bounds().expect("bounds");
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let cx = (b.left() + b.width() * 0.5).round() as usize;
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let cy = (b.top() + b.height() * 0.5).round() as usize;
            let off = (cy * w + cx) * 4;
            [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]
        };
        assert_eq!(
            pixel_at(42),
            pixel_at(71),
            "raw value 50 must produce identical RGBA under Full shared scale"
        );
        assert_ne!(pixel_at(17), pixel_at(42));
        assert_ne!(pixel_at(42), pixel_at(99));

        // 3. Domain-shared guides remain separate even with identical titles.
        let g1 = Plot::scatter(
            NumericValues::new("x", [0.0, 1.0]),
            NumericValues::new("y", [0.0, 1.0]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new(
            "SharedVal",
            [0.0, 50.0],
        )))
        .color_label("SharedVal")
        .size(900, 600);
        let g2 = Plot::scatter(
            NumericValues::new("x", [0.0, 1.0]),
            NumericValues::new("y", [2.0, 3.0]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new(
            "SharedVal",
            [50.0, 100.0],
        )))
        .color_label("SharedVal");
        let dom_svg = svg_str(
            &g1.overlay(g2)
                .expect("ov")
                .scale_group_with(ScaleShare::Domain, [ref_a, ref_b])
                .expect("sg")
                .render()
                .expect("r"),
        );
        assert_eq!(
            dom_svg.matches(">SharedVal<").count(),
            2,
            "Domain-shared guides must remain separate"
        );

        // 4. Canvas transitive merge of intra-plot (Primary, Added(0)) + Canvas (panel 0, panel 1).
        let p0 = Plot::scatter(
            NumericValues::new("x", [0.0, 1.0]),
            NumericValues::new("y", [0.0, 1.0]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new("v", [0.0, 10.0])))
        .overlay(
            Plot::scatter(
                NumericValues::new("x", [0.0, 1.0]),
                NumericValues::new("y", [1.0, 2.0]),
            )
            .point_color(ColorChannel::numeric(NumericValues::new("v", [10.0, 20.0]))),
        )
        .expect("ov")
        .scale_group_with(
            ScaleShare::Full,
            [
                ScaleRef::at(
                    PanelPath::root(),
                    LayerSlot::Primary,
                    ScaleChannel::PointColor,
                ),
                ScaleRef::at(
                    PanelPath::root(),
                    LayerSlot::Added(0),
                    ScaleChannel::PointColor,
                ),
            ],
        )
        .expect("sg");
        let p1 = Plot::scatter(
            NumericValues::new("x", [0.0, 1.0]),
            NumericValues::new("y", [0.0, 1.0]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new(
            "v",
            [80.0, 100.0],
        )));
        let canvas = crate::Canvas::grid(1, 2)
            .expect("grid")
            .panel(0, 0, p0)
            .expect("p0")
            .panel(0, 1, p1)
            .expect("p1")
            .scale_group_with(
                ScaleShare::Full,
                [
                    ScaleRef::at(
                        PanelPath::root().panel(0, 0),
                        LayerSlot::Primary,
                        ScaleChannel::PointColor,
                    ),
                    ScaleRef::at(
                        PanelPath::root().panel(0, 1),
                        LayerSlot::Primary,
                        ScaleChannel::PointColor,
                    ),
                ],
            )
            .expect("canvas sg");
        assert_eq!(
            canvas.get_scale(&ScaleRef::at(
                PanelPath::root().panel(0, 0),
                LayerSlot::Added(0),
                ScaleChannel::PointColor,
            )),
            Some((0.0, 100.0)),
            "Canvas scale_group must transitively merge with panel intra-plot scale_group"
        );
    }
}
