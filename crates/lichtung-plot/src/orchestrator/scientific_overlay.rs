//! Native scientific overlay preparation, projection mapping, mark measurement,
//! automatic domain/category extraction, and scientific result collection (`B04` / `02` / `01a`).
//!
//! Every compatible single-panel scientific family reuses its exact native `Prepared*`
//! semantics and native `measure_marks` / `measure_overlay_marks` emitter through
//! [`crate::elements::primary_emit::PrimaryOverrideBackend`] — never flattening statistics
//! into ad-hoc authored shapes.

use std::sync::Arc;

use crate::builder::{AddedLayerContent, PlotDescription, ScientificLayer};
use crate::coordinates::space::HostCategoryMap;
use crate::coordinates::{AxisRef, AxisScale, SecondaryAxisKind};
use crate::decorations::legend::discrete::scoped::SUPPRESSED_GUIDES;
use crate::elements::model::LocalEditRecord;
use crate::elements::overlay::{
    facet_mask_for_spec, independent_secondary_auto_bounds, plot_axis_domain_kinds,
    split_mask_for_cols,
};
use crate::elements::primary_emit::{PrimaryOverrideBackend, PrimaryRenderContext};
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
use crate::orchestrator::elements_draw::PickRefContext;
use crate::orchestrator::registration::{
    select_rows, CategoricalBinding, DisplayExtent, ParentOrders, PlotOccurrenceId,
    PlotRegistration, PlotRegistrationBuild, PlotScopePolicy, PreparedFamily, RowSelection, Scope,
};
use crate::orchestrator::root::RootSource;
use crate::plots::shared_x::prepared::{
    prepare_line_plot, prepare_pair_axes, prepare_plot_registration, prepare_reference_plot,
    prepare_scatter_plot,
};
use crate::render::backend::Backend;
use crate::spec::{PlotKind, PlotMeasureContext};
use crate::stats::ScientificResultEntry;
use crate::style::{BlendMode, Isolation};
use crate::text::TextRequestContext;
use crate::theme::{AccentColors, AccentPalette, MarkTheme, OpaqueColor, ResolvedTheme};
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
    /// Matched zero source rows after `source_view`/`split` filtering in this occurrence.
    Empty { slot: usize },
    /// Prepared once under the host operation and ready for all downstream consumers.
    Prepared(Box<PreparedScientificOverlay<'src>>),
}

impl<'src> ScientificOverlaySlot<'src> {
    pub(crate) const fn slot(&self) -> usize {
        match self {
            Self::Empty { slot } => *slot,
            Self::Prepared(ov) => ov.slot,
        }
    }

    pub(crate) fn prepared(&self) -> Option<&PreparedScientificOverlay<'src>> {
        match self {
            Self::Empty { .. } => None,
            Self::Prepared(ov) => Some(ov),
        }
    }

    pub(crate) fn prepared_mut(&mut self) -> Option<&mut PreparedScientificOverlay<'src>> {
        match self {
            Self::Empty { .. } => None,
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
            .field("slot", &self.primary_context.layer_slot)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl MeasuredScientificDraw {
    /// Replay the frozen native scientific marks through [`PrimaryOverrideBackend`].
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        if let Some((opacity, blend, isolation)) = self.layer_group {
            backend.begin_composite_group(opacity, blend, isolation)?;
        }
        let mut wrapped = PrimaryOverrideBackend::new(backend, &self.source, &self.primary_context);
        let begin = wrapped.begin_primary_root_effects();
        let drawn = match begin {
            Ok(()) => self.marks.draw(&self.owner, &self.source, &mut wrapped),
            Err(err) => Err(err),
        };
        let finished = wrapped.finish();
        if self.layer_group.is_some() {
            backend.end_composite_group()?;
        }
        drawn?;
        finished?;
        Ok(())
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
    if let Some(explicit) = sci.source.theme_spec() {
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
            let new_palette = AccentPalette::new(rotated)?;
            let m = &appearance.marks;
            appearance.marks = MarkTheme::new(
                new_palette,
                m.get_points().clone(),
                m.get_fills().clone(),
                m.get_data_lines().clone(),
                m.get_neutral_paints().clone(),
                m.get_strokes().clone(),
                m.get_cells().clone(),
                m.get_extents().clone(),
            )?;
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
        numeric_owner,
        axis_numeric_owner,
        rows,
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
                let row_mask = facet_cell.and_then(|cell| {
                    split_mask_for_cols(layer.split.as_ref(), layer.split_col.as_ref(), cell)
                });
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

fn collect_secondary_temporal_domain(
    source: &PlotDescription,
    sec: &crate::coordinates::SecondaryAxis,
    index: usize,
    facet_cell: Option<&FacetCell>,
    panel_path: &PanelPath,
) -> Result<(
    crate::coordinates::time::TemporalDomainCollector,
    Option<(i128, i128)>,
)> {
    use crate::coordinates::time::TemporalDomainCollector;
    let mut collector = TemporalDomainCollector::default();
    let eff = source.effective_secondary_axis(sec, index, facet_cell, panel_path)?;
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
                let row_mask = facet_cell.and_then(|cell| {
                    split_mask_for_cols(layer.split.as_ref(), layer.split_col.as_ref(), cell)
                });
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

fn populate_panel_secondary_temporal(panels: &mut [PlotRegistrationBuild<'_>]) -> Result<()> {
    if panels
        .iter()
        .all(|p| p.source.secondary_axes_spec().is_empty())
    {
        return Ok(());
    }
    let mut per_panel: Vec<std::collections::HashMap<AxisRef, CollectedTemporal>> =
        Vec::with_capacity(panels.len());
    for panel in panels.iter() {
        let mut map = std::collections::HashMap::new();
        let source = panel.source;
        let facet_cell = panel.scope.numeric_owner.original_facet.as_ref();
        let panel_path = panel.scope.panel_path();
        let mut decl_counts = [0_usize; 4];
        for sec in source.secondary_axes_spec() {
            let side = sec.side();
            let bucket = match side {
                crate::coordinates::AxisSide::Top => 0,
                crate::coordinates::AxisSide::Right => 1,
                crate::coordinates::AxisSide::Bottom => 2,
                crate::coordinates::AxisSide::Left => 3,
            };
            let index = decl_counts[bucket];
            decl_counts[bucket] += 1;
            let (col, win) =
                collect_secondary_temporal_domain(source, sec, index, facet_cell, &panel_path)?;
            if col.kind.is_some() {
                map.insert(AxisRef::Secondary { side, index }, (col, win));
            }
        }
        per_panel.push(map);
    }
    let mut resolved = Vec::with_capacity(panels.len());
    for (idx, panel) in panels.iter().enumerate() {
        let mut out = std::collections::HashMap::new();
        let source = panel.source;
        let is_faceted = panel.scope.numeric_owner.original_facet.is_some();
        for (axis_ref, (local_col, local_win)) in &per_panel[idx] {
            let AxisRef::Secondary { side, .. } = axis_ref else {
                continue;
            };
            let horiz = side.is_horizontal();
            let is_fixed_facet = is_faceted
                && source.facet_spec().is_some_and(|spec| {
                    use crate::spec::FacetScales;
                    match spec.scale_policy() {
                        FacetScales::Fixed => true,
                        FacetScales::Free => false,
                        FacetScales::FreeX => !horiz,
                        FacetScales::FreeY => horiz,
                    }
                });
            let mut merged = local_col.clone();
            if is_fixed_facet || (merged.bounds.is_none() && local_win.is_none()) {
                let axis_name = format!("secondary axis {axis_ref:?}");
                for (other_idx, other_panel) in panels.iter().enumerate() {
                    if other_idx == idx || !std::ptr::eq(other_panel.source, source) {
                        continue;
                    }
                    if let Some((other_col, _)) = per_panel[other_idx].get(axis_ref) {
                        merged.merge_from(other_col, true, &axis_name)?;
                    }
                }
            }
            if let Some(prepared) = merged.build(*local_win)? {
                out.insert(axis_ref.clone(), prepared);
            }
        }
        resolved.push(out);
    }
    for (panel, map) in panels.iter_mut().zip(resolved) {
        panel.secondary_temporal = map;
    }
    Ok(())
}

/// Unify exact `i128` temporal domains, origins, divisors, and default display timezones for
/// single or faceted `Plot` registrations BEFORE converting any observation to relative `f64`.
pub(crate) fn unify_plot_temporal_axes(
    panels: &mut [PlotRegistrationBuild<'_>],
    composition: &crate::orchestrator::root::PreparedComposition,
) -> Result<()> {
    use crate::coordinates::time::TemporalDomainCollector;
    if panels.is_empty() {
        return Ok(());
    }
    let shared_sides = match composition {
        crate::orchestrator::root::PreparedComposition::Facets(topo) => [
            !topo.shared_axis_members[0].is_empty(),
            !topo.shared_axis_members[1].is_empty(),
        ],
        _ => [false, false],
    };
    let mut per_panel: Vec<[CollectedTemporal; 2]> = Vec::with_capacity(panels.len());
    for panel in panels.iter() {
        let facet_cell = panel.scope.numeric_owner.original_facet.as_ref();
        let panel_path = panel.scope.panel_path();
        let x = collect_primary_temporal_domain(
            panel.source,
            0,
            Some(&panel.scope.rows),
            facet_cell,
            Some(&panel_path),
        )?;
        let y = collect_primary_temporal_domain(
            panel.source,
            1,
            Some(&panel.scope.rows),
            facet_cell,
            Some(&panel_path),
        )?;
        per_panel.push([x, y]);
    }
    for side in 0..2 {
        let axis_name = if side == 0 { "x-axis" } else { "y-axis" };
        let mut pooled = TemporalDomainCollector::default();
        for entry in &per_panel {
            pooled.merge_from(&entry[side].0, true, axis_name)?;
        }
        if pooled.kind.is_none() {
            continue;
        }
        for (idx, panel) in panels.iter_mut().enumerate() {
            let (local_col, local_win) = &per_panel[idx][side];
            let effective_col = if shared_sides[side] || local_col.bounds.is_none() {
                &pooled
            } else {
                local_col
            };
            let prepared = effective_col.build(*local_win)?;
            if let Some(ref temp) = prepared {
                let spec = if side == 0 {
                    panel.source.x_axis_spec()
                } else {
                    panel.source.y_axis_spec()
                };
                if let Some(exact) = &spec.temporal_exact_ticks {
                    temp.validate_exact_ticks(exact, (temp.lower, temp.upper), axis_name)?;
                }
            }
            panel.scope.temporal_axes[side] = prepared;
        }
    }
    populate_panel_secondary_temporal(panels)?;
    Ok(())
}

/// Unify exact `i128` temporal domains, origins, and divisors across placed `Canvas` panels
/// (including `x_range_groups`, Y `extra_range_groups`, and independent secondary `extra_range_groups`)
/// BEFORE preparing scientific overlays or converting observations to relative `f64`.
#[expect(
    clippy::too_many_lines,
    reason = "coordinates primary X/Y and independent secondary Canvas range groups in exact integer precision"
)]
pub(crate) fn unify_canvas_temporal_axes(
    panels: &mut [PlotRegistrationBuild<'_>],
    slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
    x_range_groups: &[Vec<usize>],
    x_range_shares: &[crate::scales::RangeShare],
    extra_range_groups: &[(AxisRef, crate::scales::RangeShare, Vec<usize>)],
) -> Result<()> {
    use crate::coordinates::time::TemporalDomainCollector;
    use crate::orchestrator::root::CanvasAnchor;
    let mut primary: Vec<[CollectedTemporal; 2]> = Vec::with_capacity(panels.len());
    for panel in panels.iter() {
        let panel_path = panel.scope.panel_path();
        let x = collect_primary_temporal_domain(
            panel.source,
            0,
            Some(&panel.scope.rows),
            None,
            Some(&panel_path),
        )?;
        let y = collect_primary_temporal_domain(
            panel.source,
            1,
            Some(&panel.scope.rows),
            None,
            Some(&panel_path),
        )?;
        primary.push([x, y]);
    }
    let panel_slot_of = |grid_idx: usize| -> Option<usize> {
        match slots.get(grid_idx)?.as_ref()? {
            CanvasAnchor::Plot(id) => Some(id.slot),
            CanvasAnchor::Text | CanvasAnchor::Fixed => None,
        }
    };

    let mut unified_primary: Vec<[Option<crate::coordinates::time::PreparedTemporalAxis>; 2]> =
        vec![[None, None]; panels.len()];
    for (g_idx, group) in x_range_groups.iter().enumerate() {
        let is_ticks = x_range_shares
            .get(g_idx)
            .is_some_and(|s| *s == crate::scales::RangeShare::Ticks);
        let member_slots: Vec<usize> = group.iter().copied().filter_map(panel_slot_of).collect();
        if member_slots.is_empty() {
            continue;
        }
        let any_temp = member_slots.iter().any(|&s| primary[s][0].0.kind.is_some());
        let any_non = member_slots.iter().any(|&s| primary[s][0].0.kind.is_none());
        if any_temp && any_non {
            return Err(Error::Data(
                "canvas x-range group cannot mix numeric and temporal x axes".into(),
            ));
        }
        if !any_temp {
            continue;
        }
        let mut pooled = TemporalDomainCollector::default();
        for &s in &member_slots {
            let local_kind = primary[s][0].0.kind;
            if let (Some(prev), Some(curr)) = (pooled.kind, local_kind) {
                if prev != curr {
                    return Err(Error::Data(
                        "canvas x-range group cannot mix incompatible temporal axis kinds".into(),
                    ));
                }
            }
            pooled.merge_from(&primary[s][0].0, !is_ticks, "x-axis")?;
        }
        for &s in &member_slots {
            let mut per_member = pooled.clone();
            if is_ticks {
                per_member.zone_state = primary[s][0].0.zone_state.clone();
            }
            unified_primary[s][0] = per_member.build(primary[s][0].1)?;
        }
    }
    for (axis, share, group) in extra_range_groups {
        if *axis != AxisRef::Y {
            continue;
        }
        let is_ticks = *share == crate::scales::RangeShare::Ticks;
        let member_slots: Vec<usize> = group.iter().copied().filter_map(panel_slot_of).collect();
        if member_slots.is_empty() {
            continue;
        }
        let any_temp = member_slots.iter().any(|&s| primary[s][1].0.kind.is_some());
        let any_non = member_slots.iter().any(|&s| primary[s][1].0.kind.is_none());
        if any_temp && any_non {
            return Err(Error::Data(
                "canvas y-range group cannot mix numeric and temporal y axes".into(),
            ));
        }
        if !any_temp {
            continue;
        }
        let mut pooled = TemporalDomainCollector::default();
        for &s in &member_slots {
            let local_kind = primary[s][1].0.kind;
            if let (Some(prev), Some(curr)) = (pooled.kind, local_kind) {
                if prev != curr {
                    return Err(Error::Data(
                        "canvas y-range group cannot mix incompatible temporal axis kinds".into(),
                    ));
                }
            }
            pooled.merge_from(&primary[s][1].0, !is_ticks, "y-axis")?;
        }
        for &s in &member_slots {
            let mut per_member = pooled.clone();
            if is_ticks {
                per_member.zone_state = primary[s][1].0.zone_state.clone();
            }
            unified_primary[s][1] = per_member.build(primary[s][1].1)?;
        }
    }
    for (s, panel) in panels.iter_mut().enumerate() {
        for side in 0..2 {
            let axis = match unified_primary[s][side].take() {
                Some(t) => Some(t),
                None => primary[s][side].0.build(primary[s][side].1)?,
            };
            panel.scope.temporal_axes[side] = axis;
        }
    }

    populate_panel_secondary_temporal(panels)?;
    for (axis, share, group) in extra_range_groups {
        let AxisRef::Secondary { side, index } = axis else {
            continue;
        };
        let is_ticks = *share == crate::scales::RangeShare::Ticks;
        let member_slots: Vec<usize> = group.iter().copied().filter_map(panel_slot_of).collect();
        if member_slots.is_empty() {
            continue;
        }
        let any_temp = member_slots
            .iter()
            .any(|&s| panels[s].secondary_temporal.contains_key(axis));
        if !any_temp {
            continue;
        }
        let any_non = member_slots
            .iter()
            .any(|&s| !panels[s].secondary_temporal.contains_key(axis));
        if any_non {
            return Err(Error::Data(
                format!(
                    "canvas secondary range group for {axis:?} cannot mix numeric and temporal axes"
                )
                .into(),
            ));
        }
        let mut pooled = TemporalDomainCollector::default();
        let mut explicit_win: Option<(i128, i128)> = None;
        let axis_name = format!("secondary axis {side:?}[{index}]");
        let mut display_zone = None;
        for &s in &member_slots {
            let source = panels[s].source;
            let Some(sec) = source.get_secondary_axis_spec(axis) else {
                continue;
            };
            let panel_path = panels[s].scope.panel_path();
            let (col, win) =
                collect_secondary_temporal_domain(source, sec, *index, None, &panel_path)?;
            if is_ticks {
                let effective = source.effective_secondary_axis(sec, *index, None, &panel_path)?;
                let policy = effective.get_options().time_generation.as_ref();
                if let Some(zone) = panels[s].secondary_temporal[axis].effective_zone(policy) {
                    if display_zone.as_ref().is_some_and(|first| first != &zone) {
                        return Err(Error::Data(
                            format!(
                                "{axis_name}: shared ticks require matching temporal display zones"
                            )
                            .into(),
                        ));
                    }
                    display_zone = Some(zone);
                }
            }
            pooled.merge_from(&col, !is_ticks, &axis_name)?;
            if let Some(w) = win {
                if let Some(prev) = explicit_win {
                    if prev != w {
                        return Err(Error::Data(
                            format!(
                                "canvas secondary range group for {axis:?} has conflicting explicit temporal limits"
                            )
                            .into(),
                        ));
                    }
                } else {
                    explicit_win = Some(w);
                }
            }
        }
        for &s in &member_slots {
            let mut per_member = pooled.clone();
            if is_ticks {
                if let Some(existing) = panels[s].secondary_temporal.get(axis) {
                    per_member.zone_state = existing
                        .default_zone
                        .as_ref()
                        .map_or(crate::coordinates::time::ZoneMergeState::UtcFallback, |z| {
                            crate::coordinates::time::ZoneMergeState::Unique(z.clone())
                        });
                }
            }
            if let Some(prep) = per_member.build(explicit_win)? {
                panels[s].secondary_temporal.insert(axis.clone(), prep);
            }
        }
    }
    Ok(())
}

fn extract_raw_bounds(
    source: &PlotDescription,
    panel: &PlotRegistrationBuild<'_>,
) -> [Option<(f64, f64)>; 2] {
    let kinds = plot_axis_domain_kinds(source);
    let mut out = [None, None];
    for (side, slot) in out.iter_mut().enumerate() {
        if kinds[side].is_categorical() {
            continue;
        }
        let pair: Option<(f64, f64)> = match panel.family.as_ref() {
            Some(PreparedFamily::Density(marks)) => marks.ranges(source).ok().map(|r| r[side]),
            Some(PreparedFamily::Qq(marks)) => marks.ranges(source).ok().map(|r| r[side]),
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
    rows: RowSelection,
    operation: &OperationContext,
) -> Result<PreparedScientificOverlay<'src>> {
    #[cfg(test)]
    SCIENTIFIC_OVERLAY_PREPARATIONS.with(|count| count.set(count.get() + 1));

    let source = &sci.source;
    source.validate_value_alignment()?;
    source.validate_channel_configuration(source.kind())?;
    source.configured_source_rows()?;
    let scope = build_overlay_scope(
        host_scope,
        host_secondary_temporal,
        sci,
        entry_slot,
        source,
        rows,
    )?;
    let row_source = crate::data::source::RowSourceContext::new(source, &scope, operation);
    row_source.check(source, &scope, operation)?;
    let mut policy = PlotScopePolicy::for_source(source, None);
    policy.discrete_guide_use = crate::decorations::legend::discrete::scoped::GuideUse::Hidden;
    let mut panel = PlotRegistrationBuild {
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
        secondary_auto_ranges: std::collections::HashMap::new(),
        secondary_temporal: std::collections::HashMap::new(),
    };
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
        PlotKind::Marginal | PlotKind::Matrix | PlotKind::Drawing => {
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
    match source.kind() {
        PlotKind::Scatter => {
            prepare_scatter_plot(source, &mut panel, None)?;
        }
        PlotKind::Line | PlotKind::Trajectory | PlotKind::LinePath => {
            prepare_line_plot(source, &mut panel, None)?;
        }
        _ => {
            prepare_reference_plot(source, &mut panel, None, false, operation)?;
        }
    }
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
    )?;
    let family = panel
        .family
        .ok_or_else(|| Error::Render("prepared overlay family is missing".into()))?;
    let registration = PlotRegistration {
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
        secondary_auto_ranges: std::collections::HashMap::new(),
        secondary_temporal: std::collections::HashMap::new(),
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
    let mut overlays = Vec::new();
    for entry in added {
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
                if !target.matches_panel(facet_cell, &host_panel) {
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
        let prepared = prepare_overlay_registration(
            entry.slot,
            &panel.scope,
            &panel.secondary_temporal,
            sci,
            target_panels,
            appearance,
            rows,
            operation,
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
pub(crate) fn populate_secondary_auto_ranges(panels: &mut [PlotRegistrationBuild<'_>]) {
    if panels
        .iter()
        .all(|p| p.source.secondary_axes_spec().is_empty())
    {
        return;
    }
    let computed: Vec<std::collections::HashMap<AxisRef, (f64, f64)>> = panels
        .iter()
        .map(|panel| {
            let mut map = std::collections::HashMap::new();
            let source = panel.source;
            if source.secondary_axes_spec().is_empty() {
                return map;
            }
            let facet_cell = panel.scope.numeric_owner.original_facet.as_ref();
            let panel_path = panel.scope.panel_path();
            let mut decl_counts = [0_usize; 4];
            for sec in source.secondary_axes_spec() {
                let side = sec.side();
                let bucket = match side {
                    crate::coordinates::AxisSide::Top => 0,
                    crate::coordinates::AxisSide::Right => 1,
                    crate::coordinates::AxisSide::Bottom => 2,
                    crate::coordinates::AxisSide::Left => 3,
                };
                let index = decl_counts[bucket];
                decl_counts[bucket] += 1;
                if !matches!(sec.kind(), SecondaryAxisKind::Independent) {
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
                            .filter(|other| std::ptr::eq(other.source, source))
                            .map(|other| other.scientific_overlays.as_slice())
                            .collect()
                    } else {
                        vec![panel.scientific_overlays.as_slice()]
                    };
                if let Some(bounds) = independent_secondary_auto_bounds(
                    source,
                    side,
                    index,
                    horizontal,
                    facet_cell,
                    Some(&panel_path),
                    &overlay_slices,
                ) {
                    map.insert(AxisRef::Secondary { side, index }, bounds);
                }
            }
            map
        })
        .collect();
    for (panel, map) in panels.iter_mut().zip(computed) {
        panel.secondary_auto_ranges = map;
    }
}

/// Include the already-prepared unpadded numeric `(min, max)` bounds contributed by `ov`.
pub(crate) fn overlay_axis_bounds(
    ov: &PreparedScientificOverlay<'_>,
    horizontal: bool,
    acc: &mut Option<(f64, f64)>,
) {
    let side = usize::from(!horizontal);
    if let Some((lo, hi)) = ov.raw_bounds[side] {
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
    shared_secondary: &std::collections::HashMap<AxisRef, ((f64, f64), Option<f64>)>,
    facet_cell: Option<&FacetCell>,
    active_panel: &PanelPath,
    sci: &ScientificLayer,
    registered: &PlotRegistration<'_>,
) -> Result<Projection> {
    let resolve_axis = |assigned: Option<&AxisRef>,
                        horizontal: bool|
     -> (
        (f64, f64),
        AxisScale,
        bool,
        Vec<crate::coordinates::AxisInterval>,
    ) {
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
            return default;
        };
        let Some(base_sec) = host_source
            .secondary_axes_spec()
            .iter()
            .filter(|s| s.side() == *side)
            .nth(*index)
        else {
            return default;
        };
        let Ok(sec) =
            host_source.effective_secondary_axis(base_sec, *index, facet_cell, active_panel)
        else {
            return default;
        };
        if !matches!(sec.kind(), SecondaryAxisKind::Independent) {
            return default;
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
            .or_else(|| shared_secondary.get(axis).map(|(sr, _)| *sr))
            .or_else(|| host_source.shared_secondary_range(axis).map(|(sr, _)| sr))
            .or(opts.window)
            .or_else(|| host_registered.secondary_auto_ranges.get(axis).copied())
            .or_else(|| {
                let slices = [host_registered.scientific_overlays.as_slice()];
                independent_secondary_auto_bounds(
                    host_source,
                    *side,
                    *index,
                    horizontal,
                    facet_cell,
                    Some(active_panel),
                    &slices,
                )
            })
            .or(src_fallback)
            .unwrap_or(default.0);
        (
            range,
            opts.scale.clone(),
            opts.reversed,
            opts.breaks.clone(),
        )
    };

    let (x_range, x_scale, x_rev, x_breaks) = resolve_axis(sci.x_axis.as_ref(), true);
    let (y_range, y_scale, y_rev, y_breaks) = resolve_axis(sci.y_axis.as_ref(), false);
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
    let mut slot_remap: [Option<Arc<[f64]>>; 2] = [None, None];
    let mut cat_counts: [Option<usize>; 2] = [None, None];
    for side in 0..2 {
        let is_secondary = if side == 0 {
            matches!(sci.x_axis, Some(AxisRef::Secondary { .. }))
        } else {
            matches!(sci.y_axis, Some(AxisRef::Secondary { .. }))
        };
        if is_secondary || !src_kinds[side].is_categorical() {
            continue;
        }
        let Some(src_cats) = registered.axes.categories(side) else {
            continue;
        };
        let n = src_cats.raw.len();
        if n == 0 {
            continue;
        }
        cat_counts[side] = Some(n);
        if let Some(host_map) = host_categories[side] {
            let src_reversed = side == 1 && src_kinds[1].is_reversed_categorical();
            let mut centers = vec![0.0_f64; n];
            let mut needs_remap = false;
            for (i, src_key) in src_cats.keys.iter().enumerate() {
                let local_slot = if src_reversed { n - 1 - i } else { i };
                #[expect(clippy::cast_precision_loss, reason = "bounded category index")]
                let default_center = local_slot as f64 + 0.5;
                let host_center = host_map
                    .iter()
                    .find_map(|(hk, pos)| (hk == src_key).then_some(*pos))
                    .unwrap_or(default_center);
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
            host_layer_group_override(
                host.source,
                &self.registration.source.identity,
                scoped.then_some(target),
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
    pick_ref: Option<PickRefContext<'_>>,
    shared_secondary: &std::collections::HashMap<AxisRef, ((f64, f64), Option<f64>)>,
    host_categories: [Option<&HostCategoryMap>; 2],
) -> Result<Option<MeasuredScientificDraw>> {
    if !sci.visible {
        return Ok(None);
    }
    let default_panel = PanelPath::root();
    let active_panel = pick_ref.map_or(&default_panel, |(_, _, _, p)| p);
    let occ = (facet_cell.is_some()
        || matches!(host_source.kind(), PlotKind::Marginal | PlotKind::Matrix))
    .then_some(active_panel);
    let (ov_visible, layer_group) =
        host_layer_group_override(host_source, &sci.source.identity, occ);
    if !ov_visible {
        return Ok(None);
    }
    if let Some(target) = &sci.facet_target {
        if !target.matches_panel(facet_cell, active_panel) {
            return Ok(None);
        }
    }
    let registered =
        match find_overlay_slot(&host_context.registered.scientific_overlays, entry_slot) {
            Some(ScientificOverlaySlot::Prepared(ov)) => &ov.registration,
            Some(ScientificOverlaySlot::Empty { .. }) => return Ok(None),
            None => {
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
    let marks_res: std::result::Result<Arc<SelectedMarkPlan>, PlanError> = match sci.source.kind() {
        PlotKind::Beeswarm => {
            let PreparedFamily::Beeswarm(ref prepared) = registered.family else {
                return Err(Error::Render("Beeswarm overlay preparation missing".into()));
            };
            let levels = &registered
                .axes
                .categories(1)
                .ok_or_else(|| Error::Render("Beeswarm overlay categories missing".into()))?
                .raw;
            crate::plots::beeswarm::measure_overlay_marks(
                &sci.source,
                prepared,
                levels,
                &overlay_proj,
                &ov_request,
            )
        }
        PlotKind::Heatmap => {
            let PreparedFamily::Heatmap(ref prepared) = registered.family else {
                return Err(Error::Render("Heatmap overlay preparation missing".into()));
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
                &sci.source,
                prepared,
                [x_levels.as_slice(), y_levels.as_slice()],
                &overlay_proj,
                &ov_request,
                host_context.fit_scope,
            )
        }
        PlotKind::Waterfall => {
            let PreparedFamily::Waterfall(ref prepared) = registered.family else {
                return Err(Error::Render(
                    "Waterfall overlay preparation missing".into(),
                ));
            };
            crate::plots::waterfall::measure_overlay_marks(
                &sci.source,
                prepared,
                &overlay_proj,
                &ov_request,
            )
        }
        _ => measure_selected_interior(&ov_ctx, &ov_layout, &ov_request).map(|m| m.marks),
    };
    let marks = marks_res.map_err(PlanError::into_error)?;

    let (root_id, placement_id, declaring_panel, panel_path) = match pick_ref {
        Some((r, p, dp, pp)) => (r.clone(), p.clone(), dp.clone(), pp.clone()),
        None => (
            host_source.identity.clone(),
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
        placement_id,
        declaring_panel,
        panel_path: panel_path.clone(),
        is_facet_panel: facet_cell.is_some(),
        root_size,
        projection: overlay_proj,
        pick_collector: host_context.operation.pick_collector.clone(),
        drawn_collector: Arc::clone(&host_context.operation.drawn_collector),
        layer_slot: LayerSlot::Added(entry_slot),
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

/// Collect exact owning [`ScientificResultEntry`] readbacks for every visible overlaid/added
/// [`ScientificLayer`] across `plots`, keyed by `LayerSlot::Added(slot)` [`ElementRef`].
pub(crate) fn collect_scientific_overlay_results(
    source: RootSource<'_>,
    plots: &[PlotRegistration<'_>],
    operation: &OperationContext,
    results: &mut Vec<ScientificResultEntry>,
) -> Result<()> {
    for registered in plots {
        for slot in &registered.scientific_overlays {
            let Some(ov) = slot.prepared() else {
                continue;
            };
            for target_panel in &ov.target_panels {
                let layer_ref = added_layer_ref(source, target_panel, ov.slot)?;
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

fn added_layer_ref(source: RootSource<'_>, panel: &PanelPath, slot: usize) -> Result<ElementRef> {
    let query = ElementQuery::root()
        .slot(LayerSlot::Added(slot))
        .panel(panel.clone());
    match source {
        RootSource::Plot(desc) => {
            let mut found = crate::elements::ops::query_elements(
                desc,
                &desc.identity,
                &desc.identity,
                &PanelPath::root(),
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
        RootSource::Canvas(canvas) => canvas.element_ref(query),
    }
}

#[cfg(test)]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end tests exercise all 23 scientific overlay families and contracts together"
)]
mod tests {
    use crate::composition::{CompositionPlan, Placement};
    use crate::coordinates::{AxisRef, AxisScale, AxisSide, SecondaryAxis, UnitTransform};
    use crate::data::{Bounds, Date, DateValues, SourceRows, TimeValues, Timestamp};
    use crate::elements::{
        DrawnSelector, Element, ElementEdit, ElementQuery, ElementRef, ElementRole, LayerKey,
        LayerOrder, LayerSlot, Overlay, ViewTarget,
    };
    use crate::input::{HistogramInput, RaincloudInput};
    use crate::layout::{MarginalRegion, PanelPath, Rect};
    use crate::output::Format;
    use crate::plots::{BarInput, CoefficientInput, DumbbellEndpoints};
    use crate::recipe::{Bindings, PlotRecipeScope, Recipe};
    use crate::spec::FacetSpec;
    use crate::stats::ScientificResult;
    use crate::style::{Paint, Stroke};
    use crate::{Canvas, CategoryValues, Color, Drawing, Layer, NumericValues, Plot, Theme};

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

    fn recipe_roundtrip(recipe: &Recipe) -> Recipe {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("recipe.toml");
        recipe.write(&path).expect("write recipe");
        Recipe::read(&path).expect("read recipe")
    }

    #[test]
    fn line_band_overlay_preserves_role_domain_paint_and_roundtrip() {
        let host = Plot::line(
            NumericValues::new("x", [0.0, 1.0, 2.0, 3.0]),
            NumericValues::new("y", [1.0, 2.0, 2.5, 3.0]),
        );
        let plain = Plot::line(
            NumericValues::new("x", [0.0, 1.0, 2.0, 3.0]),
            NumericValues::new("y", [1.5, 2.5, 3.0, 4.0]),
        );
        let banded = Plot::line(
            NumericValues::new("x", [0.0, 1.0, 2.0, 3.0]),
            NumericValues::new("y", [1.5, 2.5, 3.0, 4.0]),
        )
        .band(Bounds::new(
            NumericValues::new("lo", [0.0, 0.5, 1.0, 1.5]),
            NumericValues::new("hi", [3.0, 5.0, 6.0, 12.0]),
        ));

        let plain_host = host.clone().overlay(plain).expect("plain overlay");
        let banded_host = host.clone().overlay(banded).expect("banded overlay");

        let layer_ref = banded_host
            .element_ref(ElementQuery::root().slot(LayerSlot::Added(0)))
            .expect("added slot 0");
        let child_roles: Vec<ElementRole> = banded_host
            .elements(ElementQuery::default().parent(layer_ref.clone()))
            .expect("children")
            .into_iter()
            .map(|r| r.role())
            .collect();
        assert!(child_roles.contains(&ElementRole::Line));
        assert!(child_roles.contains(&ElementRole::Band));

        let plain_svg = svg_str(&plain_host.render().expect("plain render"));
        let banded_out = banded_host.render().expect("banded render");
        let banded_svg = svg_str(&banded_out);
        assert_ne!(
            plain_svg, banded_svg,
            "band paint must be emitted in overlay"
        );
        assert!(
            banded_svg.contains("12") || banded_svg.contains("10"),
            "host automatic y-axis should expand to cover overlaid line band upper bound"
        );

        let snap = banded_host
            .read_element(&layer_ref)
            .expect("read overlaid scientific layer");
        let rebound_host = host.add(snap).expect("add read scientific layer");
        let rebound_ref = rebound_host
            .element_ref(ElementQuery::root().slot(LayerSlot::Added(0)))
            .expect("rebound slot 0");
        let rebound_roles: Vec<ElementRole> = rebound_host
            .elements(ElementQuery::default().parent(rebound_ref))
            .expect("rebound children")
            .into_iter()
            .map(|r| r.role())
            .collect();
        assert!(rebound_roles.contains(&ElementRole::Band));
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
        let host_svg = svg_str(&host.render().expect("host render"));

        for use_read_layer in [false, true] {
            let combined = if use_read_layer {
                let prim = reg
                    .element_ref(ElementQuery::root().slot(LayerSlot::Primary))
                    .expect("reg primary ref");
                let snap = reg.read_element(&prim).expect("read reg primary");
                host.clone().add(snap).expect("add reg primary")
            } else {
                host.clone().overlay(reg.clone()).expect("overlay reg")
            };

            let added_ref = combined
                .element_ref(ElementQuery::root().slot(LayerSlot::Added(0)))
                .expect("added reg layer");
            let children = combined
                .elements(ElementQuery::default().parent(added_ref.clone()))
                .expect("reg children");
            let roles: Vec<ElementRole> = children.iter().map(ElementRef::role).collect();
            assert!(roles.contains(&ElementRole::Point));
            assert!(roles.contains(&ElementRole::FitLine));
            assert!(roles.contains(&ElementRole::Band));

            let with_res = combined
                .render_with_results()
                .expect("render with overlay results");
            let out_svg = svg_str(with_res.output());
            assert_ne!(host_svg, out_svg);

            let fit_entry = with_res
                .results()
                .iter()
                .find(|entry| {
                    entry
                        .layers()
                        .first()
                        .is_some_and(|l| l.layer_slot() == LayerSlot::Added(0))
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
                "expected hit on overlaid regression row_id 103 (use_read_layer={use_read_layer}), got {hits:?}"
            );

            let fit_ref = children
                .iter()
                .find(|r| r.role() == ElementRole::FitLine)
                .expect("fit line ref")
                .clone();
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
    }

    #[test]
    fn all_compatible_single_panel_scientific_families_overlay_cleanly() {
        let num_host = Plot::scatter(
            NumericValues::new("x", [1.0, 2.0, 3.0, 4.0, 5.0]),
            NumericValues::new("y", [0.2, 0.5, 0.8, 0.4, 0.9]),
        )
        .size(320, 220);
        let x = NumericValues::new("x", [1.0, 2.0, 3.0, 4.0, 5.0]);
        let y = NumericValues::new("y", [0.3, 0.6, 0.4, 0.7, 0.5]);
        let grp = CategoryValues::new("g", ["g1", "g1", "g2", "g2", "g2"]).expect("g");
        let _ = num_host
            .clone()
            .overlay(Plot::scatter(x.clone(), y.clone()))
            .expect("scatter")
            .render()
            .expect("render scatter");
        let _ = num_host
            .clone()
            .overlay(Plot::line(x.clone(), y.clone()))
            .expect("line")
            .render()
            .expect("render line");
        let _ = num_host
            .clone()
            .overlay(Plot::trajectory(x.clone(), y.clone(), grp))
            .expect("trajectory")
            .render()
            .expect("render trajectory");
        let _ = num_host
            .clone()
            .overlay(Plot::line_path(x.clone(), y.clone()))
            .expect("line_path")
            .render()
            .expect("render line_path");
        let hist_res = num_host
            .clone()
            .overlay(Plot::histogram(HistogramInput::samples(
                NumericValues::new("v", [1.1, 1.5, 2.2, 2.4, 2.8, 3.5, 4.1, 4.8]),
            )))
            .expect("histogram")
            .render_with_results()
            .expect("render histogram");
        assert!(hist_res
            .results()
            .iter()
            .any(|e| matches!(e.value(), ScientificResult::Histogram(_))));
        let _ = num_host
            .clone()
            .overlay(Plot::density(NumericValues::new(
                "v",
                [1.0, 1.8, 2.1, 2.5, 3.2, 4.0, 4.7],
            )))
            .expect("density")
            .render()
            .expect("render density");
        let _ = num_host
            .clone()
            .overlay(Plot::qq(NumericValues::new(
                "v",
                [0.1, 0.4, 0.9, 1.2, 1.8, 2.4],
            )))
            .expect("qq")
            .render()
            .expect("render qq");
        let _ = num_host
            .overlay(Plot::regression(x, y))
            .expect("regression")
            .render()
            .expect("render regression");

        let bar_host = Plot::bar(
            CategoryValues::new("c", ["A", "B", "C"]).expect("c"),
            BarInput::estimates(NumericValues::new("v", [2.0, 4.0, 3.0])),
        )
        .size(340, 220);
        let cats =
            CategoryValues::new("c", ["A", "A", "A", "B", "B", "B", "C", "C", "C"]).expect("cats");
        let vals = NumericValues::new("v", [1.0, 2.0, 3.0, 3.0, 4.0, 5.0, 2.0, 3.0, 4.0]);
        let _ = bar_host
            .clone()
            .overlay(Plot::bar(
                CategoryValues::new("c", ["A", "A", "B", "B"]).expect("c"),
                BarInput::samples(NumericValues::new("v", [1.5, 2.5, 4.0, 6.0])),
            ))
            .expect("agg bar")
            .render()
            .expect("render agg bar");
        let _ = bar_host
            .clone()
            .overlay(Plot::stacked_bar(
                CategoryValues::new("c", ["A", "A", "B", "B"]).expect("c"),
                NumericValues::new("v", [1.0, 1.5, 2.0, 1.0]),
                CategoryValues::new("s", ["s1", "s2", "s1", "s2"]).expect("s"),
            ))
            .expect("stacked bar")
            .render()
            .expect("render stacked bar");
        let _ = bar_host
            .clone()
            .overlay(Plot::boxplot(cats.clone(), vals.clone()))
            .expect("boxplot")
            .render()
            .expect("render boxplot");
        let _ = bar_host
            .clone()
            .overlay(Plot::violin(cats.clone(), vals.clone()))
            .expect("violin")
            .render()
            .expect("render violin");
        let _ = bar_host
            .clone()
            .overlay(Plot::raincloud(RaincloudInput::samples(cats, vals)))
            .expect("raincloud")
            .render()
            .expect("render raincloud");
        let _ = bar_host
            .clone()
            .overlay(Plot::interaction(
                CategoryValues::new("c", ["A", "B", "A", "B"]).expect("c"),
                NumericValues::new("e", [2.0, 3.5, 2.5, 4.5]),
                CategoryValues::new("g", ["ctrl", "ctrl", "trt", "trt"]).expect("g"),
                Bounds::new(
                    NumericValues::new("lo", [1.5, 3.0, 2.0, 4.0]),
                    NumericValues::new("hi", [2.5, 4.0, 3.0, 5.0]),
                ),
            ))
            .expect("interaction")
            .render()
            .expect("render interaction");
        let union_svg = svg_str(
            &bar_host
                .overlay(Plot::bar(
                    CategoryValues::new("c", ["B", "D"]).expect("c"),
                    BarInput::estimates(NumericValues::new("v", [5.0, 6.0])),
                ))
                .expect("category union")
                .render()
                .expect("render category union"),
        );
        assert!(
            union_svg.contains('D'),
            "automatic categorical x-axis should include unseen overlay category D"
        );

        let hbar_host = Plot::horizontal_bar(
            CategoryValues::new("t", ["Alpha", "Beta", "Gamma"]).expect("t"),
            BarInput::estimates(NumericValues::new("v", [2.0, 4.0, 3.0])),
        )
        .size(360, 240);
        let h_terms = CategoryValues::new("t", ["Gamma", "Alpha"]).expect("subset reversed");
        let h_bounds = Bounds::new(
            NumericValues::new("lo", [1.0, 0.5]),
            NumericValues::new("hi", [5.0, 3.5]),
        );
        let _ = hbar_host
            .clone()
            .overlay(Plot::horizontal_bar(
                h_terms.clone(),
                BarInput::estimates(NumericValues::new("v", [2.5, 1.5])),
            ))
            .expect("hbar")
            .render()
            .expect("render hbar");
        let _ = hbar_host
            .clone()
            .overlay(Plot::stacked_horizontal_bar(
                CategoryValues::new("t", ["Alpha", "Alpha", "Beta", "Beta"]).expect("t"),
                NumericValues::new("v", [1.0, 1.0, 2.0, 1.0]),
                CategoryValues::new("s", ["s1", "s2", "s1", "s2"]).expect("s"),
            ))
            .expect("stacked hbar")
            .render()
            .expect("render stacked hbar");
        let pi_svg = svg_str(
            &hbar_host
                .clone()
                .overlay(Plot::point_interval(
                    h_terms.clone(),
                    NumericValues::new("e", [3.0, 2.0]),
                    h_bounds.clone(),
                ))
                .expect("point_interval")
                .render()
                .expect("render point_interval"),
        );
        assert_ne!(
            pi_svg,
            svg_str(&hbar_host.render().expect("render hbar host"))
        );
        let _ = hbar_host
            .clone()
            .overlay(Plot::coefficient(
                h_terms.clone(),
                CoefficientInput::estimates_with_intervals(
                    NumericValues::new("e", [3.0, 2.0]),
                    h_bounds.clone(),
                ),
            ))
            .expect("coefficient")
            .render()
            .expect("render coefficient");
        let _ = hbar_host
            .clone()
            .overlay(Plot::forest(
                h_terms.clone(),
                NumericValues::new("e", [3.0, 2.0]),
                h_bounds,
                0.0,
            ))
            .expect("forest")
            .render()
            .expect("render forest");
        let _ = hbar_host
            .clone()
            .overlay(Plot::dumbbell(
                h_terms,
                NumericValues::new("l", [1.0, 0.8]),
                NumericValues::new("r", [4.2, 2.8]),
                DumbbellEndpoints::new(
                    "pre",
                    Color::rgb(40, 100, 180),
                    "post",
                    Color::rgb(200, 80, 40),
                )
                .expect("endpoints"),
            ))
            .expect("dumbbell")
            .render()
            .expect("render dumbbell");
        let _ = hbar_host
            .clone()
            .overlay(Plot::beeswarm(
                CategoryValues::new("t", ["Alpha", "Alpha", "Alpha", "Beta", "Beta", "Beta"])
                    .expect("t"),
                NumericValues::new("v", [1.2, 1.8, 2.1, 3.5, 4.1, 4.4]),
            ))
            .expect("beeswarm")
            .render()
            .expect("render beeswarm");
        let _ = hbar_host
            .overlay(Plot::waterfall(
                CategoryValues::new("t", ["Alpha", "Beta", "Gamma"]).expect("t"),
                NumericValues::new("d", [2.0, 1.5, -1.0]),
                0.0,
            ))
            .expect("waterfall")
            .render()
            .expect("render waterfall");

        let hm_host = Plot::heatmap(
            CategoryValues::new("x", ["C1", "C2", "C1", "C2"]).expect("x"),
            CategoryValues::new("y", ["R1", "R1", "R2", "R2"]).expect("y"),
            NumericValues::new("z", [1.0, 2.0, 3.0, 4.0]),
        )
        .size(320, 240);
        let hm_ov = Plot::heatmap(
            CategoryValues::new("x", ["C2", "C1"]).expect("x"),
            CategoryValues::new("y", ["R2", "R1"]).expect("y"),
            NumericValues::new("z", [9.0, 8.0]),
        );
        let _ = hm_host
            .overlay(hm_ov)
            .expect("heatmap overlay")
            .render()
            .expect("render heatmap overlay");

        let drawing = Drawing::new()
            .axes([AxisRef::X, AxisRef::Y])
            .expect("axes")
            .size(320, 220)
            .overlay(Plot::regression(
                NumericValues::new("x", [1.0, 2.0, 3.0, 4.0]),
                NumericValues::new("y", [1.2, 2.8, 5.3, 6.8]),
            ))
            .expect("drawing overlay regression");
        let _ = drawing.render().expect("render drawing with regression");

        let cat_drawing = Drawing::new()
            .axes([AxisRef::X, AxisRef::Y])
            .expect("axes")
            .size(320, 220)
            .overlay(Plot::point_interval(
                CategoryValues::new("t", ["Low", "High"]).expect("t"),
                NumericValues::new("e", [1.5, 3.5]),
                Bounds::new(
                    NumericValues::new("lo", [1.0, 3.0]),
                    NumericValues::new("hi", [2.0, 4.0]),
                ),
            ))
            .expect("drawing overlay point_interval");
        let _ = cat_drawing
            .render()
            .expect("render drawing with point_interval");
    }

    #[test]
    fn preserves_attached_layer_order_explicit_theme_and_layer_key() {
        let host = Plot::line(
            NumericValues::new("x", [0.0, 5.0]),
            NumericValues::new("y", [0.0, 5.0]),
        )
        .size(360, 240);
        let src = Plot::line(
            NumericValues::new("x", [0.0, 5.0]),
            NumericValues::new("y", [1.0, 4.0]),
        )
        .add_with(
            Layer::new(vec![Element::rect(0.0, 0.0, 2.0, 2.0)
                .expect("rect")
                .fill(Paint::solid(Color::rgb(10, 20, 30)))]),
            Overlay::default().order(LayerOrder::Below).name("below_bg"),
        )
        .expect("add below")
        .add_with(
            Layer::new(vec![Element::rect(2.0, 2.0, 1.0, 1.0)
                .expect("rect2")
                .fill(Paint::solid(Color::rgb(200, 100, 50)))]),
            Overlay::default().order(LayerOrder::Above).name("above_fg"),
        )
        .expect("add above");

        let combined = host
            .clone()
            .overlay_with(
                src,
                Overlay::default()
                    .name("src_line")
                    .key(LayerKey::Label("Trend Line".into())),
            )
            .expect("overlay with attached layers");
        let roots = combined
            .elements(ElementQuery::root())
            .expect("root layers");
        assert_eq!(roots.len(), 4, "host primary + below + src primary + above");
        let names: Vec<Option<String>> = roots
            .iter()
            .map(|r| {
                combined
                    .element_info(r)
                    .expect("info")
                    .name()
                    .map(str::to_owned)
            })
            .collect();
        assert_eq!(
            names,
            vec![
                None,
                Some("below_bg".to_owned()),
                Some("src_line".to_owned()),
                Some("above_fg".to_owned()),
            ]
        );
        let svg = svg_str(&combined.render().expect("render ordered"));
        assert!(
            svg.contains("Trend Line"),
            "LayerKey::Label should appear in legend"
        );

        let hidden_svg = svg_str(
            &host
                .clone()
                .overlay_with(
                    Plot::line(
                        NumericValues::new("x", [0.0, 5.0]),
                        NumericValues::new("y", [2.0, 3.0]),
                    ),
                    Overlay::default().key(LayerKey::Hidden),
                )
                .expect("hidden key")
                .render()
                .expect("render hidden"),
        );
        assert!(!hidden_svg.contains("Trend Line"));

        let explicit_src = Plot::line(
            NumericValues::new("x", [0.0, 5.0]),
            NumericValues::new("y", [1.0, 4.0]),
        )
        .theme(Theme::nature());
        let default_src = Plot::line(
            NumericValues::new("x", [0.0, 5.0]),
            NumericValues::new("y", [1.0, 4.0]),
        )
        .default_theme(Theme::nature());
        let svg_explicit = svg_str(
            &host
                .clone()
                .theme(Theme::publication())
                .overlay(explicit_src)
                .expect("explicit theme overlay")
                .render()
                .expect("render explicit"),
        );
        let svg_default = svg_str(
            &host
                .theme(Theme::publication())
                .overlay(default_src)
                .expect("default theme overlay")
                .render()
                .expect("render default"),
        );
        assert_ne!(
            svg_explicit, svg_default,
            "explicit source .theme() must be retained while .default_theme() inherits host"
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
            .clone()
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
                        .is_some_and(|l| l.layer_slot() == LayerSlot::Added(0)) =>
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

        let marg = Plot::marginal(
            NumericValues::new("x", [1.0, 2.0, 3.0, 4.0, 5.0]),
            NumericValues::new("y", [2.0, 3.0, 2.5, 4.5, 5.0]),
        )
        .size(360, 300);
        assert!(host.clone().overlay(marg.clone()).is_err());
        let _ = host
            .clone()
            .overlay_with(
                marg.clone(),
                Overlay::default().source_panel(PanelPath::root().marginal(MarginalRegion::Joint)),
            )
            .expect("marginal joint source")
            .render()
            .expect("render marginal joint");
        let _ = host
            .clone()
            .overlay_with(
                marg.clone(),
                Overlay::default().source_panel(PanelPath::root().marginal(MarginalRegion::Top)),
            )
            .expect("marginal top source")
            .render()
            .expect("render marginal top");
        let marg_base_svg = svg_str(&marg.render().expect("marg base"));
        let marg_ov_svg = svg_str(
            &marg
                .overlay_with(
                    Plot::regression(
                        NumericValues::new("x", [1.0, 2.0, 3.0, 4.0, 5.0]),
                        NumericValues::new("y", [1.2, 2.9, 3.1, 4.8, 5.2]),
                    ),
                    Overlay::target(ViewTarget::panel(
                        PanelPath::root().marginal(MarginalRegion::Joint),
                    )),
                )
                .expect("overlay onto marginal joint")
                .render()
                .expect("render marg overlay"),
        );
        assert_ne!(marg_base_svg, marg_ov_svg);

        let vars = vec![
            NumericValues::new("a", [1.0, 2.0, 3.0, 4.0]),
            NumericValues::new("b", [2.0, 3.5, 4.2, 6.0]),
        ];
        let matrix = Plot::matrix(vars).size(360, 360);
        let _ = host
            .clone()
            .overlay_with(
                matrix.clone(),
                Overlay::default().source_panel(PanelPath::root().matrix("a", "b")),
            )
            .expect("matrix off-diag source")
            .render()
            .expect("render matrix off-diag");
        let _ = host
            .overlay_with(
                matrix.clone(),
                Overlay::default().source_panel(PanelPath::root().matrix("a", "a")),
            )
            .expect("matrix diag source")
            .render()
            .expect("render matrix diag");
        let mat_base_svg = svg_str(&matrix.render().expect("mat base"));
        let mat_ov_svg = svg_str(
            &matrix
                .overlay_with(
                    Plot::regression(
                        NumericValues::new("a", [1.0, 2.0, 3.0, 4.0]),
                        NumericValues::new("b", [2.0, 3.5, 4.2, 6.0]),
                    ),
                    Overlay::target(ViewTarget::panel(PanelPath::root().matrix("a", "b"))),
                )
                .expect("overlay onto matrix cell")
                .render()
                .expect("render mat overlay"),
        );
        assert_ne!(mat_base_svg, mat_ov_svg);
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
                Date::new(2025, 3, 1).expect("d"),
                Date::new(2025, 4, 1).expect("d"),
            ],
        )
        .expect("dates");
        let date_line = Plot::line(dates, NumericValues::new("y", [4.0, 3.0, 2.0, 1.0]))
            .x_label("Calendar Date");
        let temp_svg = svg_str(
            &num_host
                .clone()
                .overlay_with(date_line.clone(), Overlay::default().x_axis(AxisSide::Top))
                .expect("temporal independent secondary x-axis")
                .render()
                .expect("render temporal secondary"),
        );
        assert!(
            temp_svg.contains("2025"),
            "temporal independent secondary axis should format calendar date ticks"
        );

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
    fn four_endpoints_and_full_and_style_recipe_roundtrip_rebind() {
        let reg = Plot::regression(
            NumericValues::new("rx", [1.0, 2.0, 3.0, 4.0]),
            NumericValues::new("ry", [2.0, 4.0, 6.0, 8.0]),
        );
        let prim_ref = reg
            .element_ref(ElementQuery::root().slot(LayerSlot::Primary))
            .expect("prim");
        let snap = reg.read_element(&prim_ref).expect("read");

        let canvas_out = Canvas::grid(1, 1)
            .expect("grid")
            .panel(0, 0, snap.clone())
            .expect("panel")
            .size(320, 220)
            .render()
            .expect("canvas render");
        assert!(!svg_str(&canvas_out).is_empty());

        let base_out = Plot::scatter(
            NumericValues::new("hx", [1.0, 2.0, 3.0, 4.0]),
            NumericValues::new("hy", [1.0, 2.0, 3.0, 4.0]),
        )
        .size(320, 220)
        .render()
        .expect("base render");
        let composed = CompositionPlan::new(
            base_out.clone(),
            [
                Placement::boxed(snap, Rect::new(40.0, 20.0, 220.0, 140.0).expect("rect"))
                    .expect("boxed")
                    .projection_from(PanelPath::root()),
            ],
        )
        .expect("plan")
        .compose()
        .expect("compose");
        assert_ne!(svg_str(&base_out), svg_str(composed.output()));

        let host = Plot::scatter(
            NumericValues::new("hx", [1.0, 2.0, 3.0, 4.0]),
            NumericValues::new("hy", [1.0, 1.5, 2.0, 2.5]),
        )
        .size(360, 240)
        .overlay_with(
            reg.clone(),
            Overlay::default()
                .name("fit")
                .key(LayerKey::Label("OLS".into())),
        )
        .expect("overlay fit");
        let parsed = recipe_roundtrip(&host.get_recipe().expect("capture full recipe"));
        let mut bindings = Bindings::new();
        for req in parsed.bindings() {
            let name = req.name();
            let dbg = format!("{req:?}");
            if name == "rx" || dbg.contains("rx") {
                bindings = bindings
                    .bind(name, NumericValues::new("rx", [1.0, 2.0, 3.0, 4.0]))
                    .expect("rx");
            } else if name == "ry" || dbg.contains("ry") {
                bindings = bindings
                    .bind(name, NumericValues::new("ry", [5.0, 10.0, 15.0, 20.0]))
                    .expect("ry");
            } else if name == "hx"
                || name == "x"
                || name.rsplit('.').next() == Some("x")
                || name.ends_with("_x")
            {
                bindings = bindings
                    .bind(name, NumericValues::new("hx", [1.0, 2.0, 3.0, 4.0]))
                    .expect("hx");
            } else if name == "hy"
                || name == "y"
                || name.rsplit('.').next() == Some("y")
                || name.ends_with("_y")
            {
                bindings = bindings
                    .bind(name, NumericValues::new("hy", [1.0, 2.0, 3.0, 4.0]))
                    .expect("hy");
            } else if dbg.contains("role: \"x\"") || name.starts_with('x') {
                bindings = bindings
                    .bind(name, NumericValues::new("rx", [1.0, 2.0, 3.0, 4.0]))
                    .expect("rx2");
            } else {
                bindings = bindings
                    .bind(name, NumericValues::new("ry", [5.0, 10.0, 15.0, 20.0]))
                    .expect("ry2");
            }
        }
        let rebuilt = parsed.build_with(&bindings).expect("rebind full recipe");
        let rebuilt_res = rebuilt
            .render_with_results()
            .expect("render rebound recipe");
        let rebound_fit = rebuilt_res
            .results()
            .iter()
            .find_map(|e| match e.value() {
                ScientificResult::Fit(f)
                    if e.layers()
                        .first()
                        .is_some_and(|l| l.layer_slot() == LayerSlot::Added(0)) =>
                {
                    Some(f)
                }
                _ => None,
            })
            .expect("rebound regression fit result");
        let (rebound_slope, _) = fit_slope_intercept(rebound_fit);
        assert!(
            (rebound_slope - 5.0).abs() < 1e-6,
            "rebound recipe should recompute slope 5.0, got {rebound_slope}"
        );
        assert!(svg_str(rebuilt_res.output()).contains("OLS"));

        let fit_layer = host
            .element_ref(ElementQuery::root().name("fit"))
            .expect("fit ref");
        let fit_line = host
            .element_ref(
                ElementQuery::default()
                    .parent(fit_layer)
                    .role(ElementRole::FitLine),
            )
            .expect("fit line ref");
        let styled = host
            .edit_elements(
                [fit_line],
                [ElementEdit::stroke(
                    Stroke::new(Color::rgb(17, 136, 204), 3.5).expect("s"),
                )],
            )
            .expect("style fit line");
        let style_recipe = recipe_roundtrip(
            &styled
                .get_recipe_with_scope(PlotRecipeScope::Style)
                .expect("capture style recipe"),
        );
        let fresh_host = Plot::scatter(
            NumericValues::new("hx", [1.0, 2.0, 3.0, 4.0]),
            NumericValues::new("hy", [2.0, 3.0, 4.0, 5.0]),
        )
        .size(360, 240)
        .overlay_with(reg, Overlay::default().name("fit"))
        .expect("fresh overlay");
        let applied = fresh_host
            .apply_style(&style_recipe)
            .expect("apply style recipe");
        let applied_svg = svg_str(&applied.render().expect("render applied"));
        assert!(
            svg_contains_rgb(&applied_svg, 17, 136, 204),
            "expected #1188cc / rgb(17,136,204) stroke from applied style recipe"
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "covers Heatmap cell, Histogram bin, Dumbbell/PointInterval row_id, multi-BarPointLayer, and Waterfall width"
    )]
    fn primary_mark_tags_preserve_cell_bin_row_id_group_and_multi_bar_points() {
        use crate::elements::{BarPointLayer, MemberKey};

        // 1. Heatmap MemberKey::cell matches exact cell in draw & edit.
        let hm = Plot::heatmap(
            CategoryValues::new("x", ["c1", "c2", "c1", "c2"]).expect("x"),
            CategoryValues::new("y", ["r1", "r1", "r2", "r2"]).expect("y"),
            NumericValues::new("v", [1.0, 2.0, 3.0, 4.0]),
        )
        .size(280, 220);
        let hm_root = hm.element_ref(ElementQuery::root()).expect("hm root");
        let cell_ref = hm
            .element_ref(
                ElementQuery::default()
                    .parent(hm_root)
                    .role(ElementRole::Cell),
            )
            .expect("cell ref")
            .member(MemberKey::cell("r2", "c1").expect("cell key"));
        let hm_edited = hm
            .edit_elements(
                [cell_ref],
                [ElementEdit::fill(Paint::solid(Color::rgb(250, 10, 120)))],
            )
            .expect("edit heatmap cell");
        let hm_svg = svg_str(&hm_edited.render().expect("render edited heatmap"));
        assert!(
            svg_contains_rgb(&hm_svg, 250, 10, 120),
            "expected Heatmap MemberKey::cell edit to tint rendered cell"
        );

        // 2. Histogram MemberKey::bin matches exact bin in draw & edit.
        let hist = Plot::histogram(HistogramInput::geometry(
            crate::plots::HistogramGeometry::bins(
                NumericValues::new("lo", [0.0, 1.0]),
                NumericValues::new("hi", [1.0, 2.0]),
                NumericValues::new("count", [2.0, 4.0]),
                crate::stats::HistogramStat::Count,
            ),
        ))
        .size(280, 220);
        let hist_root = hist.element_ref(ElementQuery::root()).expect("hist root");
        let bin_ref = hist
            .element_ref(
                ElementQuery::default()
                    .parent(hist_root)
                    .role(ElementRole::Bin),
            )
            .expect("bin ref")
            .member(MemberKey::bin(1.0_f64, 2.0_f64).expect("bin key"));
        let hist_edited = hist
            .edit_elements(
                [bin_ref],
                [ElementEdit::fill(Paint::solid(Color::rgb(20, 210, 90)))],
            )
            .expect("edit histogram bin");
        let hist_svg = svg_str(&hist_edited.render().expect("render edited histogram"));
        assert!(
            svg_contains_rgb(&hist_svg, 20, 210, 90),
            "expected Histogram MemberKey::bin edit to tint rendered bin"
        );

        // 3. Dumbbell & PointInterval preserve explicit SourceRows row_id.
        let sr = crate::data::SourceRows::new(vec![501, 502]).expect("source rows");
        let db = Plot::dumbbell(
            CategoryValues::new("g", ["A", "B"]).expect("g"),
            NumericValues::new("l", [1.0, 2.0]),
            NumericValues::new("r", [4.0, 5.0]),
            DumbbellEndpoints::new(
                "pre",
                Color::rgb(40, 100, 180),
                "post",
                Color::rgb(200, 80, 40),
            )
            .expect("endpoints"),
        )
        .source_rows(sr.clone())
        .size(280, 200);
        let db_out = db.render().expect("render dumbbell");
        assert!(
            db_out
                .select_drawn(
                    &DrawnSelector::new()
                        .role(ElementRole::Connector)
                        .row_id(502)
                )
                .expect("dumbbell row_id 502")
                .ink_bounds()
                .is_some(),
            "expected Dumbbell connector to preserve explicit SourceRows row_id 502"
        );

        let pi = Plot::point_interval(
            CategoryValues::new("g", ["A", "B"]).expect("g"),
            NumericValues::new("est", [2.0, 4.0]),
            Bounds::new(
                NumericValues::new("lo", [1.0, 3.0]),
                NumericValues::new("hi", [3.0, 5.0]),
            ),
        )
        .source_rows(sr)
        .size(280, 200);
        let pi_out = pi.render().expect("render point_interval");
        assert!(
            pi_out
                .select_drawn(&DrawnSelector::new().role(ElementRole::Point).row_id(502))
                .expect("point_interval row_id 502")
                .ink_bounds()
                .is_some(),
            "expected PointInterval point to preserve explicit SourceRows row_id 502"
        );

        // 4. Multi-BarPointLayer attributes points to their respective Added slots, not only slot 0.
        let bar = Plot::bar(
            CategoryValues::new("c", ["A", "B"]).expect("c"),
            BarInput::estimates(NumericValues::new("v", [2.0, 3.0])),
        )
        .point_layer(BarPointLayer::new(
            CategoryValues::new("c", ["A"]).expect("c"),
            NumericValues::new("v", [1.5]),
        ))
        .point_layer(BarPointLayer::new(
            CategoryValues::new("c", ["B"]).expect("c"),
            NumericValues::new("v", [2.5]),
        ))
        .size(280, 200);
        let bar_out = bar.render().expect("render bar");
        let slot0 = bar_out
            .select_drawn(&DrawnSelector::new().slot(LayerSlot::Added(0)))
            .expect("first bar point layer slot")
            .ink_bounds()
            .expect("first bar point layer bounds");
        let slot1 = bar_out
            .select_drawn(&DrawnSelector::new().slot(LayerSlot::Added(1)))
            .expect("second bar point layer slot")
            .ink_bounds()
            .expect("second bar point layer bounds");
        assert!(
            (slot0.left() - slot1.left()).abs() > 5.0,
            "two BarPointLayers on distinct categories should have distinct LayerSlot captures"
        );

        // 5. Waterfall rejects bar_width > 1.0 explicitly rather than silently clamping.
        let wf = Plot::waterfall(
            CategoryValues::new("s", ["Start", "Gain"]).expect("s"),
            NumericValues::new("d", [10.0, 5.0]),
            0.0,
        )
        .size(280, 200);
        let wf_root = wf.element_ref(ElementQuery::root()).expect("wf root");
        let wf_bar = wf
            .element_ref(
                ElementQuery::default()
                    .parent(wf_root)
                    .role(ElementRole::Bar),
            )
            .expect("wf bar ref");
        let wf_invalid = wf
            .edit_elements([wf_bar], [ElementEdit::bar_width(1.5).expect("bw")])
            .expect("stage wf edit");
        assert!(
            wf_invalid.render().is_err(),
            "waterfall bar_width > 1.0 should fail explicitly rather than clamp"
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
                    .is_some_and(|l| l.layer_slot() == LayerSlot::Added(0))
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
        use crate::data::{Duration, DurationUnit, DurationValues};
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
        // Input temporal values remain unmutated.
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

        // 4. Date and Duration distinct-origin exact rebase.
        let d_host = Plot::scatter(
            DateValues::ymd("d", [(2025, 1, 1), (2025, 1, 11)]).expect("dv"),
            NumericValues::new("y", [1.0, 2.0]),
        )
        .source_rows(SourceRows::new([1, 2]).expect("sr"))
        .x_limits(
            Date::new(2025, 1, 1).expect("d0"),
            Date::new(2025, 1, 11).expect("d1"),
        )
        .y_limits(0.0, 4.0)
        .size(600, 400);
        let d_ov = Plot::scatter(
            DateValues::ymd("d", [(2025, 1, 6)]).expect("dv"),
            NumericValues::new("y", [3.0]),
        )
        .source_rows(SourceRows::new([9]).expect("sr"));
        let d_frame = d_host
            .overlay(d_ov)
            .expect("date ov")
            .render_for_picking()
            .expect("date pick");
        let dx0 = point_center_x(&d_frame, 1);
        let dx1 = point_center_x(&d_frame, 2);
        assert!((point_center_x(&d_frame, 9) - 0.5 * (dx0 + dx1)).abs() < 0.002);

        let dur_host = Plot::scatter(
            DurationValues::from_units("dt", [Some(0_i128), Some(100)], DurationUnit::Nanosecond)
                .expect("dur"),
            NumericValues::new("y", [1.0, 2.0]),
        )
        .source_rows(SourceRows::new([1, 2]).expect("sr"))
        .x_limits(Duration::from_nanos(0), Duration::from_nanos(100))
        .y_limits(0.0, 4.0)
        .size(600, 400);
        let dur_ov = Plot::scatter(
            DurationValues::from_units("dt", [Some(25_i128)], DurationUnit::Nanosecond)
                .expect("dur"),
            NumericValues::new("y", [3.0]),
        )
        .source_rows(SourceRows::new([7]).expect("sr"));
        let dur_frame = dur_host
            .overlay(dur_ov)
            .expect("dur ov")
            .render_for_picking()
            .expect("dur pick");
        let ux0 = point_center_x(&dur_frame, 1);
        let ux1 = point_center_x(&dur_frame, 2);
        assert!((point_center_x(&dur_frame, 7) - (ux0 + 0.25 * (ux1 - ux0))).abs() < 0.002);

        // 5. Two distinct-origin temporal overlays sharing one independent secondary top axis.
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

        // 6. Canvas shared X temporal range group across span > 2^53 ns unifies origin/divisor before f64.
        let huge = 1_000_000_000_000_000_000_i128; // 1e18 ns (~31.7 years)
        let p_left = Plot::scatter(tv(&[0, 10]), NumericValues::new("y", [1.0, 2.0]))
            .source_rows(SourceRows::new([1, 2]).expect("sr"));
        let p_right = Plot::scatter(tv(&[huge / 2, huge]), NumericValues::new("y", [1.0, 2.0]))
            .source_rows(SourceRows::new([3, 4]).expect("sr"));
        let canvas = Canvas::grid(1, 2)
            .expect("grid")
            .size(900, 400)
            .panel(0, 0, p_left)
            .expect("p0")
            .panel(0, 1, p_right)
            .expect("p1")
            .range_group(
                AxisRef::X,
                [PanelPath::root().panel(0, 0), PanelPath::root().panel(0, 1)],
            )
            .expect("rg");
        let _ = canvas.render().expect("canvas temporal range group");

        // 7. Faceted FreeX temporal plot scopes each facet panel's exact domain independently.
        let facet_seen = Arc::new(Mutex::new(Vec::<(i128, i128)>::new()));
        let facet_cb = Arc::clone(&facet_seen);
        let fplot = Plot::scatter(
            tv(&[0, 10, 1000, 1010]),
            NumericValues::new("y", [1.0, 2.0, 1.0, 2.0]),
        )
        .facet(
            FacetSpec::column(CategoryValues::new("f", ["A", "A", "B", "B"]).expect("f"))
                .scales(crate::spec::FacetScales::FreeX),
        )
        .x_tick_generation(TimeTicks::function(move |ctx| {
            let (lo, hi) = ctx.instant_domain().expect("instant domain");
            facet_cb
                .lock()
                .expect("lock")
                .push((lo.unix_ns(), hi.unix_ns()));
            Ok(TimeTickPositions::Instants(vec![lo.clone(), hi.clone()]))
        }))
        .size(1100, 360);
        let _ = fplot.render().expect("free_x temporal facet");
        let fdoms = facet_seen.lock().expect("lock").clone();
        assert!(fdoms.iter().any(|&(lo, hi)| lo <= T && hi <= T + 20));
        assert!(fdoms
            .iter()
            .any(|&(lo, hi)| lo >= T + 980 && hi >= T + 1010));
    }

    #[test]
    fn typed_data_position_picking_and_exact_1ns_project_unproject() {
        use crate::coordinates::{DataCoordinate, DataPosition, Inverse2D};
        use crate::data::{Duration, DurationUnit, DurationValues, RawKey};
        use crate::recipe::codec::Codec;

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

        // DataCoordinate codec roundtrip across all typed 0.4.0 variants.
        let samples = [
            DataCoordinate::numeric(3.25).expect("num"),
            DataCoordinate::category("alpha"),
            DataCoordinate::key(RawKey::Tuple(vec![
                RawKey::from("both"),
                RawKey::Integer(2_i64.into()),
            ])),
            DataCoordinate::category_series("alpha", "s1"),
            DataCoordinate::key_series(RawKey::Integer(7_i64.into()), RawKey::from("s2")),
            DataCoordinate::date(Date::new(2025, 6, 15).expect("d")),
            DataCoordinate::instant(Timestamp::from_unix_ns(T + 123).expect("ts")),
            DataCoordinate::duration(Duration::from_nanos(-42)),
        ];
        for sample in samples {
            let encoded = toml_edit::Item::Value(sample.encode());
            let decoded = DataCoordinate::decode(&encoded, None).expect("decode DataCoordinate");
            assert_eq!(decoded, sample);
        }

        // Duration picking preserves exact Duration coordinate.
        let pdur = Plot::scatter(
            DurationValues::from_units("dt", [Some(10_i128), Some(20)], DurationUnit::Nanosecond)
                .expect("dur"),
            NumericValues::new("y", [1.0, 2.0]),
        )
        .source_rows(SourceRows::new([5, 6]).expect("sr"))
        .size(640, 420);
        let fdur = pdur.render_for_picking().expect("dur pick");
        let r5 = fdur
            .elements()
            .iter()
            .find(|e| e.source_rows().is_some_and(|sr| sr.as_slice() == [5]))
            .expect("row 5");
        assert_eq!(
            r5.data_position()
                .and_then(|p| p.get_x().get_duration_value()),
            Some(Duration::from_nanos(10))
        );
        let _ = DataPosition::new(
            DataCoordinate::numeric(1.0).expect("1"),
            DataCoordinate::numeric(2.0).expect("2"),
        );
    }

    #[test]
    fn raw_key_category_union_disambiguation_geometry_and_zero_token_leaks() {
        use crate::data::{KeyValues, RawKey, RawKeyValues};
        use crate::formatting::Labels;
        use crate::output::Format;
        use crate::plots::BarInput;
        use crate::spec::Bounds;

        let k_7 = RawKey::from(7_i64);
        let k_both = RawKey::Tuple(vec![RawKey::from("both"), RawKey::from(2_i64)]);
        let k_9 = RawKey::from(9_i64);
        let k_str_7 = RawKey::from("7");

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
        let out = combined.render().expect("overlay render");
        let svg = std::str::from_utf8(&out.encode(Format::svg().preserve_text(true)).expect("svg"))
            .expect("utf8")
            .to_owned();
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

        // Verify PickFrame.project maps all three RawKeys to ordered distinct X centers.
        let frame = combined.render_for_picking().expect("pick");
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
        let x9 = frame
            .project((k_9.clone(), 1.0))
            .expect("p9")
            .expect("vis")
            .0;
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
            .capture_alias("__lichtung_python_key_0", Some(k_7.clone()), "7")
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
        let svg_d = std::str::from_utf8(
            &ok_disambig
                .encode(Format::svg().preserve_text(true))
                .expect("svg"),
        )
        .expect("utf8")
        .to_owned();
        assert!(svg_d.contains("str-7"));
        assert!(!svg_d.contains("__lichtung_python_key_"));
        let _ = k_str_7;

        // 3. PointInterval host extended by overlay does not panic OOB.
        let pi_host = Plot::point_interval(
            CategoryValues::new("cat", ["a", "b"]).expect("c"),
            NumericValues::new("est", [1.0, 2.0]),
            Bounds::new(
                NumericValues::new("lo", [0.5, 1.5]),
                NumericValues::new("hi", [1.5, 2.5]),
            ),
        )
        .size(640, 400);
        let pi_over = Plot::point_interval(
            CategoryValues::new("cat", ["c"]).expect("c"),
            NumericValues::new("est", [3.0]),
            Bounds::new(
                NumericValues::new("lo", [2.5]),
                NumericValues::new("hi", [3.5]),
            ),
        );
        pi_host
            .overlay(pi_over)
            .expect("overlay")
            .render()
            .expect("point_interval extended union");

        // 4. Heatmap host extended by overlay + permuted slot_remap does not panic OOB.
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

        // 5. Drawing host with non-string categorical overlay resolves display labels cleanly.
        let d_cat = CategoryValues::new("cat", ["__lichtung_python_key_41"])
            .expect("c")
            .with_key_values(KeyValues::Raw(
                RawKeyValues::new("cat", [k_9.clone()]).expect("rk"),
            ))
            .expect("wk");
        let d_bar = Plot::bar(d_cat, BarInput::estimates(NumericValues::new("v", [2.0]))).labels(
            Labels::raw().capture_alias("__lichtung_python_key_41", Some(k_9.clone()), "9"),
        );
        let draw_svg = std::str::from_utf8(
            &Plot::drawing()
                .axes([AxisRef::X, AxisRef::Y])
                .expect("axes")
                .size(640, 400)
                .overlay(d_bar)
                .expect("overlay")
                .render()
                .expect("drawing render")
                .encode(Format::svg().preserve_text(true))
                .expect("svg"),
        )
        .expect("utf8")
        .to_owned();
        assert!(!draw_svg.contains("__lichtung_python_key_"));
        assert!(
            draw_svg.contains(">9<"),
            "expected resolved '9' on Drawing axis"
        );

        // 6. Boxplot mark picking tag preserves exact RawKey rather than private token.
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
        use crate::alpha::AlphaValues;
        use crate::formatting::NumericTarget;
        use crate::guides::LegendPolicy;
        use crate::output::Format;
        use crate::scales::{
            ColorChannel, ScaleChannel, ScaleRef, ScaleShare, SizeScale, WidthScale,
        };
        use crate::NumericFormat;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        // 1. Two independent same-panel native Scatter point_color guides with own titles,
        // local formatters, and real LayerSlot::Added(0) owner passed to callback!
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
        let svg = std::str::from_utf8(
            &host
                .clone()
                .overlay(other.clone())
                .expect("overlay")
                .render()
                .expect("render")
                .encode(Format::svg().preserve_text(true))
                .expect("svg"),
        )
        .expect("utf8")
        .to_owned();
        assert!(svg.contains("HostMeasure"), "missing HostMeasure in svg");
        assert!(svg.contains("OtherMeasure"), "missing OtherMeasure in svg");
        assert!(svg.contains("H:"), "missing H: tick label in svg");
        assert!(svg.contains("O:"), "missing O: tick label in svg");
        assert!(
            ov_slot_hits.load(Ordering::Relaxed) > 0,
            "overlay formatter did not receive LayerSlot::Added(0)"
        );

        // 1b. Scoped ColorLabelFor using ScaleChannel::Color alias overrides overlay guide format only.
        let scoped_ref = ScaleRef::at(PanelPath::root(), LayerSlot::Added(0), ScaleChannel::Color);
        let sc_fmt = NumericFormat::default().prefix("SC:").expect("p");
        let scoped_svg = std::str::from_utf8(
            &host
                .clone()
                .overlay(other)
                .expect("overlay")
                .numeric_format(&sc_fmt, NumericTarget::color_label_for(scoped_ref))
                .expect("scoped fmt")
                .render()
                .expect("render")
                .encode(Format::svg().preserve_text(true))
                .expect("svg"),
        )
        .expect("utf8")
        .to_owned();
        assert!(scoped_svg.contains("H:"), "host prefix disturbed");
        assert!(scoped_svg.contains("SC:"), "scoped overlay prefix missing");
        assert!(
            !scoped_svg.contains("O:"),
            "old child prefix should be overridden"
        );

        // 2. ScaleShare::Full union (0, 100) gives IDENTICAL actual RGBA pixels for raw value 50!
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

        // 3. Full-share guide deduplication: identical title+format -> 1 guide; distinct titles -> 2 guides; Domain -> 2 guides.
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
        let g2_same = Plot::scatter(
            NumericValues::new("x", [0.0, 1.0]),
            NumericValues::new("y", [2.0, 3.0]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new(
            "SharedVal",
            [50.0, 100.0],
        )))
        .color_label("SharedVal");
        let dedup_svg = std::str::from_utf8(
            &g1.clone()
                .overlay(g2_same.clone())
                .expect("ov")
                .scale_group_with(ScaleShare::Full, [ref_a.clone(), ref_b.clone()])
                .expect("sg")
                .render()
                .expect("r")
                .encode(Format::svg().preserve_text(true))
                .expect("svg"),
        )
        .expect("utf8")
        .to_owned();
        assert_eq!(
            dedup_svg.matches(">SharedVal<").count(),
            1,
            "identical Full-shared guide should deduplicate"
        );
        let dom_svg = std::str::from_utf8(
            &g1.overlay(g2_same)
                .expect("ov")
                .scale_group_with(ScaleShare::Domain, [ref_a, ref_b])
                .expect("sg")
                .render()
                .expect("r")
                .encode(Format::svg().preserve_text(true))
                .expect("svg"),
        )
        .expect("utf8")
        .to_owned();
        assert_eq!(
            dom_svg.matches(">SharedVal<").count(),
            2,
            "Domain-shared guides must remain separate"
        );

        // 4. Shared point_size & line_width & categorical RawKey color & PointAlpha forwarding.
        let sz_h = Plot::scatter(
            NumericValues::new("x", [1.0, 2.0]),
            NumericValues::new("y", [1.0, 1.0]),
        )
        .point_size(
            NumericValues::new("s", [0.0, 50.0]),
            SizeScale::area(4.0, 16.0).expect("sz"),
        )
        .source_rows(SourceRows::new([1, 2]).expect("sr"))
        .size(640, 480)
        .legend(LegendPolicy::Hidden);
        let sz_o = Plot::scatter(
            NumericValues::new("x", [1.0, 2.0]),
            NumericValues::new("y", [2.0, 2.0]),
        )
        .point_size(
            NumericValues::new("s", [50.0, 100.0]),
            SizeScale::area(4.0, 16.0).expect("sz"),
        )
        .source_rows(SourceRows::new([3, 4]).expect("sr"));
        let sz_f = sz_h
            .overlay(sz_o)
            .expect("ov")
            .scale_group_with(
                ScaleShare::Full,
                [
                    ScaleRef::at(
                        PanelPath::root(),
                        LayerSlot::Primary,
                        ScaleChannel::PointSize,
                    ),
                    ScaleRef::at(
                        PanelPath::root(),
                        LayerSlot::Added(0),
                        ScaleChannel::PointSize,
                    ),
                ],
            )
            .expect("sg")
            .render_for_picking()
            .expect("pick");
        let width_of = |row: usize| {
            sz_f.elements()
                .iter()
                .find(|e| {
                    e.role() == crate::elements::ElementRole::Point
                        && e.source_rows().is_some_and(|sr| sr.as_slice() == [row])
                })
                .expect("pt")
                .ink_bounds()
                .expect("b")
                .width()
        };
        assert!(
            (width_of(2) - width_of(3)).abs() < 1e-6,
            "size for 50 must match"
        );

        let al_h = Plot::scatter(
            NumericValues::new("x", [0.37, 1.37]),
            NumericValues::new("y", [1.37, 1.37]),
        )
        .point_alpha(crate::alpha::AlphaEncoding::observations(
            AlphaValues::linear(
                NumericValues::new("a", [0.0, 50.0]),
                (0.0, 50.0),
                (0.2, 1.0),
            )
            .expect("al"),
        ))
        .expect("pa")
        .source_rows(SourceRows::new([11, 12]).expect("sr"))
        .theme(Theme::publication())
        .size(640, 480)
        .y_limits(0.0, 3.0)
        .legend(LegendPolicy::Hidden);
        let al_o = Plot::scatter(
            NumericValues::new("x", [2.37, 3.37]),
            NumericValues::new("y", [1.37, 1.37]),
        )
        .point_alpha(crate::alpha::AlphaEncoding::observations(
            AlphaValues::linear(
                NumericValues::new("a", [50.0, 100.0]),
                (50.0, 100.0),
                (0.2, 1.0),
            )
            .expect("al"),
        ))
        .expect("pa")
        .theme(Theme::publication())
        .source_rows(SourceRows::new([13, 14]).expect("sr"));
        let al_f = al_h
            .overlay(al_o)
            .expect("ov")
            .scale_group_with(
                ScaleShare::Domain,
                [
                    ScaleRef::at(
                        PanelPath::root(),
                        LayerSlot::Primary,
                        ScaleChannel::PointAlpha,
                    ),
                    ScaleRef::at(
                        PanelPath::root(),
                        LayerSlot::Added(0),
                        ScaleChannel::PointAlpha,
                    ),
                ],
            )
            .expect("sg")
            .render_for_picking()
            .expect("pick");
        let al_px = al_f.output().pixels().expect("px");
        let aw = al_px.width() as usize;
        let ab = al_px.as_bytes();
        let al_at = |row: usize| -> [u8; 4] {
            let b = al_f
                .elements()
                .iter()
                .find(|e| {
                    e.role() == crate::elements::ElementRole::Point
                        && e.source_rows().is_some_and(|sr| sr.as_slice() == [row])
                })
                .expect("pt")
                .ink_bounds()
                .expect("b");
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let off = ((b.top() + b.height() * 0.5).round() as usize * aw
                + (b.left() + b.width() * 0.5).round() as usize)
                * 4;
            [ab[off], ab[off + 1], ab[off + 2], ab[off + 3]]
        };
        assert_ne!(al_at(11), al_at(12), "alpha at 0 vs 50 must differ");
        assert_eq!(
            al_at(12),
            al_at(13),
            "shared PointAlpha domain must yield identical blended RGBA for 50"
        );
        assert_ne!(al_at(13), al_at(14), "alpha at 50 vs 100 must differ");

        // 5. Canvas transitive merge of intra-plot (Primary, Added(0)) + Canvas (panel 0, panel 1).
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
        let _ = WidthScale::linear(1.0, 4.0);
    }
}
