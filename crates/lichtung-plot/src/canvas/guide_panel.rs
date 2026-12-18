//! Canvas placement for authored and routed guides, retaining the original guide owner.

mod floating;
pub(crate) use floating::{Claims, FloatingGuides};

use super::{Canvas, CanvasAnchor, PreparedCanvasTopology, Root, RootSource};
use crate::coordinates::Orientation;
use crate::decorations::legend::discrete::{GuideSlot, PreparedGuide};
use crate::decorations::legend::{GuidePlacement, Legend, LegendDrawPlan};
use crate::guides::{CanvasLegendPolicy, LegendPolicy};
use crate::layout::fit::{FitOutcome, FitScope};
use crate::layout::{
    AddressRole, LayoutNode, PaintRole, PanelPath, PixelRect, PreparedTextRequirement,
};
use crate::layout::{FacetCell, PanelStep};
use crate::orchestrator::registration::PlotRegistration;
use crate::text::TextRequestContext;
use crate::{Error, Result};
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    Shared,
    Plot { level: usize, index: usize },
    Inset { level: usize },
}

pub(super) struct Route {
    pub(super) source: Source,
    pub(super) owner: PanelPath,
    pub(super) destination: usize,
}

/// Canonical source anchors to destinations. Resolve before invoking formatters;
/// install only after the source has contributed its original font census.
#[derive(Default)]
pub(crate) struct LegendRoutes {
    pub(super) destinations: Vec<Route>,
    pub(super) claimed_plots: BTreeSet<usize>,
}

fn panel_location(nodes: &[super::CanvasNodeMeta<'_>], level: usize, index: usize) -> String {
    let node = &nodes[level];
    let local = node.canvas.placements.owner_label(index);
    if node.prefix_path.is_root() {
        local
    } else {
        let full = node
            .canvas
            .placements
            .owner_path_prefixed(&node.prefix_path, index);
        format!("{local} at {full:?}")
    }
}

#[derive(Default)]
struct SourceIndex<'src> {
    names: Vec<Option<HashMap<&'src str, usize>>>,
    cells: super::row_facets::FacetCells,
}

fn individual_guides(plot: &crate::builder::PlotDescription) -> bool {
    plot.has_facets()
        && matches!(
            plot.kind(),
            crate::plots::PlotKind::Heatmap | crate::plots::PlotKind::Beeswarm
        )
}

impl SourceIndex<'_> {
    fn check_facet(
        &mut self,
        spec: &crate::layout::FacetSpec,
        cell: &FacetCell,
        path: &PanelPath,
    ) -> Result<()> {
        cell.require_raw_levels("Legend::from_panel")?;
        if !self.cells.occupied(spec)?.contains(cell) {
            return Err(Error::Data(format!("no occupied facet at {path:?}").into()));
        }
        Ok(())
    }
}

fn resolve_source_path<'src>(
    nodes: &[super::CanvasNodeMeta<'src>],
    start_level: usize,
    path: &PanelPath,
    sources: &mut SourceIndex<'src>,
) -> Result<(usize, usize, PanelPath)> {
    let steps = path.steps();
    if steps.is_empty() {
        return Err(Error::Data(
            format!("no actual plot anchor at {path:?}").into(),
        ));
    }
    let mut current = start_level;
    for (step_index, step) in steps.iter().enumerate() {
        crate::operation::check()?;
        let placements = &nodes[current].canvas.placements;
        let index = match step {
            PanelStep::Named(name) => {
                let cached = &mut sources.names[current];
                if cached.is_none() {
                    *cached = Some(placements.build_name_index()?);
                }
                cached
                    .as_ref()
                    .expect("named panel index built")
                    .get(name.as_str())
                    .copied()
                    .ok_or_else(|| super::placement::Placements::unknown_name_error(name))?
            }
            other => placements.resolve_step(other)?,
        };
        if let Some(plot) = placements.plot(index) {
            let suffix = &steps[step_index + 1..];
            if let (Some(spec), [PanelStep::Facet(cell)]) = (plot.facet_spec(), suffix) {
                sources.check_facet(spec, cell, path)?;
            } else {
                plot.check_panel(suffix)?;
            }
            let mut owner = floating::panel_path(nodes, current, index);
            if individual_guides(plot) {
                let [PanelStep::Facet(cell)] = suffix else {
                    return Err(Error::Data(format!("Legend::from_panel requires an occupied facet for the individual guides at {owner:?}").into()));
                };
                owner = owner.facet(cell.clone());
            }
            return Ok((current, index, owner));
        }
        if placements.canvas(index).is_none() || step_index + 1 == steps.len() {
            return Err(Error::Data(
                format!("no actual plot anchor at {path:?}").into(),
            ));
        }
        let Some(next) = nodes[current].children.get(index).copied().flatten() else {
            return Err(Error::Render(
                "nested Canvas mount has no prepared level".into(),
            ));
        };
        current = next;
    }
    Err(Error::Data(
        format!("no actual plot anchor at {path:?}").into(),
    ))
}

fn mounted_source<'src>(
    nodes: &[super::CanvasNodeMeta<'src>],
    level: usize,
    path: &PanelPath,
    names: &mut SourceIndex<'src>,
) -> Result<(PanelPath, Source, LegendPolicy)> {
    let Some(cut) = path
        .steps()
        .iter()
        .position(|step| matches!(step, PanelStep::Inset(_)))
    else {
        let (level, index, owner) = resolve_source_path(nodes, level, path, names)?;
        let plot = nodes[level]
            .canvas
            .placements
            .plot(index)
            .expect("resolved Plot");
        return Ok((
            owner,
            Source::Plot { level, index },
            plot.legend_policy_spec(),
        ));
    };
    let (prefix, steps) = path.steps().split_at(cut);
    let (level, index, _) =
        resolve_source_path(nodes, level, &PanelPath::from_steps(prefix), names)?;
    let parent = nodes[level]
        .canvas
        .placements
        .plot(index)
        .expect("resolved Plot");
    let mut path = floating::panel_path(nodes, level, index);
    if parent.has_facets() {
        let Some(PanelStep::Facet(key)) = prefix.last() else {
            return Err(Error::Data(
                "inset source requires an occupied parent facet".into(),
            ));
        };
        path = path.facet(key.clone());
    }
    let (owner, policy) = inset_path(parent, &path, steps)?;
    Ok((owner, Source::Inset { level }, policy))
}

fn inset_path(
    mut plot: &crate::builder::PlotDescription,
    owner: &PanelPath,
    steps: &[PanelStep],
) -> Result<(PanelPath, LegendPolicy)> {
    let mut tail = steps;
    let mut cell = match owner.steps().last() {
        Some(PanelStep::Facet(cell)) if plot.has_facets() => Some(cell),
        _ => None,
    };
    while let Some((step, rest)) = tail.split_first() {
        crate::operation::check()?;
        let PanelStep::Inset(index) = step else {
            return Err(Error::Data(format!("no actual inset at {steps:?}").into()));
        };
        plot = plot
            .insets_spec()
            .get(*index)
            .and_then(|inset| inset.child_at(cell.take()))
            .ok_or_else(|| Error::Data(format!("no actual inset at {steps:?}").into()))?;
        tail = rest;
        if plot.has_facets() {
            if let [PanelStep::Facet(key), more @ ..] = rest {
                plot.check_panel(&rest[..1])?;
                cell = Some(key);
                tail = more;
            } else if individual_guides(plot) || !rest.is_empty() {
                return Err(Error::Data(
                    format!("inset legend requires an occupied facet at {steps:?}").into(),
                ));
            }
        }
    }
    let length = steps.len() - usize::from(cell.is_some() && !individual_guides(plot));
    Ok((
        owner.prefixed(&PanelPath::from_steps(&steps[..length])),
        plot.legend_policy_spec(),
    ))
}

pub(super) fn resolve_legend_routes(
    nodes: &[super::CanvasNodeMeta<'_>],
) -> Result<(Vec<LegendRoutes>, Claims)> {
    let mut sources = SourceIndex::default();
    crate::data::source::reserve_source(&mut sources.names, nodes.len())?;
    sources.names.resize_with(nodes.len(), || None);
    let mut routes = Vec::new();
    crate::data::source::reserve_source(&mut routes, nodes.len())?;
    routes.resize_with(nodes.len(), LegendRoutes::default);
    let mut claims = Claims::default();
    for (level, node) in nodes.iter().enumerate() {
        crate::operation::check()?;
        let canvas = node.canvas;
        for destination in 0..canvas.placements.len() {
            crate::operation::check()?;
            let Some(legend) = canvas.placements.legend_route(destination) else {
                if let Some(plot) = canvas.placements.plot(destination) {
                    claims.collect(plot, Some((level, destination)), nodes, &mut sources)?;
                }
                continue;
            };
            let (source, owner) = match (canvas.legend_policy, legend.source()) {
                (CanvasLegendPolicy::Shared, crate::guides::LegendSource::Shared) => {
                    (Source::Shared, node.prefix_path.clone())
                }
                (CanvasLegendPolicy::PerPlot, crate::guides::LegendSource::Panel(path)) => {
                    let (owner, source, _) = mounted_source(nodes, level, path, &mut sources)
                        .map_err(|error| match error {
                            Error::Data(d) => Error::Data(d.with_prefix(&format!(
                                "Legend::from_panel({path:?}) at {}",
                                panel_location(nodes, level, destination)
                            ))),
                            other => other,
                        })?;
                    if let Source::Plot {
                        level: source_level,
                        index,
                    } = source
                    {
                        routes[source_level].claimed_plots.insert(index);
                    }
                    (source, owner)
                }
                _ => continue,
            };
            claims.claim(
                &owner,
                panel_location(nodes, level, destination),
                nodes,
                Some(source),
            )?;
            let destinations = &mut routes[level].destinations;
            crate::layout::fit::reserve_growth(destinations, 1, "guide destinations")?;
            destinations.push(Route {
                source,
                owner,
                destination,
            });
        }
    }
    Ok((routes, claims))
}

/// Move the parent-wide slot, or the selected native cell's own guide.
/// Build a path index once per requested partition, never per destination.
#[derive(Default)]
struct FacetGuides(HashMap<PanelPath, usize>);

impl FacetGuides {
    fn take(
        &mut self,
        composition: &mut super::PreparedComposition,
        owner: &PanelPath,
        plots: &mut [PlotRegistration<'_>],
    ) -> Result<Option<GuidePanel>> {
        let super::PreparedComposition::Facets(grid) = composition else {
            unreachable!("row partition")
        };
        if owner == &grid.owner {
            return Ok(take_parent_guide(grid));
        }
        let slots = grid.plot_slots().expect("registered facet producers");
        if !self.0.contains_key(owner) {
            self.0
                .try_reserve(slots.len())
                .map_err(|e| Error::Render(format!("facet guide index: {e}").into()))?;
            for id in slots {
                crate::operation::check()?;
                self.0.insert(plots[id].scope.panel_path(), id);
            }
        }
        let id = *self
            .0
            .get(owner)
            .ok_or_else(|| Error::Data(format!("no occupied facet at {owner:?}").into()))?;
        take_local_guide(plots, id)
    }
}

fn take_parent_guide(
    grid: &mut crate::orchestrator::root::PreparedFacetTopology,
) -> Option<GuidePanel> {
    let mut panel = GuidePanel::routed(grid.parent_guide.take()?, None);
    panel.origin = GuideOrigin::Partition {
        theme: grid.appearance.clone(),
        slots: grid.plot_slots().expect("registered facet producers"),
    };
    Some(panel)
}

fn take_local_guide(plots: &mut [PlotRegistration<'_>], id: usize) -> Result<Option<GuidePanel>> {
    use crate::decorations::legend::discrete::scoped::GuideUse;
    let plot = &mut plots[id];
    if plot.policy.discrete_guide_use != GuideUse::Local {
        return Ok(None);
    }
    let slot = plot.local_guide_slot()?;
    plot.policy.discrete_guide_use = GuideUse::SharedSuppressed;
    plot.policy.continuous_guide_use = GuideUse::SharedSuppressed;
    Ok(slot.map(|slot| GuidePanel::routed(slot, Some(id))))
}

// A merged inset legend belongs to the partition, never an arbitrary cell.
fn take_registered_guide(
    plots: &mut [PlotRegistration<'_>],
    id: usize,
    insets: &mut crate::orchestrator::insets::PreparedInsets,
) -> Result<Option<GuidePanel>> {
    if let Some(level) = plots[id].scope.inset_partition {
        if !individual_guides(plots[id].source) {
            return Ok(take_parent_guide(
                insets.levels[level].facets_mut().expect("inset partition"),
            ));
        }
    }
    take_local_guide(plots, id)
}

pub(super) fn install_legend_routes(
    routes: Vec<LegendRoutes>,
    topologies: &mut [PreparedCanvasTopology],
    plots: &mut [PlotRegistration<'_>],
    prepared: &mut crate::orchestrator::insets::PreparedInsets,
    nodes: &[super::CanvasNodeMeta<'_>],
) -> Result<()> {
    // An inset slot is independent of the parent guide, even on a
    // row partition whose ordinary cells alias one merged descriptor.
    let mut insets = HashMap::new();
    for route in routes.iter().flat_map(|level| &level.destinations) {
        if matches!(route.source, Source::Inset { .. }) {
            crate::operation::check()?;
            insets
                .try_reserve(1)
                .map_err(|e| Error::Render(format!("inset guide index: {e}").into()))?;
            insets.insert(route.owner.clone(), None);
        }
    }
    if !insets.is_empty() {
        for plot in plots.iter() {
            crate::operation::check()?;
            if let Some(slot) = insets.get_mut(floating::guide_path(plot).as_ref()) {
                *slot = Some(plot.scope.id.slot);
            }
        }
    }
    let mut facets = FacetGuides::default();
    for (level, legend_routes) in routes.into_iter().enumerate() {
        crate::operation::check()?;
        for route in &legend_routes.destinations {
            crate::operation::check()?;
            let panel = match route.source {
                Source::Shared => topologies[level]
                    .shared_guide
                    .take()
                    .map(|slot| GuidePanel::routed(slot, None)),
                Source::Inset { level } => {
                    if nodes[level].canvas.legend_policy != CanvasLegendPolicy::PerPlot {
                        continue;
                    }
                    let id = insets[&route.owner].ok_or_else(|| {
                        Error::Data(format!("no mounted inset at {:?}", route.owner).into())
                    })?;
                    take_registered_guide(plots, id, prepared)?
                }
                Source::Plot { level, index } => {
                    if nodes[level].canvas.legend_policy != CanvasLegendPolicy::PerPlot {
                        continue;
                    }
                    match topologies[level].slots[index].as_mut() {
                        Some(CanvasAnchor::Plot(id)) => plots[id.slot]
                            .local_guide_slot()?
                            .map(|slot| GuidePanel::routed(slot, Some(id.slot))),
                        Some(CanvasAnchor::Facets(composition)) => {
                            facets.take(composition, &route.owner, plots)?
                        }
                        _ => {
                            return Err(Error::Data(
                                format!("no actual plot anchor at {:?}", route.owner).into(),
                            ))
                        }
                    }
                }
            };
            let Some(panel) = panel else { continue };
            let destination = &mut topologies[level].slots[route.destination];
            if !matches!(destination, Some(CanvasAnchor::DormantLegend)) {
                return Err(Error::Render(
                    "Canvas legend route does not address a dormant legend panel".into(),
                ));
            }
            *destination = Some(CanvasAnchor::Guide(Box::new(panel)));
        }
        topologies[level].legend_routes = legend_routes;
    }
    Ok(())
}

impl Root<'_> {
    // A foreign pin must not shadow the host's automatic merged legend.
    // Its text lives on the partition frame or, for an inside guide, the
    // first producer. Index its aliases once even if several cells host pins.
    fn local_partition_text(
        &self,
        host: &PlotRegistration<'_>,
        destinations: &mut HashMap<PanelPath, PanelPath>,
    ) -> Result<bool> {
        if !host.source.has_facets() {
            return Ok(false);
        }
        let super::PreparedComposition::Facets(grid) = self.plot_composition(host) else {
            unreachable!("faceted host")
        };
        let Some(guide) = &grid.parent_guide else {
            return Ok(false);
        };
        if !destinations.contains_key(&grid.owner) {
            let slots = grid.plot_slots().expect("registered facet producers");
            let owner = if guide.owner.leaf_role() == AddressRole::InsideGuide {
                self.plots[slots.start].scope.panel_path()
            } else {
                grid.owner.clone()
            };
            destinations
                .try_reserve(slots.len() + 1)
                .map_err(|e| Error::Render(format!("facet guide text routes: {e}").into()))?;
            destinations.insert(grid.owner.clone(), owner.clone());
            for slot in slots {
                crate::operation::check()?;
                destinations.insert(self.plots[slot].scope.panel_path(), owner.clone());
            }
        }
        Ok(true)
    }

    pub(crate) fn legend_destinations(&self) -> Result<HashMap<PanelPath, PanelPath>> {
        let mut destinations = HashMap::new();
        for (&(slot, _), guide) in &self.floating_guides {
            crate::operation::check()?;
            destinations
                .try_reserve(1)
                .map_err(|e| Error::Render(format!("floating guide text routes: {e}").into()))?;
            let host = &self.plots[slot];
            // Preserve the host's own guide address. Only an unambiguous
            // destination without a local legend gets a host shorthand.
            if !self.local_partition_text(host, &mut destinations)? && guide.alias_host {
                destinations.insert(
                    floating::registered_path(host).into_owned(),
                    guide.owner.clone(),
                );
            }
            guide.visit_sources(self, |path| {
                destinations.try_reserve(1).map_err(|e| {
                    Error::Render(format!("floating guide text routes: {e}").into())
                })?;
                destinations.insert(path, guide.owner.clone());
                Ok(())
            })?;
        }
        let RootSource::Canvas(root_canvas) = self.source else {
            return Ok(destinations);
        };
        let mut visit = |prefix: &PanelPath,
                         canvas: &Canvas,
                         topology: &PreparedCanvasTopology|
         -> Result<()> {
            for route in &topology.legend_routes.destinations {
                crate::operation::check()?;
                let Some(CanvasAnchor::Guide(guide)) = &topology.slots[route.destination] else {
                    continue;
                };
                let dest = canvas
                    .placements
                    .owner_path_prefixed(prefix, route.destination);
                guide.visit_sources(self, &route.owner, |owner| {
                    destinations.try_reserve(1).map_err(|e| {
                        Error::Render(format!("guide route reservation: {e}").into())
                    })?;
                    destinations.insert(owner, dest.clone());
                    Ok(())
                })?;
            }
            Ok(())
        };
        visit(&PanelPath::root(), root_canvas, self.canvas_topology())?;
        for level in &self.nested_canvases {
            crate::operation::check()?;
            visit(&level.prefix_path, level.canvas, level.topology())?;
        }
        Ok(destinations)
    }
}

pub(crate) struct GuidePanelPlan {
    pub(super) anchor: usize,
    pub(super) role: PaintRole,
    layer: String,
    pub(super) draw: LegendDrawPlan,
    descriptor: std::sync::Arc<PreparedGuide>,
}

impl GuidePanelPlan {
    pub(crate) fn paint(
        &self,
        backend: &mut dyn crate::render::backend::Backend,
        owner: &PanelPath,
        picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
    ) -> Result<()> {
        use crate::render::backend::{with_layer, with_paint};
        with_paint(backend, owner, self.role, None, |backend| {
            with_layer(backend, &self.layer, |backend| {
                self.draw
                    .draw_panel(backend, owner, &self.descriptor, picking)
            })
        })
    }

    pub(crate) fn report_node(&self, owner: &PanelPath, root_height: f64) -> Result<LayoutNode> {
        self.draw
            .report_node(owner, root_height, self.role == PaintRole::SharedLegend)
    }

    pub(crate) fn observe_geometry(
        &self,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
    ) -> Result<()> {
        self.draw.geometry(geometry)
    }
}

enum GuideOrigin {
    Local,
    Plot(usize),
    Partition {
        theme: Box<crate::theme::ResolvedTheme>,
        slots: std::ops::Range<usize>,
    },
}

pub(crate) struct GuidePanel {
    pub(super) slot: GuideSlot,
    origin: GuideOrigin,
    placement: GuidePlacement,
    intrinsics: std::sync::OnceLock<((f64, f64), f64)>,
}

impl GuidePanel {
    pub(super) fn source_theme<'a>(
        &'a self,
        root: &'a Root<'_>,
    ) -> Option<&'a crate::theme::ResolvedTheme> {
        match &self.origin {
            GuideOrigin::Local => None,
            GuideOrigin::Plot(slot) => Some(&root.plots[*slot].appearance),
            GuideOrigin::Partition { theme, .. } => Some(theme),
        }
    }

    pub(super) fn visit_sources(
        &self,
        root: &Root<'_>,
        owner: &PanelPath,
        mut visit: impl FnMut(PanelPath) -> Result<()>,
    ) -> Result<()> {
        visit(owner.clone())?;
        match &self.origin {
            GuideOrigin::Partition { slots, .. } => {
                for slot in slots.clone() {
                    crate::operation::check()?;
                    visit(root.plots[slot].scope.panel_path())?;
                }
            }
            GuideOrigin::Plot(id) if root.plots[*id].kind() == crate::plots::PlotKind::Marginal => {
                use crate::layout::MarginalRegion::{Joint, Right, Top};
                for region in [Joint, Top, Right] {
                    visit(owner.clone().marginal(region))?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn authored(
        owner: crate::layout::ComponentAddress,
        origin: crate::numeric::context::CanvasPanelOrigin,
        canvas_occurrence: Option<usize>,
        groups: &[crate::guides::LegendGroup],
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let slot = GuideSlot {
            descriptor: PreparedGuide::authored(
                groups,
                origin,
                canvas_occurrence,
                theme,
                labels,
                operation,
            )?,
            owner,
        };
        Ok(Self::from_slot(slot, Orientation::Vertical, None))
    }

    pub(crate) fn authored_for_rail(
        owner: crate::layout::ComponentAddress,
        scope: &crate::orchestrator::registration::Scope,
        rail: usize,
        groups: &[crate::guides::LegendGroup],
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let slot = GuideSlot {
            descriptor: PreparedGuide::authored_for_rail(
                groups, scope, rail, theme, labels, operation,
            )?,
            owner,
        };
        Ok(Self::from_slot(slot, Orientation::Vertical, None))
    }

    pub(crate) fn authored_entry(
        owner: crate::layout::ComponentAddress,
        entry: &crate::guides::LegendEntry,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let slot = GuideSlot {
            descriptor: PreparedGuide::authored_entry_for_rail(entry, theme, operation)?,
            owner,
        };
        Ok(Self::from_slot(slot, Orientation::Vertical, None))
    }

    pub(crate) fn authored_detached(
        owner: crate::layout::ComponentAddress,
        groups: &[crate::guides::LegendGroup],
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let slot = GuideSlot {
            descriptor: PreparedGuide::authored_detached(groups, theme, labels, operation)?,
            owner,
        };
        Ok(Self::from_slot(slot, Orientation::Vertical, None))
    }

    pub(crate) fn symbol(
        owner: crate::layout::ComponentAddress,
        symbol: &crate::guides::LegendSymbol,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let slot = GuideSlot {
            descriptor: PreparedGuide::authored_symbol(symbol, theme, operation)?,
            owner,
        };
        Ok(Self::from_slot(slot, Orientation::Vertical, None))
    }

    pub(crate) fn frozen(
        owner: crate::layout::ComponentAddress,
        descriptor: std::sync::Arc<PreparedGuide>,
        placement: GuidePlacement,
    ) -> Self {
        let slot = GuideSlot { descriptor, owner };
        Self {
            slot,
            origin: GuideOrigin::Local,
            placement,
            intrinsics: std::sync::OnceLock::new(),
        }
    }

    pub(crate) fn descriptor(&self) -> &std::sync::Arc<PreparedGuide> {
        &self.slot.descriptor
    }

    pub(crate) const fn placement(&self) -> GuidePlacement {
        self.placement
    }

    pub(crate) fn append_requirements(
        &self,
        requirements: &mut Vec<PreparedTextRequirement>,
        request: &TextRequestContext<'_, '_>,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> Result<()> {
        self.slot.descriptor.append_requirements(
            requirements,
            request,
            &self.slot.owner,
            Some(stage),
        )
    }

    fn routed(slot: GuideSlot, source_slot: Option<usize>) -> Self {
        let orientation = match slot.owner.leaf_role() {
            AddressRole::OutsideGuideTop | AddressRole::OutsideGuideBottom => {
                Orientation::Horizontal
            }
            _ => Orientation::Vertical,
        };
        Self::from_slot(slot, orientation, source_slot)
    }

    fn from_slot(slot: GuideSlot, orientation: Orientation, source_slot: Option<usize>) -> Self {
        Self {
            slot,
            origin: source_slot.map_or(GuideOrigin::Local, GuideOrigin::Plot),
            placement: GuidePlacement::Outside {
                horizontal: orientation == Orientation::Horizontal,
            },
            intrinsics: std::sync::OnceLock::new(),
        }
    }

    // First read is after the root font census. All assignments use the same theme.
    pub(crate) fn intrinsics(
        &self,
        request: &TextRequestContext<'_, '_>,
    ) -> Result<((f64, f64), f64)> {
        if let Some(value) = self.intrinsics.get() {
            return Ok(*value);
        }
        let value = Legend::panel_intrinsics(&self.slot, self.placement, request)?;
        Ok(*self.intrinsics.get_or_init(|| value))
    }

    pub(super) fn paint_role(&self) -> PaintRole {
        if self.slot.owner.leaf_role() == AddressRole::CanvasSharedLegend {
            PaintRole::SharedLegend
        } else {
            PaintRole::Legend
        }
    }

    pub(crate) fn select(
        &self,
        level_id: usize,
        anchor: usize,
        cell: PixelRect,
        request: &TextRequestContext<'_, '_>,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<FitOutcome<GuidePanelPlan>> {
        let legend = match self.measure(cell.width(), Some(cell.height()), request)? {
            FitOutcome::Measured(legend) => legend,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        let bounds = legend.box_at(cell.x0, cell.y1 - legend.allocation_height())?;
        let resolved = crate::decorations::plan::ResolvedLegend { legend, bounds };
        resolved.observe_feedback(round, resolved.legend.available_width())?;
        Ok(FitOutcome::Measured(GuidePanelPlan {
            anchor,
            role: self.paint_role(),
            layer: if level_id == 0 {
                format!("panel-{anchor}-legend")
            } else {
                format!("canvas-{level_id}-panel-{anchor}-legend")
            },
            draw: resolved.legend.select(bounds)?,
            descriptor: self.slot.descriptor.clone(),
        }))
    }

    pub(crate) fn select_rail(
        &self,
        cell: PixelRect,
        request: &TextRequestContext<'_, '_>,
        round: &mut crate::layout::kernel::FeedbackRound,
        layer: String,
    ) -> Result<FitOutcome<GuidePanelPlan>> {
        let legend = match self.measure(cell.width(), Some(cell.height()), request)? {
            FitOutcome::Measured(legend) => legend,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        let bounds = legend.box_at(cell.x0, cell.y1 - legend.allocation_height())?;
        let resolved = crate::decorations::plan::ResolvedLegend { legend, bounds };
        resolved.observe_feedback(round, resolved.legend.available_width())?;
        Ok(FitOutcome::Measured(GuidePanelPlan {
            anchor: 0,
            role: PaintRole::Legend,
            layer,
            draw: resolved.legend.select(bounds)?,
            descriptor: self.slot.descriptor.clone(),
        }))
    }

    pub(crate) fn measure(
        &self,
        width: f64,
        height: Option<f64>,
        request: &TextRequestContext<'_, '_>,
    ) -> Result<FitOutcome<Legend>> {
        Legend::measure_assigned(
            self.slot.descriptor.clone(),
            (width, height),
            self.placement,
            false,
            request,
            &mut false,
            &FitScope::new(&self.slot.owner, 0),
        )
    }
}
