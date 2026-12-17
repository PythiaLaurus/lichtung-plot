//! Canvas placement for authored and routed guides, retaining the original guide owner.

mod floating;
pub(crate) use floating::{Claims, FloatingGuides};

use super::{Canvas, CanvasAnchor, PreparedCanvasTopology, Root, RootSource};
use crate::coordinates::Orientation;
use crate::decorations::legend::discrete::{GuideSlot, PreparedGuide};
use crate::decorations::legend::{GuidePlacement, Legend, LegendDrawPlan};
use crate::guides::CanvasLegendPolicy;
use crate::layout::fit::{FitOutcome, FitScope};
use crate::layout::PanelStep;
use crate::layout::{
    AddressRole, LayoutNode, PaintRole, PanelPath, PixelRect, PreparedTextRequirement,
};
use crate::orchestrator::registration::PlotRegistration;
use crate::text::TextRequestContext;
use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Source {
    Shared,
    Plot { level: usize, index: usize },
}

/// Canonical source anchors to destinations. Resolve before invoking formatters;
/// install only after the source has contributed its original font census.
#[derive(Default)]
pub(crate) struct LegendRoutes {
    pub(super) destinations: BTreeMap<Source, usize>,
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

fn resolve_source_path<'src>(
    nodes: &[super::CanvasNodeMeta<'src>],
    start_level: usize,
    path: &PanelPath,
    named_indices: &mut [Option<HashMap<&'src str, usize>>],
) -> Result<(usize, usize)> {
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
                let cached = &mut named_indices[current];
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
            plot.check_panel(&steps[step_index + 1..])?;
            if plot.has_facets() {
                return Err(Error::Data(
                    "a row-faceted Plot owns its guide inside the facet frame".into(),
                ));
            }
            return Ok((current, index));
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

pub(super) fn resolve_legend_routes(
    nodes: &[super::CanvasNodeMeta<'_>],
) -> Result<(Vec<LegendRoutes>, Claims)> {
    let mut named_indices = Vec::new();
    crate::data::source::reserve_source(&mut named_indices, nodes.len())?;
    named_indices.resize_with(nodes.len(), || None);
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
                    claims.collect(plot, Some((level, destination)), nodes, &mut named_indices)?;
                }
                continue;
            };
            let source = match (canvas.legend_policy, legend.source()) {
                (CanvasLegendPolicy::Shared, crate::guides::LegendSource::Shared) => Source::Shared,
                (CanvasLegendPolicy::PerPlot, crate::guides::LegendSource::Panel(path)) => {
                    let (source_level, index) =
                        resolve_source_path(nodes, level, path, &mut named_indices).map_err(
                            |error| match error {
                                Error::Data(d) => Error::Data(d.with_prefix(&format!(
                                    "Legend::from_panel({path:?}) at {}",
                                    panel_location(nodes, level, destination)
                                ))),
                                other => other,
                            },
                        )?;
                    Source::Plot {
                        level: source_level,
                        index,
                    }
                }
                _ => continue,
            };
            let owner = match source {
                Source::Shared => node.prefix_path.clone(),
                Source::Plot { level, index } => {
                    routes[level].claimed_plots.insert(index);
                    floating::panel_path(nodes, level, index)
                }
            };
            claims.claim(
                &owner,
                panel_location(nodes, level, destination),
                nodes,
                Some(source),
            )?;
            routes[level].destinations.insert(source, destination);
        }
    }
    Ok((routes, claims))
}

pub(super) fn install_legend_routes(
    routes: Vec<LegendRoutes>,
    topologies: &mut [PreparedCanvasTopology],
    plots: &[PlotRegistration<'_>],
    nodes: &[super::CanvasNodeMeta<'_>],
) -> Result<()> {
    let mut source_panels: BTreeMap<Source, (GuideSlot, usize)> = BTreeMap::new();
    for level_routes in &routes {
        for &source in level_routes.destinations.keys() {
            crate::operation::check()?;
            let Source::Plot {
                level: source_level,
                index: source_index,
            } = source
            else {
                continue;
            };
            if source_panels.contains_key(&source)
                || nodes[source_level].canvas.legend_policy == CanvasLegendPolicy::Shared
            {
                continue;
            }
            let Some(CanvasAnchor::Plot(id)) = topologies[source_level]
                .slots
                .get(source_index)
                .and_then(Option::as_ref)
            else {
                return Err(Error::Data(
                    format!("no actual plot anchor at {source:?}").into(),
                ));
            };
            let registered = plots.get(id.slot).ok_or_else(|| {
                Error::Render("Canvas legend source Plot has no prepared registration".into())
            })?;
            if let Some(slot) = registered.local_guide_slot()? {
                source_panels.insert(source, (slot, id.slot));
            }
        }
    }
    for (level, legend_routes) in routes.into_iter().enumerate() {
        crate::operation::check()?;
        let topology = &mut topologies[level];
        for (&source, &destination) in &legend_routes.destinations {
            crate::operation::check()?;
            let source_panel = match source {
                Source::Shared => topology.shared_guide.take().map(|slot| (slot, None)),
                Source::Plot { .. } => source_panels
                    .remove(&source)
                    .map(|(slot, source_slot)| (slot, Some(source_slot))),
            };
            let Some((slot, source_slot)) = source_panel else {
                continue;
            };
            if !matches!(
                topology.slots[destination].as_ref(),
                Some(CanvasAnchor::DormantLegend)
            ) {
                return Err(Error::Render(
                    "Canvas legend route does not address a dormant legend panel".into(),
                ));
            }
            let panel = GuidePanel::routed(slot, source_slot);
            topology.slots[destination] = Some(CanvasAnchor::Guide(Box::new(panel)));
        }
        topology.legend_routes = legend_routes;
    }
    Ok(())
}

impl Root<'_> {
    pub(crate) fn legend_destinations(&self) -> Result<HashMap<PanelPath, PanelPath>> {
        let mut destinations = HashMap::new();
        for (&(slot, _), guide) in &self.floating_guides {
            crate::operation::check()?;
            destinations
                .try_reserve(5)
                .map_err(|e| Error::Render(format!("floating guide text routes: {e}").into()))?;
            let host = &self.plots[slot];
            // Preserve the host's own guide address. Only an unambiguous
            // destination without a local legend gets a host shorthand.
            if guide.alias_host {
                destinations.insert(
                    host.scope.occurrence.declaring_panel.clone(),
                    guide.owner.clone(),
                );
            }
            guide.visit_sources(self, |path| {
                destinations.insert(path, guide.owner.clone());
                Ok(())
            })?;
        }
        let RootSource::Canvas(root_canvas) = self.source else {
            return Ok(destinations);
        };
        let source_owner = |level: usize, index: usize| -> Result<(PanelPath, bool)> {
            let (canvas, prefix) = if level == 0 {
                (root_canvas, None)
            } else {
                let level = self
                    .nested_canvases
                    .get(level - 1)
                    .ok_or_else(|| Error::Render("Canvas legend source level is missing".into()))?;
                (level.canvas, Some(&level.prefix_path))
            };
            let owner = match prefix {
                Some(prefix) => canvas.placements.owner_path_prefixed(prefix, index),
                None => canvas
                    .placements
                    .owner_path_prefixed(&PanelPath::root(), index),
            };
            let marginal = canvas
                .placements
                .plot(index)
                .is_some_and(|plot| plot.kind() == crate::plots::PlotKind::Marginal);
            Ok((owner, marginal))
        };
        let mut visit = |prefix: &PanelPath,
                         canvas: &Canvas,
                         topology: &PreparedCanvasTopology|
         -> Result<()> {
            for (&source, &destination) in &topology.legend_routes.destinations {
                crate::operation::check()?;
                if !matches!(topology.slots[destination], Some(CanvasAnchor::Guide(_))) {
                    continue;
                }
                // One owner plus the three actual subregions for a Marginal.
                destinations.try_reserve(4).map_err(|error| {
                    Error::Render(format!("guide route reservation: {error}").into())
                })?;
                let destination_path = canvas.placements.owner_path_prefixed(prefix, destination);
                let (owner, marginal) = match source {
                    Source::Shared => (prefix.clone(), false),
                    Source::Plot { level, index } => source_owner(level, index)?,
                };
                if marginal {
                    use crate::layout::MarginalRegion::{Joint, Right, Top};
                    for region in [Joint, Top, Right] {
                        destinations
                            .insert(owner.clone().marginal(region), destination_path.clone());
                    }
                }
                destinations.insert(owner, destination_path);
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

pub(crate) struct GuidePanel {
    pub(super) slot: GuideSlot,
    pub(super) source_slot: Option<usize>,
    placement: GuidePlacement,
    intrinsics: std::sync::OnceLock<((f64, f64), f64)>,
}

impl GuidePanel {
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
            source_slot: None,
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
            source_slot,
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
