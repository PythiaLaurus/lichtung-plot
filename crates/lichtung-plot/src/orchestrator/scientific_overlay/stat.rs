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
    pub(super) owner: crate::elements::ElementRef,
    pub(super) results: Vec<StatResult>,
    size_guides: Vec<usize>,
}

/// Distribution fits are local to a single placement and layer slot.
/// Ranges name the actual registered facets, including empty cells.
pub(super) struct Populations<'a> {
    partitions: &'a [std::ops::Range<usize>],
    plans: std::collections::HashMap<usize, crate::stats::DistributionPlan>,
}

impl<'a> Populations<'a> {
    pub(super) fn new(partitions: &'a [std::ops::Range<usize>]) -> Self {
        Self {
            partitions,
            plans: std::collections::HashMap::new(),
        }
    }

    /// Prepare before pooling temporal axes, once in panel and declaration order.
    pub(super) fn prepare_panel(
        &mut self,
        panels: &mut [PlotRegistrationBuild<'_>],
        index: usize,
    ) -> Result<()> {
        while self
            .partitions
            .first()
            .is_some_and(|range| index >= range.end)
        {
            self.plans.clear();
            self.partitions = &self.partitions[1..];
        }
        let partition = self
            .partitions
            .first()
            .filter(|range| range.contains(&index));
        let source = panels[index].source;
        for entry in source.added_layers_spec() {
            let Some(layer) = entry.as_authored() else {
                continue;
            };
            let panel = &panels[index];
            let facet = panel.scope.numeric_owner.original_facet.as_ref();
            if layer.visible
                && layer.stat.is_some()
                && layer.matches_destination(source, facet, &panel.scope.local_panel_path())
            {
                let prepared = prepare(
                    panel,
                    entry.slot,
                    layer,
                    partition.map(|range| &panels[range.clone()]),
                    &mut self.plans,
                )
                .map_err(|e| e.with_prefix(&format!("added layer {}", entry.slot)))?;
                let overlays = &mut panels[index].scientific_overlays;
                reserve_source(overlays, 1)?;
                overlays.push(ScientificOverlaySlot::Stat {
                    slot: entry.slot,
                    prepared: Box::new(prepared),
                });
            }
        }
        Ok(())
    }
}

/// Only rows routed to an actual destination train shared grids and denominators.
fn shared_distribution<'a>(
    panels: &[PlotRegistrationBuild<'_>],
    slot: usize,
    layer: &AuthoredLayer,
    producer: &crate::stats::Stat,
    plans: &'a mut std::collections::HashMap<usize, crate::stats::DistributionPlan>,
) -> Result<&'a crate::stats::DistributionPlan> {
    use std::collections::hash_map::Entry;
    plans
        .try_reserve(1)
        .map_err(|e| Error::Render(format!("layer distribution populations: {e}").into()))?;
    match plans.entry(slot) {
        Entry::Occupied(entry) => Ok(entry.into_mut()),
        Entry::Vacant(entry) => {
            let len = layer.row_count().unwrap_or_default();
            let mut mask = Vec::new();
            reserve_source(&mut mask, len)?;
            mask.resize(len, false);
            for panel in panels {
                crate::operation::check()?;
                let facet = panel.scope.numeric_owner.original_facet.as_ref();
                if !layer.matches_destination(panel.source, facet, &panel.scope.local_panel_path())
                {
                    continue;
                }
                if let Some(keep) = layer.row_mask(facet) {
                    for (all, here) in mask.iter_mut().zip(keep) {
                        *all |= here;
                    }
                } else {
                    mask.fill(true);
                    break;
                }
            }
            let sample = crate::stats::LayerSample::new(
                layer,
                panels[0].source.facet_spec(),
                None,
                Some(&mask),
            )?;
            Ok(entry.insert(producer.train_distribution(sample, None)?))
        }
    }
}

fn prepare(
    panel: &PlotRegistrationBuild<'_>,
    slot: usize,
    layer: &AuthoredLayer,
    siblings: Option<&[PlotRegistrationBuild<'_>]>,
    plans: &mut std::collections::HashMap<usize, crate::stats::DistributionPlan>,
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
    if !producer.retains_visual_columns()
        && (layer.point_size.is_some()
            || layer.line_width.is_some()
            || layer
                .point_color
                .as_ref()
                .is_some_and(|channel| !matches!(channel, crate::scales::ColorChannel::Fixed(_))))
    {
        return Err(Error::Data(
            "a statistical layer cannot pair source visual columns with computed rows".into(),
        ));
    }
    let inputs = crate::elements::ops::authored_layer_data(layer, &owner, Some(host));
    let selection = if let Some(siblings) =
        siblings.filter(|_| producer.is_distribution() && layer.split.is_some())
    {
        crate::stats::StatSelection::Shared(shared_distribution(
            siblings, slot, layer, producer, plans,
        )?)
    } else {
        crate::stats::StatSelection::All
    };
    let groups = producer.prepare(
        layer,
        &owner,
        inputs,
        scope
            .numeric_owner
            .original_facet
            .as_ref()
            .zip(host.facet_spec()),
        selection,
        |first, value| Ok((first, value)),
    )?;
    let mut views = Vec::new();
    let mut size_guides = Vec::new();
    let mut mappings = Vec::new();
    let capacity = groups
        .len()
        .checked_mul(layer.elements.len())
        .ok_or_else(|| Error::Data("too many statistical layer views".into()))?;
    reserve_source(&mut views, capacity)?;
    for element in &layer.elements {
        if element.visible == Some(false) {
            continue;
        }
        let start = views.len();
        for (first, result) in &groups {
            crate::operation::checkpoint()?;
            let Some(mut view) = layer.mapped_element(element, result, *first)? else {
                continue;
            };
            host.convert_stat_coordinates(&mut view)?;
            views.push(view);
        }
        train_size(&mut views[start..])?;
        if views
            .get(start)
            .is_some_and(|view| view.point_size.is_some())
        {
            let mapping = element
                .get_mappings()
                .iter()
                .find(|m| m.target() == crate::data::DataRole::PointSize);
            if !mappings.contains(&mapping) {
                reserve_source(&mut size_guides, 1)?;
                reserve_source(&mut mappings, 1)?;
                size_guides.push(start);
                mappings.push(mapping);
            }
        }
    }
    let results = collect_source(groups.into_iter().map(|(_, value)| Ok(value)))?;
    Ok(PreparedStat {
        views,
        owner,
        results,
        size_guides,
    })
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

/// Train one marker scale across all actual groups of an element. The
/// statistical columns retain their original values in the frozen results.
fn train_size(views: &mut [AuthoredLayer]) -> Result<()> {
    let mut domain: Option<(f64, f64)> = None;
    for view in &*views {
        let Some((values, scale)) = &view.point_size else {
            continue;
        };
        if scale.get_domain().is_some() {
            continue;
        }
        if let Some((lo, hi)) =
            crate::orchestrator::coordinates_extras::finite_numeric_domain(values)
        {
            domain = Some(domain.map_or((lo, hi), |(a, b)| (lo.min(a), hi.max(b))));
        }
    }
    if let Some((lo, hi)) = domain.filter(|(lo, hi)| lo < hi) {
        for view in views {
            if let Some((_, scale)) = &mut view.point_size {
                if scale.get_domain().is_none() {
                    *scale = scale.clone().domain(lo, hi)?;
                }
            }
        }
    }
    Ok(())
}

/// Color and width belong to the layer. Every distinct point-size
/// mapping trains across its own groups and has its own guide.
#[derive(Clone, Copy)]
pub(crate) struct GuideViews<'a> {
    pub(crate) layer: &'a AuthoredLayer,
    prepared: Option<&'a PreparedStat>,
}

impl<'a> GuideViews<'a> {
    pub(crate) fn sizes(
        self,
    ) -> impl Iterator<Item = &'a (crate::NumericValues, crate::scales::SizeScale)> {
        let authored = self
            .layer
            .point_size
            .as_ref()
            .filter(|_| self.prepared.is_none());
        authored
            .into_iter()
            .chain(self.prepared.into_iter().flat_map(|p| {
                p.size_guides
                    .iter()
                    .filter_map(move |&idx| p.views[idx].point_size.as_ref())
            }))
    }
}

pub(crate) fn guides<'a>(
    overlays: &'a [ScientificOverlaySlot<'_>],
    slot: usize,
    layer: &'a AuthoredLayer,
) -> Option<GuideViews<'a>> {
    if layer.stat.is_none() {
        return Some(GuideViews {
            layer,
            prepared: None,
        });
    }
    match super::find_overlay_slot(overlays, slot) {
        Some(ScientificOverlaySlot::Stat { prepared, .. }) => Some(GuideViews {
            layer: prepared.views.first()?,
            prepared: Some(prepared),
        }),
        _ => None,
    }
}
