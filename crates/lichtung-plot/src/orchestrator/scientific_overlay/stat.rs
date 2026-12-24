//! Per-occurrence statistical layers, shared by axis training, marks and result readback.

use super::{PlotRegistrationBuild, ScientificOverlaySlot};
use crate::{
    data::source::{collect_source, reserve_source},
    elements::{project_mappings, AuthoredLayer, Computed, ElementScope, LayerSlot, MappingTable},
    stats::StatResult,
    Error, Result,
};

pub(crate) struct PreparedStat {
    pub(crate) views: Vec<AuthoredLayer>,
    pub(super) owner: crate::elements::ElementRef,
    pub(super) results: Vec<StatResult>,
    size_guides: Vec<usize>,
}

/// Result tables for one declaration at one actual destination. `first` is
/// absent for a whole-panel operation; those tables carry a row projection.
struct PanelTables<'a> {
    panel: usize,
    host: &'a crate::builder::PlotDescription,
    layer: &'a AuthoredLayer,
    owner: crate::elements::ElementRef,
    groups: Vec<(Option<usize>, StatResult)>,
    facets: Vec<(
        crate::data::GroupDimension,
        crate::data::RawKey,
        crate::data::RawKey,
    )>,
}

struct LayerRun<'a> {
    slot: usize,
    tables: Vec<PanelTables<'a>>,
    distribution: Option<crate::stats::DistributionPlan>,
}

/// Isolate each mounting of a declaration, including repeated Canvas slots.
/// A non-faceted plot occupies exactly one registration.
pub(super) fn prepare_layers(
    panels: &mut [PlotRegistrationBuild<'_>],
    partitions: &[std::ops::Range<usize>],
) -> Result<()> {
    let mut start = 0;
    for range in partitions {
        for panel in &mut panels[start..range.start] {
            prepare_occurrence(std::slice::from_mut(panel), false)?;
        }
        prepare_occurrence(&mut panels[range.clone()], true)?;
        start = range.end;
    }
    for panel in &mut panels[start..] {
        prepare_occurrence(std::slice::from_mut(panel), false)?;
    }
    Ok(())
}

fn prepare_occurrence(panels: &mut [PlotRegistrationBuild<'_>], faceted: bool) -> Result<()> {
    let Some(first) = panels.first() else {
        return Ok(());
    };
    // Per-panel measurement plans can give these registrations different
    // source references. They retain the same declaration slots and order.
    let mut runs = collect_source(
        first
            .source
            .added_layers_spec()
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let layer = entry.as_authored()?;
                (layer.visible && layer.stat.is_some()).then(|| {
                    Ok((
                        index,
                        LayerRun {
                            slot: entry.slot,
                            tables: Vec::new(),
                            distribution: None,
                        },
                    ))
                })
            }),
    )?;
    if runs.is_empty() {
        return Ok(());
    }
    // Preserve callback order: panel, layer, then first observed group.
    for (index, panel) in panels.iter().enumerate() {
        let source = panel.source;
        let facet = panel.scope.numeric_owner.original_facet.as_ref();
        let path = panel.scope.local_panel_path();
        for (position, run) in &mut runs {
            let entry = &source.added_layers_spec()[*position];
            debug_assert_eq!(run.slot, entry.slot);
            let layer = entry.as_authored().expect("same authored declaration");
            if layer.matches_destination(source, facet, &path) {
                let tables = prepare_tables(panel, index, layer, faceted.then_some(panels), run)
                    .map_err(|e| e.with_prefix(&format!("added layer {}", run.slot)))?;
                crate::data::source::push_source(&mut run.tables, tables)?;
            }
        }
    }
    // Only now do all groups contributing to a mapped scale exist. No
    // subsequent axis, guide or mark requests another statistical fit.
    for (_, run) in runs {
        let slot = run.slot;
        drop(run.distribution);
        let projections = compute_mappings(&run.tables)
            .map_err(|e| e.with_prefix(&format!("added layer {slot}")))?;
        let mut remaining = projections.as_slice();
        for tables in run.tables {
            let (computed, rest) = remaining.split_at(if remaining.is_empty() {
                0
            } else {
                tables.groups.len()
            });
            remaining = rest;
            let panel = tables.panel;
            let prepared = project(tables, computed)
                .map_err(|e| e.with_prefix(&format!("added layer {slot}")))?;
            crate::data::source::push_source(
                &mut panels[panel].scientific_overlays,
                ScientificOverlaySlot::Stat {
                    slot,
                    prepared: Box::new(prepared),
                },
            )?;
        }
    }
    Ok(())
}

/// Only rows routed to an actual destination train shared grids and denominators.
fn shared_distribution(
    panels: &[PlotRegistrationBuild<'_>],
    layer: &AuthoredLayer,
    producer: &crate::stats::Stat,
) -> Result<crate::stats::DistributionPlan> {
    let len = layer.row_count().unwrap_or_default();
    let mut mask = Vec::new();
    reserve_source(&mut mask, len)?;
    mask.resize(len, false);
    for panel in panels {
        crate::operation::check()?;
        let facet = panel.scope.numeric_owner.original_facet.as_ref();
        if !layer.matches_destination(panel.source, facet, &panel.scope.local_panel_path()) {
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
    let sample =
        crate::stats::LayerSample::new(layer, panels[0].source.facet_spec(), None, Some(&mask))?;
    producer.train_distribution(sample, None)
}

fn prepare_tables<'a>(
    panel: &PlotRegistrationBuild<'a>,
    index: usize,
    layer: &'a AuthoredLayer,
    siblings: Option<&[PlotRegistrationBuild<'_>]>,
    run: &mut LayerRun<'a>,
) -> Result<PanelTables<'a>> {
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
    .authored_owner(host, LayerSlot::Added(run.slot), layer);
    let producer = layer.stat.as_ref().expect("statistical layer");
    layer.validate_mappings(true)?;
    let facets = if layer.has_computed_mappings() {
        let facets = crate::stats::fixed_facets(
            host.facet_spec()
                .zip(scope.numeric_owner.original_facet.as_ref()),
        )?;
        let keys = crate::stats::PopulationKeys::mapped(layer, &facets);
        layer.validate_mapping_scopes(&keys)?;
        facets
    } else {
        Vec::new()
    };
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
        if run.distribution.is_none() {
            run.distribution = Some(shared_distribution(siblings, layer, producer)?);
        }
        crate::stats::StatSelection::Shared(
            run.distribution.as_ref().expect("trained distribution"),
        )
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
    Ok(PanelTables {
        panel: index,
        host,
        layer,
        owner,
        groups,
        facets,
    })
}

fn compute_mappings(tables: &[PanelTables<'_>]) -> Result<Vec<Vec<Computed>>> {
    let Some(first) = tables.first().filter(|t| t.layer.has_computed_mappings()) else {
        return Ok(Vec::new());
    };
    let keys = collect_source(
        tables
            .iter()
            .map(|t| Ok(crate::stats::PopulationKeys::mapped(t.layer, &t.facets))),
    )?;
    let groups = collect_source(tables.iter().zip(&keys).flat_map(|(t, keys)| {
        t.groups.iter().map(move |(first, result)| {
            Ok(MappingTable {
                first: *first,
                result,
                keys,
            })
        })
    }))?;
    project_mappings(first.layer, &groups)
}

fn project(tables: PanelTables<'_>, computed: &[Vec<Computed>]) -> Result<PreparedStat> {
    let PanelTables {
        host,
        layer,
        owner,
        groups,
        ..
    } = tables;
    let mut views = Vec::new();
    let mut size_guides = Vec::new();
    let mut mappings = Vec::new();
    let capacity = groups
        .len()
        .checked_mul(layer.elements.len())
        .ok_or_else(|| Error::Data("too many statistical layer views".into()))?;
    reserve_source(&mut views, capacity)?;
    let direct = Computed::default();
    for (mark, element) in layer
        .elements
        .iter()
        .filter(|el| el.visible != Some(false))
        .enumerate()
    {
        let start = views.len();
        for (group, (first, result)) in groups.iter().enumerate() {
            crate::operation::checkpoint()?;
            let columns = computed.get(group).map_or(&direct, |v| &v[mark]);
            let Some(mut view) = layer.mapped_element(element, result, *first, columns)? else {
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
            let mapping = element.mappings.iter().find(|m| {
                m.target() == crate::elements::MappingTarget::Data(crate::data::DataRole::PointSize)
            });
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
