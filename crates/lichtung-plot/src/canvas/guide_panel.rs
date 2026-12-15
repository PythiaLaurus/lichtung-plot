//! Grid placement for authored and routed guides, retaining the original guide owner.

use super::placement::Payload;
use super::{Canvas, CanvasAnchor, PreparedCanvasTopology, Root, RootSource};
use crate::coordinates::Orientation;
use crate::decorations::legend::discrete::scoped::GuideUse;
use crate::decorations::legend::discrete::{GuideSlot, PreparedGuide};
use crate::decorations::legend::{GuidePlacement, Legend, LegendDrawPlan};
use crate::guides::CanvasLegendPolicy;
use crate::layout::fit::{FitOutcome, FitScope};
use crate::layout::{AddressRole, PaintRole, PanelPath, PixelRect};
use crate::orchestrator::registration::PlotRegistration;
use crate::text::TextRequestContext;
use crate::{Error, Result};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Shared,
    Plot(usize),
}

/// Canonical source anchor to destination. Resolve before invoking formatters;
/// install only after the source has contributed its original font census.
#[derive(Default)]
pub(crate) struct LegendRoutes(BTreeMap<Source, usize>);

impl Canvas {
    pub(super) fn legend_routes(&self) -> Result<LegendRoutes> {
        let mut routes = LegendRoutes::default();
        let location = |index| {
            let slot = self.placements.slot(index).expect("declared legend anchor");
            let name = slot.name().map_or_else(String::new, |s| format!(" {s:?}"));
            format!("({}, {}){name}", slot.row(), slot.column())
        };
        for destination in 0..self.placements.len() {
            let Some(Payload::Legend(legend)) = self.placements.payload(destination) else {
                continue;
            };
            let source = match (self.legend_policy, legend.source()) {
                (CanvasLegendPolicy::Shared, crate::guides::LegendSource::Shared) => Source::Shared,
                (CanvasLegendPolicy::PerPlot, crate::guides::LegendSource::Panel(path)) => {
                    let index = self.panel_index(path).map_err(|error| match error {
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
}

impl LegendRoutes {
    pub(super) fn install(
        self,
        topology: &mut PreparedCanvasTopology,
        plots: &[PlotRegistration<'_>],
    ) -> Result<()> {
        for (&source, &destination) in &self.0 {
            let slot = match source {
                Source::Shared => topology.shared_guide.take(),
                Source::Plot(index) => {
                    let registered = super::plot_at(plots, &topology.slots, index)
                        .expect("resolved legend source");
                    registered.local_guide_slot()?
                }
            };
            if let Some(slot) = slot {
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
    // Preparation still used the Plot's own composition and numeric policy.
    // At layout time only the parent consumes a routed slot.
    pub(super) fn canvas_guide_use(&self, index: usize, plot: &PlotRegistration<'_>) -> GuideUse {
        let routes = &self.canvas_topology().legend_routes;
        match plot.policy.discrete_guide_use {
            GuideUse::Local if routes.0.contains_key(&Source::Plot(index)) => {
                GuideUse::SharedSuppressed
            }
            use_kind => use_kind,
        }
    }

    pub(crate) fn legend_destinations(&self) -> Result<HashMap<PanelPath, PanelPath>> {
        let mut destinations = HashMap::new();
        let RootSource::Canvas(canvas) = self.source else {
            return Ok(destinations);
        };
        let path = |index: usize| PanelPath::from((index / canvas.columns, index % canvas.columns));
        let topology = self.canvas_topology();
        for (&source, &destination) in &topology.legend_routes.0 {
            if !matches!(topology.slots[destination], Some(CanvasAnchor::Guide(_))) {
                continue;
            }
            // One owner plus the three actual subregions for a Marginal.
            destinations.try_reserve(4).map_err(|error| {
                Error::Render(format!("guide route reservation: {error}").into())
            })?;
            let owner = match source {
                Source::Shared => PanelPath::root(),
                Source::Plot(index) => {
                    let owner = path(index);
                    if self.canvas_plot(index).expect("routed Plot").kind()
                        == crate::plots::PlotKind::Marginal
                    {
                        use crate::layout::MarginalRegion::{Joint, Right, Top};
                        for region in [Joint, Top, Right] {
                            destinations.insert(owner.clone().marginal(region), path(destination));
                        }
                    }
                    owner
                }
            };
            destinations.insert(owner, path(destination));
        }
        Ok(destinations)
    }

    pub(super) fn guide_panel(
        &self,
        index: usize,
    ) -> Option<(&GuidePanel, TextRequestContext<'_, '_>)> {
        let CanvasAnchor::Guide(panel) = self.canvas_topology().slots[index].as_ref()? else {
            return None;
        };
        let theme = panel.source.map_or(&self.root_appearance, |source| {
            &self.canvas_plot(source).expect("routed Plot").appearance
        });
        Some((panel, TextRequestContext::new(theme, &self.text)))
    }
}

pub(super) struct GuidePanelPlan {
    pub(super) anchor: usize,
    pub(super) role: PaintRole,
    layer: String,
    pub(super) draw: LegendDrawPlan,
    descriptor: std::sync::Arc<PreparedGuide>,
}

impl GuidePanelPlan {
    pub(super) fn paint(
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
}

pub(crate) struct GuidePanel {
    pub(super) slot: GuideSlot,
    source: Option<usize>,
    placement: GuidePlacement,
    intrinsics: std::sync::OnceLock<((f64, f64), f64)>,
}

impl GuidePanel {
    pub(super) fn authored(
        index: usize,
        columns: usize,
        groups: &[crate::guides::LegendGroup],
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let owner = FitScope::root()
            .child(AddressRole::CanvasGrid, 0)?
            .child(AddressRole::CanvasCell, index)?
            .address;
        let slot = GuideSlot {
            descriptor: PreparedGuide::authored(
                groups,
                (index / columns, index % columns),
                theme,
                labels,
                operation,
            )?,
            owner,
        };
        Ok(Self::from_slot(slot, Orientation::Vertical, None))
    }

    pub(super) fn symbol(
        index: usize,
        symbol: &crate::guides::LegendSymbol,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let owner = FitScope::root()
            .child(AddressRole::CanvasGrid, 0)?
            .child(AddressRole::CanvasCell, index)?
            .address;
        let slot = GuideSlot {
            descriptor: PreparedGuide::authored_symbol(symbol, theme, operation)?,
            owner,
        };
        Ok(Self::from_slot(slot, Orientation::Vertical, None))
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
    pub(super) fn intrinsics(
        &self,
        request: &TextRequestContext<'_, '_>,
    ) -> Result<((f64, f64), f64)> {
        if let Some(value) = self.intrinsics.get() {
            return Ok(*value);
        }
        let value = Legend::panel_intrinsics(&self.slot, self.placement, request)?;
        Ok(*self.intrinsics.get_or_init(|| value))
    }

    pub(super) fn select(
        &self,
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
            layer: format!("panel-{anchor}-legend"),
            draw: resolved.legend.select(bounds)?,
            descriptor: self.slot.descriptor.clone(),
        }))
    }

    pub(super) fn measure(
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
