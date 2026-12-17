//! Parent-owned outside rail measurements and plans for Plot components.

mod axis;

use std::sync::{Arc, OnceLock};

use crate::builder::description::{PlotGuideDeclaration, PlotRuler, PlotTextSource};
use crate::canvas::element_panel::{ElementPanelIntrinsics, ElementPanelPlan, ElementPanelSource};
use crate::canvas::guide_panel::{GuidePanel, GuidePanelPlan};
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
use crate::orchestrator::root::BorrowedAxisTarget;
use crate::render::backend::Backend;
use crate::render::geometry::GeometrySnapshot;
use crate::text::TextRequestContext;
use crate::Error;

#[derive(Clone, Copy)]
pub(crate) struct TextRailState {
    intrinsics: TextPanelIntrinsics,
    requirements: Requirements,
}

#[derive(Clone, Copy)]
pub(crate) struct GuideRailState {
    hard: (f64, f64),
    preferred: (f64, f64),
}

pub(crate) enum PlotRailIntrinsic {
    Axis(Box<axis::AxisRail>),
    Element {
        source: Arc<ElementPanelSource>,
        prepared: OnceLock<ElementPanelIntrinsics>,
    },
    Text {
        source: Arc<PlotTextSource>,
        prepared: OnceLock<TextRailState>,
    },
    Guide {
        panel: GuidePanel,
        prepared: OnceLock<GuideRailState>,
    },
    Fixed {
        panel: crate::composition::FixedPanel,
        requirements: Option<((f64, f64), (f64, f64))>,
    },
}

impl PlotRailIntrinsic {
    pub(crate) fn hard_and_preferred(
        &self,
        round: Option<&FeedbackRound>,
    ) -> Option<((f64, f64), (f64, f64))> {
        match self {
            Self::Axis(axis) => Some(axis.dimensions(round)),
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
            Self::Guide { prepared, .. } => {
                let state = prepared
                    .get()
                    .expect("Plot rail intrinsics are finalized before layout");
                Some((state.hard, state.preferred))
            }
            Self::Fixed { requirements, .. } => *requirements,
        }
    }

    pub(crate) fn width_dependent(&self) -> bool {
        match self {
            Self::Element { prepared, .. } => prepared
                .get()
                .expect("Plot rail intrinsics are finalized before layout")
                .width_dependent(),
            Self::Text { .. } | Self::Guide { .. } => true,
            Self::Axis(_) | Self::Fixed { .. } => false,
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
            Self::Guide { panel, .. } => {
                crate::operation::check()?;
                Ok(match panel.measure(width, None, request)? {
                    FitOutcome::Measured(legend) => {
                        FitOutcome::Measured(legend.allocation_height())
                    }
                    FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
                })
            }
            Self::Axis(_) => unreachable!("axis rail dimensions come from measured gutters"),
            Self::Fixed { panel, .. } => {
                crate::operation::check()?;
                Ok(FitOutcome::Measured(if panel.is_empty() {
                    0.0
                } else {
                    panel.preferred_height(width)?
                }))
            }
        }
    }

    fn prepare(
        &self,
        plots: &[PlotRegistration<'_>],
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
    ) -> crate::Result<()> {
        crate::operation::check()?;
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
            Self::Axis(axis) => axis.prepare(plots, request, operation),
            Self::Fixed { .. } => Ok(()),
            Self::Guide { panel, prepared } => {
                let ((hard_width, hard_height), preferred_width) = panel.intrinsics(request)?;
                let preferred_width = preferred_width.max(hard_width);
                let preferred_height = match panel.measure(preferred_width, None, request)? {
                    FitOutcome::Measured(legend) => legend.allocation_height(),
                    FitOutcome::Miss(_) => hard_height,
                }
                .max(hard_height);
                prepared
                    .set(GuideRailState {
                        hard: (hard_width, hard_height),
                        preferred: (preferred_width, preferred_height),
                    })
                    .map_err(|_| Error::Render("Plot rail intrinsics were already prepared".into()))
            }
        }
    }

    fn append_requirements(
        &self,
        plots: &[PlotRegistration<'_>],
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
            Self::Axis(axis) => axis.census(plots, address, request, requirements, stage),
            Self::Guide { panel, .. } => panel.append_requirements(requirements, request, stage),
            Self::Fixed { .. } => Ok(()),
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
    pub(crate) fn external_target(&self, host: usize) -> Option<BorrowedAxisTarget> {
        match &self.intrinsic {
            PlotRailIntrinsic::Axis(axis) => {
                axis.target.filter(|target| target.source_slot != host)
            }
            _ => None,
        }
    }

    pub(crate) fn owner_panel(&self, plot_panel: &PanelPath) -> PanelPath {
        plot_panel.clone().component_rail(self.index)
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
    /// All rulers share one span. Different rulers can determine the two
    /// endpoint margins. Width is selected once; automatic height already
    /// adds its measured endpoint insets outside the preferred body height.
    pub(crate) fn preferred_axis_span(&self, horizontal: bool, mut margins: [f64; 2]) -> f64 {
        let mut span = 0_f64;
        for rail in &self.rails {
            if let PlotRailIntrinsic::Axis(axis) = &rail.intrinsic {
                if axis.source.visible && rail.side.is_horizontal() == horizontal {
                    let (preferred, ends) = axis.preferred_span();
                    span = span.max(preferred);
                    if horizontal {
                        margins[0] = margins[0].max(ends[0]);
                        margins[1] = margins[1].max(ends[1]);
                    }
                }
            }
        }
        span + margins[0] + margins[1]
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one declaration-order pass prepares Element, fixed, text and authored guide rails"
    )]
    pub(crate) fn prepare(
        sizing: crate::layout::RootRequest,
        registered: &PlotRegistration<'_>,
        plots: &[PlotRegistration<'_>],
        operation: &OperationContext,
    ) -> crate::Result<Self> {
        let plot = registered.source;
        let mut count = 0usize;
        for entry in plot.component_order_spec() {
            crate::operation::check()?;
            if matches!(
                entry,
                crate::builder::description::ComponentOrder::Element(_)
                    | crate::builder::description::ComponentOrder::Fixed(_)
                    | crate::builder::description::ComponentOrder::Text(_)
                    | crate::builder::description::ComponentOrder::Guide(_)
            ) {
                count = count
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("Plot component rail count overflowed".into()))?;
            }
        }
        let mut rails = Vec::new();
        fit::reserve(&mut rails, count, "prepared Plot component rails")?;
        let mut targets = registered
            .policy
            .rail_targets
            .iter()
            .copied()
            .map(|target| (target, &plots[target.source_slot]));
        let mut index = 0usize;
        for entry in plot.component_order_spec() {
            crate::operation::check()?;
            match *entry {
                crate::builder::description::ComponentOrder::GridLines(_)
                | crate::builder::description::ComponentOrder::Placement(_) => {}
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
                crate::builder::description::ComponentOrder::Fixed(position) => {
                    let component = plot
                        .fixed_components_spec()
                        .get(position)
                        .ok_or_else(|| Error::Render("Plot fixed rail index is missing".into()))?;
                    rails.push(prepare_fixed_rail(component, index)?);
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
                crate::builder::description::ComponentOrder::Guide(position) => {
                    let component = plot
                        .guide_components_spec()
                        .get(position)
                        .ok_or_else(|| Error::Render("Plot guide rail index is missing".into()))?;
                    let address = rail_address(&registered.scope.address, index)?;
                    let intrinsic = prepare_guide_rail(
                        &component.source,
                        address,
                        index,
                        registered,
                        operation,
                        sizing,
                        &mut targets,
                    )?;
                    rails.push(PreparedPlotRail {
                        index,
                        side: component.side,
                        gap: component.gap,
                        intrinsic,
                    });
                    index = index.checked_add(1).ok_or_else(|| {
                        Error::Render("Plot component rail count overflowed".into())
                    })?;
                }
            }
        }
        Ok(Self {
            rails,
            finalized: OnceLock::new(),
        })
    }

    pub(crate) fn prepare_intrinsics(
        &self,
        plots: &[PlotRegistration<'_>],
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
    ) -> crate::Result<()> {
        if self.finalized.get().is_some() {
            return Ok(());
        }
        for rail in &self.rails {
            crate::operation::check()?;
            rail.intrinsic.prepare(plots, request, operation)?;
        }
        self.finalized
            .set(())
            .map_err(|()| Error::Render("Plot rail intrinsics were already prepared".into()))
    }

    pub(crate) fn append_requirements(
        &self,
        plots: &[PlotRegistration<'_>],
        request: &TextRequestContext<'_, '_>,
        rail_base: &ComponentAddress,
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut PreparedStage<'_>,
    ) -> crate::Result<()> {
        for rail in &self.rails {
            crate::operation::check()?;
            let address = rail_address(rail_base, rail.index)?;
            rail.intrinsic
                .append_requirements(plots, request, &address, requirements, stage)?;
        }
        Ok(())
    }
}

fn prepare_fixed_rail(
    component: &crate::builder::description::PlotFixedComponent,
    index: usize,
) -> crate::Result<PreparedPlotRail> {
    crate::operation::check()?;
    let panel = component.source.prepare_panel()?;
    let requirements = if panel.is_empty() {
        None
    } else {
        let minimum = panel.minimum();
        let preferred_width = panel.preferred_width(true)?.max(minimum.0);
        let preferred_height = panel.preferred_height(preferred_width)?.max(minimum.1);
        Some((minimum, (preferred_width, preferred_height)))
    };
    Ok(PreparedPlotRail {
        index,
        side: component.side,
        gap: component.gap,
        intrinsic: PlotRailIntrinsic::Fixed {
            panel,
            requirements,
        },
    })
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

fn prepare_guide_rail<'a, 'src: 'a>(
    declaration: &PlotGuideDeclaration,
    owner: ComponentAddress,
    rail: usize,
    registered: &PlotRegistration<'_>,
    operation: &OperationContext,
    sizing: crate::layout::RootRequest,
    targets: &mut impl Iterator<Item = (BorrowedAxisTarget, &'a PlotRegistration<'src>)>,
) -> crate::Result<PlotRailIntrinsic> {
    let theme = &registered.appearance;
    let labels = Some(&registered.policy.labels);
    let panel = match declaration {
        PlotGuideDeclaration::Axis(PlotRuler { source, .. })
        | PlotGuideDeclaration::Ticks(PlotRuler { source, .. }) => {
            let target = if source.is_borrowed() {
                Some(
                    targets
                        .next()
                        .ok_or_else(|| Error::Render("missing borrowed Plot rail target".into()))?,
                )
            } else {
                None
            };
            return Ok(PlotRailIntrinsic::Axis(Box::new(axis::AxisRail::new(
                source, registered, rail, &owner, sizing, target,
            )?)));
        }
        PlotGuideDeclaration::Legend(legend) => match legend.source() {
            crate::guides::LegendSource::Groups(groups) => GuidePanel::authored_for_rail(
                owner,
                &registered.scope,
                rail,
                groups,
                theme,
                labels,
                operation,
            ),
            crate::guides::LegendSource::Shared | crate::guides::LegendSource::Panel(_) => Err(
                Error::Render("validated Plot guide rail lost its authored legend groups".into()),
            ),
        },
        PlotGuideDeclaration::Group(group) => GuidePanel::authored_for_rail(
            owner,
            &registered.scope,
            rail,
            std::slice::from_ref(group),
            theme,
            labels,
            operation,
        ),
        PlotGuideDeclaration::Entry(entry) => {
            GuidePanel::authored_entry(owner, entry, theme, operation)
        }
        PlotGuideDeclaration::Symbol(symbol) => GuidePanel::symbol(owner, symbol, theme, operation),
    }?;
    Ok(PlotRailIntrinsic::Guide {
        panel,
        prepared: OnceLock::new(),
    })
}

pub(crate) enum PlotRailPlan {
    Axis(Option<Box<crate::layout::panel::AxisPanelPlan>>),
    Element(ElementPanelPlan),
    Fixed(crate::composition::PlacedContent),
    Text(TextPanelPlan),
    Guide(GuidePanelPlan),
}

/// Resolve only the external rails of a measured child. A cached host may
/// be reused while a sibling changes its selection in this layout attempt.
pub(crate) fn select_borrowed<'a>(
    root: &crate::orchestrator::root::Root<'_>,
    host: &crate::decorations::plan::MeasuredPlotPlan,
    supplier: impl Fn(usize) -> Option<&'a crate::spec::PlotRenderResult>,
    round: &mut FeedbackRound,
    automatic_height: bool,
) -> crate::Result<FitOutcome<Box<[PlotRailPlan]>>> {
    if host.rails.is_empty() || root.plots[host.plot_id.slot].policy.rail_targets.is_empty() {
        return Ok(FitOutcome::Measured(Box::default()));
    }
    let mut plans = Vec::new();
    let registered = root.plot(&host.plot_id)?;
    let set = root
        .plot_intrinsic(&host.plot_id)?
        .rail_set()
        .expect("prepared Plot rails");
    for (rail, measured) in set.rails.iter().zip(&host.rails) {
        let Some(target) = rail.external_target(host.plot_id.slot) else {
            continue;
        };
        let PlotRailIntrinsic::Axis(axis) = &rail.intrinsic else {
            unreachable!()
        };
        crate::operation::check()?;
        let result = supplier(target.source_slot)
            .ok_or_else(|| Error::Render("borrowed Plot rail supplier was not measured".into()))?;
        let request =
            TextRequestContext::new(&root.plots[target.source_slot].appearance, &root.text);
        let address = rail_address(&registered.scope.address, rail.index)?;
        let outcome = axis.select(
            measured.track,
            host.result.layout.projection.panel_box(),
            &measured.owner,
            result,
            &request,
            &root.operation,
            &FitScope::new(&address, 0),
            round,
            automatic_height,
        )?;
        match outcome {
            FitOutcome::Measured(plan) => {
                fit::reserve_growth(&mut plans, 1, "borrowed Plot rails")?;
                plans.push(PlotRailPlan::Axis(plan));
            }
            FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
        }
    }
    Ok(FitOutcome::Measured(plans.into_boxed_slice()))
}

impl PlotRailPlan {
    pub(crate) fn observe_geometry(&self, geometry: &mut GeometrySnapshot) -> crate::Result<()> {
        match self {
            Self::Element(plan) => plan.observe_geometry(geometry),
            // AxisPanelPlan::requirements already observes the full geometry.
            Self::Axis(_) | Self::Fixed(_) => Ok(()),
            Self::Text(plan) => {
                for (block, placement) in plan.title.iter().chain([&plan.body]) {
                    geometry.text(*placement, block.plan(), None)?;
                }
                Ok(())
            }
            Self::Guide(plan) => plan.observe_geometry(geometry),
        }
    }

    pub(crate) fn paint(
        &self,
        backend: &mut dyn Backend,
        owner: &PanelPath,
        picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
    ) -> crate::Result<()> {
        match self {
            Self::Axis(None) => Ok(()),
            Self::Axis(Some(plan)) => crate::render::backend::with_paint(
                backend,
                owner,
                PaintRole::Axes,
                None,
                |backend| plan.draw_panel(backend, owner, picking),
            ),
            Self::Element(plan) => plan.paint(backend, owner),
            Self::Fixed(content) => {
                let role = if content.is_frozen() {
                    PaintRole::FrozenPanel
                } else {
                    PaintRole::ImagePanel
                };
                crate::render::backend::with_paint(backend, owner, role, None, |backend| {
                    backend.draw_fixed_content(content)
                })
            }
            Self::Text(plan) => crate::render::backend::with_paint(
                backend,
                owner,
                PaintRole::TextPanel,
                None,
                |backend| crate::canvas::draw_text_panel(plan, backend),
            ),
            Self::Guide(plan) => plan.paint(backend, owner, picking),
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
            match self {
                Self::Axis(_) | Self::Element(_) | Self::Text(_) => None,
                Self::Fixed(_) | Self::Guide(_) => Some(RectRef::panel(owner.clone())),
            },
        );
        node.measured = Some((track.width(), track.height()));
        match self {
            Self::Axis(plan) => node.children.push(LayoutNode::axis_panel(
                owner,
                Rect::from_panel(track, root_height)?,
                root_height,
                plan.as_deref(),
            )?),
            Self::Element(_) | Self::Fixed(_) => {}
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
            Self::Guide(plan) => {
                node.children.push(plan.report_node(owner, root_height)?);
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
    area: PixelRect,
    host: &crate::spec::PlotRenderResult,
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
        PlotRailIntrinsic::Axis(axis) => {
            let plan = axis.select(
                cell,
                area,
                &rail.owner_panel(panel_path),
                host,
                request,
                operation,
                scope,
                round,
                automatic_height,
            )?;
            Ok(match plan {
                FitOutcome::Measured(plan) => FitOutcome::Measured(PlotRailPlan::Axis(plan)),
                FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
            })
        }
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
        PlotRailIntrinsic::Fixed { panel, .. } => {
            crate::operation::check()?;
            let allocation = Rect::from_panel(cell, root_size.1)?;
            let content = panel.place(allocation).map_err(|error| {
                error.with_prefix(&format!("Plot component rail {}", rail.index))
            })?;
            round.observe_box(cell)?;
            Ok(FitOutcome::Measured(PlotRailPlan::Fixed(content)))
        }
        PlotRailIntrinsic::Guide { panel, prepared } => {
            prepared.get().ok_or_else(|| {
                Error::Render("Plot rail intrinsics are finalized before layout".into())
            })?;
            round.observe_box(cell)?;
            let plan = match panel.select_rail(cell, request, round, layer)? {
                FitOutcome::Measured(plan) => plan,
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            };
            Ok(FitOutcome::Measured(PlotRailPlan::Guide(plan)))
        }
    }
}
