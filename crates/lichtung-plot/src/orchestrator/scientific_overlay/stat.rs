//! Per-occurrence statistical layers, shared by axis training, marks and result readback.

use super::{PlotRegistrationBuild, ScientificOverlaySlot};
use crate::{
    data::source::{collect_source, reserve_source},
    elements::{AuthoredLayer, ElementScope, LayerSlot},
    stats::StatResult,
    Error, Result,
};

pub(crate) struct PreparedStat {
    pub(super) views: Vec<AuthoredLayer>,
    pub(super) results: Vec<StatResult>,
}

/// A computed coordinate can introduce a date or time axis. Evaluate before
/// temporal pooling so every consumer uses the same occurrence and domain.
pub(super) fn prepare_panel(panel: &mut PlotRegistrationBuild<'_>) -> Result<()> {
    let facet = panel.scope.numeric_owner.original_facet.as_ref();
    for entry in panel.source.added_layers_spec() {
        let Some(layer) = entry.as_authored() else {
            continue;
        };
        if layer.visible
            && layer.stat.is_some()
            && layer.matches_destination(panel.source, facet, &panel.scope.local_panel_path())
        {
            let prepared = prepare(panel, entry.slot, layer)
                .map_err(|e| e.with_prefix(&format!("added layer {}", entry.slot)))?;
            reserve_source(&mut panel.scientific_overlays, 1)?;
            panel.scientific_overlays.push(ScientificOverlaySlot::Stat {
                slot: entry.slot,
                prepared,
            });
        }
    }
    Ok(())
}

fn prepare(
    panel: &PlotRegistrationBuild<'_>,
    slot: usize,
    layer: &AuthoredLayer,
) -> Result<PreparedStat> {
    let host = panel.source;
    let scope = &panel.scope;
    let occurrence = &scope.occurrence;
    let owner = ElementScope {
        root: &occurrence.root,
        ancestors: &occurrence.ancestors,
        placement: &occurrence.placement,
        active_panel: &scope.panel_path(),
        declaring_panel: &occurrence.declaring_panel,
    }
    .authored_owner(host, LayerSlot::Added(slot), layer);
    let producer = layer.stat.as_ref().expect("statistical layer");
    layer.validate_mappings(true)?;
    if layer.point_size.is_some()
        || layer.line_width.is_some()
        || layer
            .point_color
            .as_ref()
            .is_some_and(|channel| !matches!(channel, crate::scales::ColorChannel::Fixed(_)))
    {
        return Err(Error::Data(
            "a statistical layer cannot pair source visual columns with computed rows".into(),
        ));
    }
    let inputs = crate::elements::ops::authored_layer_data(layer, &owner, Some(host));
    let groups = producer.prepare(
        layer,
        &owner,
        inputs,
        scope.numeric_owner.original_facet.as_ref(),
        |first, value| Ok((first, value)),
    )?;
    let mut views = Vec::new();
    let capacity = groups
        .len()
        .checked_mul(layer.elements.len())
        .ok_or_else(|| Error::Data("too many statistical layer views".into()))?;
    reserve_source(&mut views, capacity)?;
    for element in &layer.elements {
        for (first, result) in &groups {
            crate::operation::checkpoint()?;
            let mut view = layer.mapped_element(element, result, *first)?;
            host.convert_stat_coordinates(&mut view)?;
            views.push(view);
        }
    }
    let results = collect_source(groups.into_iter().map(|(_, value)| Ok(value)))?;
    Ok(PreparedStat { views, results })
}

/// A non-statistical layer is a single view; an empty statistical sample has none.
pub(crate) fn views<'a>(
    overlays: &'a [ScientificOverlaySlot<'_>],
    slot: usize,
    layer: &'a AuthoredLayer,
) -> &'a [AuthoredLayer] {
    if layer.stat.is_none() {
        return std::slice::from_ref(layer);
    }
    match super::find_overlay_slot(overlays, slot) {
        Some(ScientificOverlaySlot::Stat { prepared, .. }) => &prepared.views,
        _ => &[],
    }
}
