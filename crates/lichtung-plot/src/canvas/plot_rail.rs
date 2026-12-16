//! Parent-owned outside rail measurements and plans for Plot components.

use std::sync::{Arc, OnceLock};

use crate::builder::description::{PlotDescription, PlotTextSource};
use crate::canvas::element_panel::{ElementPanelIntrinsics, ElementPanelPlan, ElementPanelSource};
use crate::canvas::text_panel::{self, TextPanelIntrinsics};
use crate::canvas::TextPanelPlan;
use crate::font::canonical::OperationContext;
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::kernel::{AddressRole, ComponentAddress, FeedbackRound, PreparedStage};
use crate::layout::{
    LayoutNode, LayoutRole, PaintRole, PanelPath, PixelRect, PreparedTextRequirement, Rect,
    RectRef, Requirements,
};
use crate::orchestrator::elements_draw::collect_local_authored_layer_text_requirements;
use crate::orchestrator::registration::PlotRegistration;
use crate::render::backend::Backend;
use crate::render::geometry::GeometrySnapshot;
use crate::text::TextRequestContext;
use crate::Error;

#[derive(Clone, Copy)]
pub(crate) struct TextRailState {
    intrinsics: TextPanelIntrinsics,
    requirements: Requirements,
}

pub(crate) enum PlotRailIntrinsic {
    Element {
        source: Arc<ElementPanelSource>,
        prepared: OnceLock<ElementPanelIntrinsics>,
    },
    Text {
        source: Arc<PlotTextSource>,
        prepared: OnceLock<TextRailState>,
    },
}

impl PlotRailIntrinsic {
    pub(crate) fn hard_and_preferred(&self) -> Option<((f64, f64), (f64, f64))> {
        match self {
            Self::Element { prepared, .. } => prepared
                .get()
                .expect("Plot rail intrinsics are finalized before layout")
                .hard_and_preferred(),
            Self::Text { prepared, .. } => {
                let requirements = prepared
                    .get()
                    .expect("Plot rail intrinsics are finalized before layout")
                    .requirements;
                Some((requirements.hard, requirements.preferred))
            }
        }
    }

    pub(crate) fn width_dependent(&self) -> bool {
        match self {
            Self::Element { prepared, .. } => prepared
                .get()
                .expect("Plot rail intrinsics are finalized before layout")
                .width_dependent(),
            Self::Text { .. } => true,
        }
    }

    pub(crate) fn natural_height(
        &self,
        width: f64,
        scope: &FitScope,
        request: &TextRequestContext<'_, '_>,
    ) -> crate::Result<FitOutcome<f64>> {
        match self {
            Self::Element { prepared, .. } => prepared
                .get()
                .expect("Plot rail intrinsics are finalized before layout")
                .natural_height(width, scope, request),
            Self::Text { source, .. } => {
                crate::operation::check()?;
                Ok(FitOutcome::Measured(text_panel::natural_height(
                    source.prose(),
                    width,
                    request,
                )?))
            }
        }
    }

    fn prepare(
        &self,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
    ) -> crate::Result<()> {
        match self {
            Self::Element { source, prepared } => {
                let intrinsic =
                    ElementPanelIntrinsics::prepare(source.as_ref(), request, operation)?;
                prepared
                    .set(intrinsic)
                    .map_err(|_| Error::Render("Plot rail intrinsics were already prepared".into()))
            }
            Self::Text { source, prepared } => {
                let intrinsics = TextPanelIntrinsics::prepare(source.prose(), request)?;
                let hard = intrinsics.minimum;
                let preferred_width = intrinsics.preferred_width.max(hard.0);
                let preferred_height =
                    text_panel::natural_height(source.prose(), preferred_width, request)?
                        .max(hard.1);
                let requirements =
                    Requirements::new(hard, (preferred_width, preferred_height), true)?;
                prepared
                    .set(TextRailState {
                        intrinsics,
                        requirements,
                    })
                    .map_err(|_| Error::Render("Plot rail intrinsics were already prepared".into()))
            }
        }
    }

    fn append_requirements(
        &self,
        request: &TextRequestContext<'_, '_>,
        address: &ComponentAddress,
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut PreparedStage<'_>,
    ) -> crate::Result<()> {
        match self {
            Self::Element { source, .. } => collect_local_authored_layer_text_requirements(
                &source.layer,
                request.theme,
                address,
                requirements,
                stage,
            ),
            Self::Text { source, .. } => {
                source
                    .prose()
                    .append_census_requirements(request, address, 0, requirements, stage)
            }
        }
    }
}

pub(crate) struct PreparedPlotRail {
    pub(crate) index: usize,
    pub(crate) side: crate::coordinates::AxisSide,
    pub(crate) gap: f64,
    pub(crate) intrinsic: PlotRailIntrinsic,
}

impl PreparedPlotRail {
    pub(crate) fn owner_panel(&self, plot_panel: &PanelPath) -> PanelPath {
        match self.intrinsic {
            PlotRailIntrinsic::Element { .. } => plot_panel.clone(),
            PlotRailIntrinsic::Text { .. } => plot_panel.clone().component_rail(self.index),
        }
    }
}

pub(crate) struct PlotRailSet {
    pub(crate) rails: Vec<PreparedPlotRail>,
    finalized: OnceLock<()>,
}

impl std::fmt::Debug for PlotRailSet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlotRailSet")
            .field("rails", &self.rails.len())
            .finish_non_exhaustive()
    }
}

impl PlotRailSet {
    pub(crate) fn prepare(
        plot: &PlotDescription,
        registered: &PlotRegistration<'_>,
        _operation: &OperationContext,
    ) -> crate::Result<Self> {
        let mut count = 0usize;
        for entry in plot.component_order_spec() {
            crate::operation::check()?;
            if matches!(
                entry,
                crate::builder::description::ComponentOrder::Element(_)
                    | crate::builder::description::ComponentOrder::Text(_)
            ) {
                count = count
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("Plot component rail count overflowed".into()))?;
            }
        }
        let mut rails = Vec::new();
        fit::reserve(&mut rails, count, "prepared Plot component rails")?;
        let mut index = 0usize;
        for entry in plot.component_order_spec() {
            crate::operation::check()?;
            match *entry {
                crate::builder::description::ComponentOrder::GridLines(_) => {}
                crate::builder::description::ComponentOrder::Element(position) => {
                    let component =
                        plot.element_components_spec()
                            .get(position)
                            .ok_or_else(|| {
                                Error::Render("Plot Element rail index is missing".into())
                            })?;
                    rails.push(PreparedPlotRail {
                        index,
                        side: component.side,
                        gap: component.gap,
                        intrinsic: PlotRailIntrinsic::Element {
                            source: Arc::clone(&component.source),
                            prepared: OnceLock::new(),
                        },
                    });
                    index = index.checked_add(1).ok_or_else(|| {
                        Error::Render("Plot component rail count overflowed".into())
                    })?;
                }
                crate::builder::description::ComponentOrder::Text(position) => {
                    let component = plot
                        .text_components_spec()
                        .get(position)
                        .ok_or_else(|| Error::Render("Plot text rail index is missing".into()))?;
                    rails.push(PreparedPlotRail {
                        index,
                        side: component.side,
                        gap: component.gap,
                        intrinsic: PlotRailIntrinsic::Text {
                            source: Arc::clone(&component.source),
                            prepared: OnceLock::new(),
                        },
                    });
                    index = index.checked_add(1).ok_or_else(|| {
                        Error::Render("Plot component rail count overflowed".into())
                    })?;
                }
            }
        }
        let _ = registered;
        Ok(Self {
            rails,
            finalized: OnceLock::new(),
        })
    }

    pub(crate) fn prepare_intrinsics(
        &self,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
    ) -> crate::Result<()> {
        if self.finalized.get().is_some() {
            return Ok(());
        }
        for rail in &self.rails {
            crate::operation::check()?;
            rail.intrinsic.prepare(request, operation)?;
        }
        self.finalized
            .set(())
            .map_err(|()| Error::Render("Plot rail intrinsics were already prepared".into()))
    }

    pub(crate) fn append_requirements(
        &self,
        request: &TextRequestContext<'_, '_>,
        rail_base: &ComponentAddress,
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut PreparedStage<'_>,
    ) -> crate::Result<()> {
        for rail in &self.rails {
            crate::operation::check()?;
            let address = rail_address(rail_base, rail.index)?;
            rail.intrinsic
                .append_requirements(request, &address, requirements, stage)?;
        }
        Ok(())
    }
}

pub(crate) fn rail_address(
    plot: &ComponentAddress,
    index: usize,
) -> crate::Result<ComponentAddress> {
    plot.child(
        AddressRole::ComponentRail,
        u32::try_from(index)
            .map_err(|_| Error::Render("component rail address overflowed".into()))?,
    )
}

pub(crate) enum PlotRailPlan {
    Element(ElementPanelPlan),
    Text(TextPanelPlan),
}

impl PlotRailPlan {
    pub(crate) fn observe_geometry(&self, geometry: &mut GeometrySnapshot) -> crate::Result<()> {
        match self {
            Self::Element(plan) => plan.observe_geometry(geometry),
            Self::Text(plan) => {
                for (block, placement) in plan.title.iter().chain([&plan.body]) {
                    geometry.text(*placement, block.plan(), None)?;
                }
                Ok(())
            }
        }
    }

    pub(crate) fn paint(
        &self,
        backend: &mut dyn Backend,
        owner: &PanelPath,
        _picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
    ) -> crate::Result<()> {
        match self {
            Self::Element(plan) => plan.paint(backend, owner),
            Self::Text(plan) => crate::render::backend::with_paint(
                backend,
                owner,
                PaintRole::TextPanel,
                None,
                |backend| crate::canvas::draw_text_panel(plan, backend),
            ),
        }
    }

    pub(crate) fn report_node(
        &self,
        owner: &PanelPath,
        track: PixelRect,
        root_height: f64,
    ) -> crate::Result<LayoutNode> {
        let mut node = LayoutNode::new(
            owner.clone(),
            LayoutRole::ComponentRail,
            Rect::from_panel(track, root_height)?,
            None,
        );
        node.measured = Some((track.width(), track.height()));
        match self {
            Self::Element(_) => {}
            Self::Text(plan) => {
                let mut child = LayoutNode::new(
                    owner.clone(),
                    LayoutRole::TextPanel,
                    Rect::from_panel(plan.cell, root_height)?,
                    Some(RectRef::panel(owner.clone())),
                );
                child.measured = Some((plan.cell.width(), plan.cell.height()));
                node.children.push(child);
            }
        }
        Ok(node)
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one rail selection carries the allocated track, actual owner ancestry and feedback round"
)]
pub(crate) fn select_plot_rail(
    rail: &PreparedPlotRail,
    cell: PixelRect,
    root_size: (f64, f64),
    root_id: &crate::data::InstanceId,
    ancestors: &crate::elements::AncestorChain,
    placement_id: &crate::data::InstanceId,
    panel_path: &PanelPath,
    declaring_panel: &PanelPath,
    layer: String,
    request: &TextRequestContext<'_, '_>,
    operation: &OperationContext,
    scope: &FitScope,
    owner_address: &ComponentAddress,
    round: &mut FeedbackRound,
    automatic_height: bool,
) -> crate::Result<FitOutcome<PlotRailPlan>> {
    crate::operation::check()?;
    match &rail.intrinsic {
        PlotRailIntrinsic::Element { source, prepared } => {
            let intrinsic = prepared
                .get()
                .expect("Plot rail intrinsics are finalized before layout");
            let plan = ElementPanelPlan::select_rail(
                source.as_ref(),
                intrinsic,
                cell,
                root_size,
                root_id,
                ancestors,
                placement_id,
                panel_path,
                declaring_panel,
                layer,
                request,
                operation,
                scope,
                owner_address,
                round,
                automatic_height,
            )?;
            Ok(match plan {
                FitOutcome::Measured(plan) => FitOutcome::Measured(PlotRailPlan::Element(plan)),
                FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
            })
        }
        PlotRailIntrinsic::Text { source, prepared } => {
            let state = prepared
                .get()
                .expect("Plot rail intrinsics are finalized before layout");
            let plan = match fit::outcome(TextPanelPlan::measure(
                source.prose(),
                0,
                cell,
                request,
                state.intrinsics,
                scope,
            ))? {
                FitOutcome::Measured(plan) => plan,
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            };
            let mut plan = plan;
            plan.layer = layer;
            round.observe_box(cell)?;
            let prose = source.prose();
            if let Some(title) = prose.title {
                round.observe_authored_text(title)?;
            }
            round.observe_authored_text(prose.body)?;
            if let Some((title, _)) = &plan.title {
                round.observe_text_block(title)?;
            }
            round.observe_text_block(&plan.body.0)?;
            Ok(FitOutcome::Measured(PlotRailPlan::Text(plan)))
        }
    }
}
