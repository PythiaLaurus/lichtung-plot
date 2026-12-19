//! Independently prepared authored guide sources without a wrapper Canvas.

mod live;
use super::standalone::{self, StandaloneBase};
use crate::canvas::guide_panel::{GuidePanel, GuidePanelPlan};
use crate::decorations::legend::build::SharedLegendBuilds;
use crate::guides::{Legend, LegendSource, LegendSymbol};
use crate::layout::fit::FitOutcome;
use crate::layout::kernel::{plan_root_with_shared_builds, root_dimension};
use crate::layout::{
    ComponentAddress, FrozenRoot, LayoutReport, MeasuredLayout, PanelPath, PixelRect, RootRequest,
};
use crate::orchestrator::TextReplayPlan;
use crate::text::TextRequestContext;
use crate::theme::Theme;
use crate::{Error, Output, Result};
pub(crate) use live::LiveGuide;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum GuideRole {
    Group,
    Entry,
}

#[derive(Clone)]
pub(crate) enum Source {
    Legend(Legend),
    Symbol(LegendSymbol),
    Frozen(crate::decorations::legend::FrozenLegend),
}

struct PreparedGuide {
    panel: GuidePanel,
    base: StandaloneBase,
    picking: Option<std::sync::Arc<std::sync::Mutex<crate::elements::picking::PickCollector>>>,
}

fn plan_guide(
    source: Source,
    request: RootRequest,
    theme: Option<&Theme>,
    builds: &SharedLegendBuilds,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<FrozenRoot<TextReplayPlan>> {
    let (frozen, collector, _) = plan_root_with_shared_builds(
        request,
        false,
        picks.is_some(),
        builds.clone(),
        |stage| {
            let base = StandaloneBase::resolve(theme)?;
            let operation = stage.operation();
            let panel = {
                match source {
                    Source::Legend(legend) => match legend.source() {
                        LegendSource::Groups(groups) => GuidePanel::authored_detached(
                            ComponentAddress::root(),
                            groups,
                            &base.theme,
                            None,
                            &operation,
                        )?,
                        LegendSource::Shared => {
                            return Err(Error::Data(
                                "Legend::shared() requires a native Output base with an effective Canvas Shared legend"
                                    .into(),
                            ))
                        }
                        LegendSource::Panel(path) => {
                            return Err(Error::Data(
                                format!("Legend::from_panel({path:?}) requires a native Output base with an effective PerPlot legend")
                                    .into(),
                            ))
                        }
                    },
                    Source::Symbol(symbol) => GuidePanel::symbol(
                        ComponentAddress::root(),
                        &symbol,
                        &base.theme,
                        &operation,
                    )?,
                    Source::Frozen(legend) => GuidePanel::frozen(
                        ComponentAddress::root(),
                        legend.descriptor,
                        legend.placement,
                    ),
                }
            };
            let context = TextRequestContext::new(&base.theme, &base.text);
            let mut requirements = Vec::new();
            panel.append_requirements(&mut requirements, &context, stage)?;
            base.prepare_fonts(requirements, stage, "prepared guide census")?;
            Ok(PreparedGuide {
                panel,
                base,
                picking: operation.pick_collector,
            })
        },
        |prepared, assigned, round| {
            let context = TextRequestContext::new(&prepared.base.theme, &prepared.base.text);
            measure(&prepared.panel, &context, assigned, round, 0, 0)
        },
        |prepared, assigned, plan, stage| {
            standalone::capture_standalone(
                assigned,
                &prepared.base.text,
                stage,
                |root, (_, layout_height)| plan.report_node(root, layout_height),
                |backend| plan.paint(backend, &PanelPath::root(), prepared.picking.as_deref()),
            )
        },
    )?;
    standalone::validate_replay(&frozen, "prepared guide scene Null replay")?;
    if let (Some(target), Some(collector)) = (picks, collector) {
        *target = collector;
    }
    Ok(frozen)
}

pub(super) fn prepare(
    source: Source,
    constraint: Option<RootRequest>,
    theme: Option<&Theme>,
    builds: &SharedLegendBuilds,
    mut picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<Output> {
    let frozen = plan_guide(
        source,
        constraint.unwrap_or(RootRequest::Natural),
        theme,
        builds,
        picks.as_deref_mut(),
    )?;
    standalone::finish_output(&frozen, "prepared guide scene replay", picks)
}

pub(super) fn layout_report(source: &Source, theme: Option<&Theme>) -> Result<LayoutReport> {
    let frozen = plan_guide(
        source.clone(),
        RootRequest::Natural,
        theme,
        &SharedLegendBuilds::default(),
        None,
    )?;
    standalone::layout_report(&frozen, "guide")
}

fn measure(
    panel: &GuidePanel,
    context: &TextRequestContext<'_, '_>,
    assigned: RootRequest,
    round: &mut crate::layout::kernel::FeedbackRound,
    level: usize,
    index: usize,
) -> Result<MeasuredLayout<GuidePanelPlan>> {
    let intrinsics = panel.intrinsics(context)?;
    let (size, layout_width, layout_height) =
        standalone::measure_dimensions(assigned, intrinsics.1, |width| {
            match panel.measure(width, None, context)? {
                FitOutcome::Measured(legend) => {
                    Ok(f64::from(root_dimension(legend.allocation_height())?))
                }
                FitOutcome::Miss(failure) => Err(failure.into_error()),
            }
        })?;
    let cell = PixelRect::new(0., layout_width, 0., layout_height);
    let plan = match panel.select(level, index, cell, context, round)? {
        FitOutcome::Measured(plan) => plan,
        FitOutcome::Miss(failure) => return Err(failure.into_error()),
    };
    Ok(MeasuredLayout::new(size, plan))
}
