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
    /// Univariate function overlay adopting the host's independent x-axis window.
    DeferredHostAxis {
        slot: usize,
        target_panels: Vec<PanelPath>,
        appearance: Box<ResolvedTheme>,
        background: Option<crate::theme::CategoricalBackgrounds>,
        channel_guides_visible: bool,
    },
    /// Prepared once under the host operation and ready for all downstream consumers.
    Prepared(Box<PreparedScientificOverlay<'src>>),
}

impl<'src> ScientificOverlaySlot<'src> {
    pub(crate) const fn slot(&self) -> usize {
        match self {
            Self::Empty { slot }
            | Self::Stat { slot, .. }
            | Self::DeferredHostAxis { slot, .. } => *slot,
            Self::Prepared(ov) => ov.slot,
        }
    }

    pub(crate) fn prepared(&self) -> Option<&PreparedScientificOverlay<'src>> {
        match self {
            Self::Empty { .. } | Self::Stat { .. } | Self::DeferredHostAxis { .. } => None,
            Self::Prepared(ov) => Some(ov),
        }
    }

    pub(crate) fn prepared_mut(&mut self) -> Option<&mut PreparedScientificOverlay<'src>> {
        match self {
            Self::Empty { .. } | Self::Stat { .. } | Self::DeferredHostAxis { .. } => None,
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

/// Intervals can extend the exact clock domain beyond every observed center.
/// Layers excluded from domain training still establish the axis kind and zone.
fn observe_interval_domain(
    source: &PlotDescription,
    side: usize,
    selected: Option<&[usize]>,
    include_bounds: bool,
    collector: &mut crate::coordinates::time::TemporalDomainCollector,
    axis_name: &str,
) -> Result<bool> {
    if source.observe_timeline_temporal_domain(
        side,
        selected,
        include_bounds,
        collector,
        axis_name,
    )? {
        return Ok(true);
    }
    if side == 0 {
        if let crate::input::PlotInput::Ohlc { time, .. } = source.input_ref() {
            if time.temporal_kind().is_some() {
                crate::plots::ohlc::observe_ohlc_temporal_domain(
                    collector,
                    time,
                    source.bar_width_spec(),
                    selected,
                    include_bounds,
                    axis_name,
                )?;
                return Ok(true);
            }
        }
    }
    crate::plots::errorbar::observe_errorbar_temporal_domain(
        source,
        side,
        selected,
        include_bounds,
        collector,
        axis_name,
    )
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
    let selected = host_rows.and_then(RowSelection::selected).map(|(s, _)| s);
    let bar_temporal =
        source.observe_bar_temporal_domain(side, selected, &mut collector, axis_name)?;
    if !bar_temporal
        && !observe_interval_domain(source, side, selected, true, &mut collector, axis_name)?
    {
        if let Some(values) = source.temporal_axis_values(is_x) {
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
                let ov_rows = build_row_selection(sci, facet_cell, None)?;
                if let Some(ov_rows) = ov_rows {
                    let selected = ov_rows.selected().map(|(s, _)| s);
                    let interval = observe_interval_domain(
                        &sci.source,
                        side,
                        selected,
                        include_bounds,
                        &mut collector,
                        axis_name,
                    )?;
                    if !interval {
                        if let Some(values) = sci.source.temporal_axis_values(is_x) {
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

#[expect(
    clippy::too_many_lines,
    reason = "collects authored and scientific temporal domains for an independent secondary axis in one pass"
)]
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
                if let Some(ov_rows) = build_row_selection(sci, facet_cell, None)? {
                    let selected = ov_rows.selected().map(|(s, _)| s);
                    let interval = observe_interval_domain(
                        &sci.source,
                        usize::from(!horiz),
                        selected,
                        include_bounds,
                        &mut collector,
                        &axis_name,
                    )?;
                    if !interval {
                        if let Some(values) = sci.source.temporal_axis_values(horiz) {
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
    stat::prepare_layers(panels, partitions)?;
    for panel in panels.iter_mut() {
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
            Some(PreparedFamily::Ecdf(marks)) => marks.ranges(windows).ok().map(|r| r[side]),
            // Use only intervals that form a retained ribbon in this panel.
            Some(PreparedFamily::Line { marks, .. })
                if source.line_band_configured() || source.normal_band_configured() =>
            {
                Some(marks.mark_ranges[side])
            }
            Some(PreparedFamily::SummaryLine(marks)) => Some(marks.mark_ranges()[side]),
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
    host_x_domain: Option<(f64, f64)>,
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
            let (marks, ranges, cats) = crate::plots::scatter::PreparedScatter::new(source, data)?;
            panel.axes = Some(crate::plots::shared_x::prepared::prepare_category_pair(
                &panel,
                ranges.map(Some),
                cats,
            )?);
            panel.family = Some(PreparedFamily::Scatter(marks));
        }
        PlotKind::PartialDependence
        | PlotKind::Line
        | PlotKind::Step
        | PlotKind::Trajectory
        | PlotKind::LinePath => {
            let data = panel.data(operation)?;
            let (marks, ranges, conditions, hues) =
                crate::plots::line::PreparedLine::new_with_host_domain(
                    source,
                    data,
                    None,
                    panel
                        .parent_orders
                        .collectives
                        .as_deref()
                        .map(Vec::as_slice),
                    host_x_domain,
                )?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(crate::plots::shared_x::prepared::prepare_category_pair(
                &panel,
                ranges.map(Some),
                [conditions, None],
            )?);
            panel.family = Some(PreparedFamily::Line {
                kind: source.kind(),
                marks,
            });
        }
        PlotKind::Stem => {
            let data = panel.data(operation)?;
            let (marks, ranges, cats, hues) =
                crate::plots::stem::PreparedStem::new(source, data, None)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(&panel, ranges.map(Some), cats)?);
            panel.family = Some(PreparedFamily::Stem(marks));
        }
        PlotKind::Errorbar => {
            let data = panel.data(operation)?;
            let (marks, ranges, cats, hues) =
                crate::plots::errorbar::PreparedErrorbar::new(source, data)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(&panel, ranges.map(Some), cats)?);
            panel.family = Some(PreparedFamily::Errorbar(marks));
        }
        PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween => {
            let data = panel.data(operation)?;
            let (marks, ranges, cats, hues) =
                crate::plots::fills::prepare(source, data, None, None)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(crate::plots::shared_x::prepared::prepare_category_pair(
                &panel,
                ranges.map(Some),
                cats,
            )?);
            panel.family = Some(PreparedFamily::Fills {
                kind: source.kind(),
                marks: Box::new(marks),
            });
        }
        PlotKind::Strip => {
            let data = panel.data(operation)?;
            let (marks, ranges, cats, hues) =
                crate::plots::scatter::PreparedScatter::new_strip(source, data, None)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(&panel, ranges.map(Some), cats)?);
            panel.family = Some(PreparedFamily::Strip(marks));
        }
        PlotKind::Waffle
        | PlotKind::Table
        | PlotKind::Marginal
        | PlotKind::Matrix
        | PlotKind::Drawing
        | PlotKind::Indicator => {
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
    prepare_panel_axes(&mut panel, false, operation)?;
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
                PlotKind::Indicator
                    | PlotKind::Drawing
                    | PlotKind::Table
                    | PlotKind::Heatmap
                    | PlotKind::ConfusionMatrix
                    | PlotKind::CalendarHeatmap
            ))
        .then(|| panel.appearance.categorical_backgrounds())
        .flatten();
        let channel_guides_visible =
            matches!(sci.source.kind(), PlotKind::Scatter | PlotKind::Strip)
                && crate::orchestrator::registration::channel_guides_visible(panel)
                && !matches!(entry.content.layer_key(), crate::elements::LayerKey::Hidden)
                && sci.source.legend_policy_spec() != crate::guides::LegendPolicy::Hidden;
        let destination = (!matches!(
            panel.source.kind(),
            PlotKind::Heatmap | PlotKind::ConfusionMatrix | PlotKind::CalendarHeatmap
        ) && panel.source.payload.element_overrides.is_empty())
        .then_some(&panel.appearance);
        if sci.source.is_host_axis_function() {
            overlays.push(ScientificOverlaySlot::DeferredHostAxis {
                slot: entry.slot,
                target_panels,
                appearance: Box::new(appearance),
                background,
                channel_guides_visible,
            });
            continue;
        }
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
            None,
        )?;
        overlays.push(ScientificOverlaySlot::Prepared(Box::new(prepared)));
    }
    panel.scientific_overlays = overlays;
    Ok(())
}

/// Resolve any overlaid univariate function layers with `CurveDomain::HostAxis`
/// using the host panel's already-determined independent x-axis window.
pub(crate) fn has_deferred_host_axis_overlays(panel: &PlotRegistrationBuild<'_>) -> bool {
    panel
        .scientific_overlays
        .iter()
        .any(|slot| matches!(slot, ScientificOverlaySlot::DeferredHostAxis { .. }))
}

pub(crate) fn resolve_deferred_host_axis_overlays(
    panel: &mut PlotRegistrationBuild<'_>,
    independent_x_window: Option<(f64, f64)>,
    operation: &OperationContext,
) -> Result<()> {
    if !has_deferred_host_axis_overlays(panel) {
        return Ok(());
    }
    let destination = (!panel.source.kind().uses_heatmap()
        && panel.source.payload.element_overrides.is_empty())
    .then_some(&panel.appearance);
    let added = panel.source.added_layers_spec();
    let old_overlays = std::mem::take(&mut panel.scientific_overlays);
    let mut resolved = Vec::with_capacity(old_overlays.len());
    for slot in old_overlays {
        match slot {
            ScientificOverlaySlot::DeferredHostAxis {
                slot: entry_slot,
                target_panels,
                appearance,
                background,
                channel_guides_visible,
            } => {
                let Some(AddedLayerContent::Scientific(sci)) = added
                    .iter()
                    .find(|entry| entry.slot == entry_slot)
                    .map(|entry| &entry.content)
                else {
                    return Err(Error::Render(
                        "deferred host-axis function overlay entry is missing".into(),
                    ));
                };
                let target_window = match sci.x_axis.as_ref() {
                    Some(axis @ AxisRef::Secondary { side, index }) => {
                        let sec = panel
                            .source
                            .secondary_axes_spec()
                            .iter()
                            .enumerate()
                            .find(|(idx, s)| s.side() == *side && *idx == *index)
                            .map(|(_, s)| s);
                        sec.and_then(|s| s.get_independent())
                            .and_then(|opts| opts.window)
                            .or_else(|| panel.secondary_auto_ranges.get(axis).copied())
                    }
                    _ => independent_x_window,
                };
                let prepared = prepare_overlay_registration(
                    entry_slot,
                    &panel.scope,
                    &panel.secondary_temporal,
                    sci,
                    target_panels,
                    *appearance,
                    destination,
                    RowSelection::Full,
                    operation,
                    background,
                    channel_guides_visible,
                    target_window,
                )?;
                resolved.push(ScientificOverlaySlot::Prepared(Box::new(prepared)));
            }
            other => resolved.push(other),
        }
    }
    panel.scientific_overlays = resolved;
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

/// A configured or nonlinear destination uses observations. Only an
/// automatic linear destination can reuse a donor's display padding.
#[derive(Clone, Copy)]
pub(crate) enum OverlayBounds {
    Automatic,
    Observed,
}

impl OverlayBounds {
    pub(crate) fn automatic(scale: &crate::coordinates::AxisScale) -> Self {
        if scale.is_nonlinear() {
            Self::Observed
        } else {
            Self::Automatic
        }
    }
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
        PlotKind::Scatter | PlotKind::Strip => crate::plots::scatter::measure_overlay_marks(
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
            let positioned = registered.axes.mark_projection(projection);
            let projection = positioned.as_ref().unwrap_or(projection);
            let levels = &registered
                .axes
                .groups(1)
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
        PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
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
        PlotKind::StageFunnel => {
            let PreparedFamily::StageFunnel(ref prepared) = registered.family else {
                return Err(Error::Render("StageFunnel overlay preparation missing".into()).into());
            };
            crate::plots::stage_funnel::measure_overlay_marks(source, prepared, projection, request)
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
            Some(
                ScientificOverlaySlot::Stat { .. } | ScientificOverlaySlot::DeferredHostAxis { .. },
            )
            | None => {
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
        None,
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
mod tests {
    use crate::coordinates::{AxisScale, AxisSide, SecondaryAxis, UnitTransform};
    use crate::data::{Date, DateValues, SourceRows, TimeValues, Timestamp};
    use crate::elements::{
        DrawnSelector, Element, ElementQuery, ElementRole, LayerOrder, LayerSlot, Overlay,
    };
    use crate::output::Format;
    use crate::plots::BarInput;
    use crate::spec::FacetSpec;
    use crate::stats::ScientificResult;
    use crate::{CategoryValues, Drawing, NumericValues, Plot};

    fn check_err<T>(res: crate::Result<T>, needle: &str) {
        let Err(err_val) = res else {
            panic!("expected incompatibility error containing {needle:?}");
        };
        let err = err_val.to_string();
        assert!(
            err.to_lowercase().contains(&needle.to_lowercase()),
            "expected diagnostic containing {needle:?}, got: {err}"
        );
    }

    fn fit_parameters(entry: &crate::stats::ScientificResultEntry) -> (f64, f64) {
        assert_eq!(entry.layers()[0].layer_slot(), Some(LayerSlot::Added(0)));
        let ScientificResult::Fit(fit) = entry.value() else {
            panic!("expected the attached regression's fit");
        };
        let coef = fit.groups()[0].parameters().get_coefficients().unwrap();
        let read = |name: &str| {
            let index = coef
                .keys()
                .iter()
                .position(|k| k == &crate::data::RawKey::from(name))
                .unwrap();
            coef.values().get(index).flatten().unwrap()
        };
        (read("slope"), read("intercept"))
    }

    #[test]
    fn detached_regression_retains_its_fit_and_original_point_ids() -> crate::Result<()> {
        let host = Plot::scatter(
            NumericValues::new("x", [-2., 2.]),
            NumericValues::new("y", [6., 0.]),
        );
        // y = 2x + 3 with residuals [1, -2, 1]. The middle point lies off the fitted line.
        let reg = Plot::regression(
            NumericValues::new("x", [-1., 0., 1.]),
            NumericValues::new("y", [2., 1., 6.]),
        )
        .source_rows(SourceRows::new([101, 103, 107])?);
        let primary = reg.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?;
        let combined = host.add(reg.read_element(&primary)?)?;
        let out = combined.render_with_results()?;
        let [entry] = out.results() else {
            panic!("one attached fit expected")
        };
        let (slope, intercept) = fit_parameters(entry);
        assert!((slope - 2.).abs() < 1e-12 && (intercept - 3.).abs() < 1e-12);
        let frame = combined.render_for_picking()?;
        let point = frame.project((0., 1.))?.unwrap();
        assert!(frame
            .hit_test(point)?
            .iter()
            .any(|hit| hit.element().is_some_and(|element| {
                element.layer_slot() == Some(LayerSlot::Added(0))
                    && element.role() == ElementRole::Point
                    && element
                        .source_rows()
                        .is_some_and(|rows| rows.as_slice() == [103])
            })));
        Ok(())
    }

    #[test]
    fn selected_source_and_split_target_fit_by_key() -> crate::Result<()> {
        let host = Plot::scatter(
            NumericValues::new("x", [0., 4.]),
            NumericValues::new("y", [1., 2.]),
        );
        let reg = Plot::regression(
            NumericValues::new("x", [1., 1., 2., 2., 3., 3.]),
            NumericValues::new("y", [1., 10., 2., 20., 3., 30.]),
        )
        .source_rows(SourceRows::new([10, 20, 30, 40, 50, 60])?);
        let groups = CategoryValues::new("group", ["A", "B", "A", "B", "A", "B"])?;
        let source = reg.clone().facet(FacetSpec::wrap(groups.clone(), 2)?);
        assert!(host.clone().overlay(source.clone()).is_err());
        let selected = host
            .clone()
            .overlay_with(source, Overlay::default().source_view("B"))?
            .render_with_results()?;
        let [entry] = selected.results() else {
            panic!("one selected fit expected")
        };
        assert!((fit_parameters(entry).0 - 10.).abs() < 1e-12);
        let point = DrawnSelector::new()
            .slot(LayerSlot::Added(0))
            .role(ElementRole::Point)
            .row_id(40);
        assert!(selected
            .output()
            .select_drawn(&point)?
            .ink_bounds()
            .is_some());

        let split = host
            .facet(FacetSpec::wrap(
                CategoryValues::new("group", ["B", "A"])?,
                2,
            )?)
            .overlay_with(reg, Overlay::split(groups))?
            .render_with_results()?;
        let [b, a] = split.results() else {
            panic!("one fit per host panel expected")
        };
        assert_eq!(b.panel(), &crate::layout::PanelPath::root().facet("B"));
        assert_eq!(a.panel(), &crate::layout::PanelPath::root().facet("A"));
        assert!((fit_parameters(b).0 - 10.).abs() < 1e-12);
        assert!((fit_parameters(a).0 - 1.).abs() < 1e-12);
        Ok(())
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
    fn each_scientific_overlay_is_prepared_once_for_results_and_replay() {
        use super::SCIENTIFIC_OVERLAY_PREPARATIONS;

        let host = Plot::scatter(
            NumericValues::new("x", [0.0, 1.0, 2.0]),
            NumericValues::new("y", [1.0, 2.0, 3.0]),
        )
        .size(400, 300);
        let reg = Plot::regression(
            NumericValues::new("x", [0.0, 1.0, 2.0, 3.0]),
            NumericValues::new("y", [1.0, 3.5, 4.0, 8.0]),
        );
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

        SCIENTIFIC_OVERLAY_PREPARATIONS.with(|c| c.set(0));
        let with_res = combined.render_with_results().expect("render_with_results");
        assert_eq!(
            SCIENTIFIC_OVERLAY_PREPARATIONS.with(std::cell::Cell::get),
            2,
            "render_with_results must prepare each of the 2 scientific overlay occurrences exactly once"
        );
        with_res.output().encode(Format::svg()).expect("replay");
        assert_eq!(
            SCIENTIFIC_OVERLAY_PREPARATIONS.with(std::cell::Cell::get),
            2,
            "output replay must not re-prepare scientific overlays"
        );
    }

    #[test]
    fn temporal_overlay_rebases_its_origin_into_the_host_window() -> crate::Result<()> {
        const T: i128 = 1_800_000_000_000_000_000;
        let times = |a: i128, b: i128| TimeValues::unix_ns("t", [Some(T + a), Some(T + b)]);
        let host = Plot::scatter(times(0, 100)?, NumericValues::new("y", [1., 2.]));
        let src = Plot::scatter(times(50, 75)?, NumericValues::new("y", [3., 4.]))
            .source_rows(SourceRows::new([17, 42])?);
        let frame = host.overlay(src)?.render_for_picking()?;
        // An independently chosen origin would put the first overlay point at T.
        let mid = frame
            .project((Timestamp::from_unix_ns(T + 50)?, 3.))?
            .unwrap();
        assert!(frame.hit_test(mid)?.iter().any(|hit| hit
            .element()
            .is_some_and(|e| e.layer_slot() == Some(LayerSlot::Added(0))
                && e.source_rows().is_some_and(|r| r.as_slice() == [17]))));
        Ok(())
    }

    #[test]
    fn typed_data_position_picking_and_exact_1ns_project_unproject() -> crate::Result<()> {
        use crate::coordinates::Inverse2D;

        const T: i128 = 1_800_000_000_000_000_000;
        let start = Timestamp::from_unix_ns(T)?;
        let end = Timestamp::from_unix_ns(T + 1)?;
        let frame = Plot::scatter(
            TimeValues::unix_ns("t", [Some(T), Some(T + 1)])?,
            NumericValues::new("y", [1., 2.]),
        )
        .x_limits(start, end)
        .y_limits(0., 3.)
        .render_for_picking()?;
        assert!(frame.project((1., 2.)).is_err());
        let at = frame
            .project((Timestamp::from_unix_ns(T + 1)?, 2.))?
            .unwrap();
        let Inverse2D::Unique(back) = frame.unproject(at)? else {
            panic!("expected unique inverse")
        };
        assert_eq!(back.get_x().get_instant_value().unwrap().unix_ns(), T + 1);
        // The axis spine may occlude the rightmost point at this exact window edge.
        let instant = frame
            .elements()
            .iter()
            .filter(|e| e.role() == ElementRole::Point)
            .filter_map(|e| e.data_position())
            .find(|p| p.get_y().get_numeric_value() == Some(2.))
            .unwrap();
        assert_eq!(
            instant.get_x().get_instant_value().unwrap().unix_ns(),
            T + 1
        );
        Ok(())
    }

    #[test]
    fn category_union_uses_raw_keys_across_overlay_namespaces() -> crate::Result<()> {
        use crate::data::{KeyValues, RawKey, RawKeyValues};
        let shared = RawKey::Tuple(vec![RawKey::from("both"), RawKey::from(2_i64)]);
        let bar = |local: &str, first: i64, height: f64| -> crate::Result<_> {
            let keys = RawKeyValues::new("cat", [RawKey::from(first), shared.clone()])?;
            let cats = CategoryValues::new("cat", ["same", local])?
                .with_key_values(KeyValues::Raw(keys))?;
            Ok(Plot::bar(
                cats,
                BarInput::estimates(NumericValues::new("est", [1., height])),
            ))
        };
        // Different keys share a token; the same key has two different local tokens.
        let frame = bar("a", 7_i64, 4.)?
            .overlay(bar("b", 9_i64, 2.)?)?
            .render_for_picking()?;
        let x = |key: RawKey| frame.project((key, 1.)).unwrap().unwrap().0;
        assert!(
            x(RawKey::from(7_i64)) < x(shared.clone())
                && x(shared.clone()) < x(RawKey::from(9_i64))
        );
        for (value, layer) in [(1., LayerSlot::Added(0)), (3., LayerSlot::Primary)] {
            let pt = frame.project((shared.clone(), value))?.unwrap();
            assert!(frame.hit_test(pt)?.iter().any(|hit| hit
                .element()
                .is_some_and(|e| e.role() == ElementRole::Bar && e.layer_slot() == Some(layer))));
        }
        Ok(())
    }
}
