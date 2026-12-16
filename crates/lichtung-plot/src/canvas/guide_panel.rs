//! Grid placement for authored and routed guides, retaining the original guide owner.

use super::placement::Payload;
use super::{Canvas, CanvasAnchor, PreparedCanvasTopology, Root, RootSource};
use crate::coordinates::Orientation;
use crate::decorations::legend::discrete::{GuideSlot, PreparedGuide};
use crate::decorations::legend::{GuidePlacement, Legend, LegendDrawPlan};
use crate::guides::CanvasLegendPolicy;
use crate::layout::fit::{FitOutcome, FitScope};
use crate::layout::{
    AddressRole, LayoutNode, PaintRole, PanelPath, PixelRect, PreparedTextRequirement,
};
use crate::orchestrator::registration::PlotRegistration;
use crate::text::TextRequestContext;
use crate::{Error, Result};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Source {
    Shared,
    Plot(usize),
}

/// Canonical source anchor to destination. Resolve before invoking formatters;
/// install only after the source has contributed its original font census.
#[derive(Default)]
pub(crate) struct LegendRoutes(pub(super) BTreeMap<Source, usize>);

impl Canvas {
    pub(super) fn legend_routes(&self, prefix_path: &PanelPath) -> Result<LegendRoutes> {
        let mut routes = LegendRoutes::default();
        let location = |index: usize| {
            let local = self.placements.owner_label(index);
            if prefix_path.is_root() {
                local
            } else {
                let full = self.placements.owner_path_prefixed(prefix_path, index);
                format!("{local} at {full:?}")
            }
        };
        for destination in 0..self.placements.len() {
            crate::operation::check()?;
            let Some(Payload::Legend(legend)) = self.placements.payload(destination) else {
                continue;
            };
            let source = match (self.legend_policy, legend.source()) {
                (CanvasLegendPolicy::Shared, crate::guides::LegendSource::Shared) => Source::Shared,
                (CanvasLegendPolicy::PerPlot, crate::guides::LegendSource::Panel(path)) => {
                    let index = self
                        .legend_route_source(path)
                        .map_err(|error| match error {
                            Error::Data(d) => Error::Data(d.with_prefix(&format!(
                                "Legend::from_panel({path:?}) at {}",
                                location(destination)
                            ))),
                            other => other,
                        })?;
                    Source::Plot(index)
                }
                _ => continue,
            };
            if let Some(first) = routes.0.insert(source, destination) {
                let description = match source {
                    Source::Shared => "Canvas shared legend".to_owned(),
                    Source::Plot(index) => format!("legend of Plot {}", location(index)),
                };
                return Err(Error::Data(
                    format!(
                        "{description} claimed by both {} and {}",
                        location(first),
                        location(destination)
                    )
                    .into(),
                ));
            }
        }
        Ok(routes)
    }

    fn legend_route_source(&self, path: &PanelPath) -> Result<usize> {
        let Some(step) = path.steps().first() else {
            return Err(Error::Data(
                format!("no actual plot anchor at {path:?}").into(),
            ));
        };
        let index = self.placements.resolve_step(step)?;
        if self.placements.canvas(index).is_some() {
            return Err(Error::Data(
                "Legend::from_panel cannot route across nested Canvas levels".into(),
            ));
        }
        let plot = self
            .placements
            .plot(index)
            .ok_or_else(|| Error::Data(format!("no actual plot anchor at {path:?}").into()))?;
        plot.check_panel(&path.steps()[1..])?;
        Ok(index)
    }
}

impl LegendRoutes {
    pub(super) fn install(
        self,
        topology: &mut PreparedCanvasTopology,
        plots: &[PlotRegistration<'_>],
    ) -> Result<()> {
        for (&source, &destination) in &self.0 {
            crate::operation::check()?;
            let slot = match source {
                Source::Shared => topology.shared_guide.take(),
                Source::Plot(index) => {
                    let registered = super::plot_at(plots, &topology.slots, index)
                        .expect("resolved legend source");
                    registered.local_guide_slot()?
                }
            };
            if let Some(slot) = slot {
                if !matches!(
                    topology.slots[destination].as_ref(),
                    Some(CanvasAnchor::DormantLegend)
                ) {
                    return Err(Error::Render(
                        "Canvas legend route does not address a dormant legend panel".into(),
                    ));
                }
                let orientation = match slot.owner.leaf_role() {
                    AddressRole::OutsideGuideTop | AddressRole::OutsideGuideBottom => {
                        Orientation::Horizontal
                    }
                    _ => Orientation::Vertical,
                };
                let origin = match source {
                    Source::Plot(index) => Some(index),
                    Source::Shared => None,
                };
                let panel = GuidePanel::from_slot(slot, orientation, origin);
                topology.slots[destination] = Some(CanvasAnchor::Guide(Box::new(panel)));
            }
        }
        topology.legend_routes = self;
        Ok(())
    }
}

impl Root<'_> {
    pub(crate) fn legend_destinations(&self) -> Result<HashMap<PanelPath, PanelPath>> {
        let mut destinations = HashMap::new();
        let RootSource::Canvas(canvas) = self.source else {
            return Ok(destinations);
        };
        let plots = &self.plots;
        let mut visit = |prefix: &PanelPath,
                         canvas: &Canvas,
                         topology: &PreparedCanvasTopology|
         -> Result<()> {
            for (&source, &destination) in &topology.legend_routes.0 {
                crate::operation::check()?;
                if !matches!(topology.slots[destination], Some(CanvasAnchor::Guide(_))) {
                    continue;
                }
                // One owner plus the three actual subregions for a Marginal.
                destinations.try_reserve(4).map_err(|error| {
                    Error::Render(format!("guide route reservation: {error}").into())
                })?;
                let destination_path = canvas.placements.owner_path_prefixed(prefix, destination);
                let owner = match source {
                    Source::Shared => prefix.clone(),
                    Source::Plot(index) => {
                        let owner = canvas.placements.owner_path_prefixed(prefix, index);
                        if super::plot_at(plots, &topology.slots, index)
                            .expect("routed Plot")
                            .kind()
                            == crate::plots::PlotKind::Marginal
                        {
                            use crate::layout::MarginalRegion::{Joint, Right, Top};
                            for region in [Joint, Top, Right] {
                                destinations.insert(
                                    owner.clone().marginal(region),
                                    destination_path.clone(),
                                );
                            }
                        }
                        owner
                    }
                };
                destinations.insert(owner, destination_path);
            }
            Ok(())
        };
        visit(&PanelPath::root(), canvas, self.canvas_topology())?;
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
        self.draw.report_node(owner, root_height, false)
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
    pub(super) source: Option<usize>,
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

    fn from_slot(slot: GuideSlot, orientation: Orientation, source: Option<usize>) -> Self {
        Self {
            slot,
            source,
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
            role: if self.slot.owner.leaf_role() == AddressRole::CanvasSharedLegend {
                PaintRole::SharedLegend
            } else {
                PaintRole::Legend
            },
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
