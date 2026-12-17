//! Independently prepared PanelProse sources without a wrapper Canvas.

use super::standalone::{self, StandaloneBase};
use crate::canvas::{text_panel, PanelProse};
use crate::decorations::legend::build::SharedLegendBuilds;
use crate::layout::fit::{self, FitScope};
use crate::layout::kernel::{plan_root_with_shared_builds, root_dimension};
use crate::layout::{
    ComponentAddress, FrozenRoot, LayoutNode, LayoutReport, LayoutRole, MeasuredLayout, PaintRole,
    PanelPath, PixelRect, Rect, RectRef, RootRequest,
};
use crate::orchestrator::TextReplayPlan;
use crate::render::backend::with_paint;
use crate::text::TextRequestContext;
use crate::theme::Theme;
use crate::Result;

struct PreparedProse {
    source: PanelProse,
    base: StandaloneBase,
    intrinsics: text_panel::TextPanelIntrinsics,
}

fn plan_prose(
    source: PanelProse,
    request: RootRequest,
    theme: Option<&Theme>,
    builds: &SharedLegendBuilds,
    owner: Option<u32>,
) -> Result<FrozenRoot<TextReplayPlan>> {
    let (frozen, _, _) = plan_root_with_shared_builds(
        request,
        false,
        owner.is_some(),
        builds.clone(),
        |stage| {
            let base = StandaloneBase::resolve(theme)?;
            let context = TextRequestContext::new(&base.theme, &base.text);
            let mut requirements = Vec::new();
            source.as_ref().append_census_requirements(
                &context,
                &ComponentAddress::root(),
                0,
                &mut requirements,
                stage,
            )?;
            base.prepare_fonts(requirements, stage, "prepared prose census")?;
            let context = TextRequestContext::new(&base.theme, &base.text);
            let intrinsics = text_panel::TextPanelIntrinsics::prepare(source.as_ref(), &context)?;
            Ok(PreparedProse {
                source,
                base,
                intrinsics,
            })
        },
        |prepared, assigned, _round| {
            let (size, layout_width, layout_height) = standalone::measure_dimensions(
                assigned,
                prepared.intrinsics.preferred_width,
                |width| {
                    let context =
                        TextRequestContext::new(&prepared.base.theme, &prepared.base.text);
                    let natural =
                        text_panel::natural_height(prepared.source.as_ref(), width, &context)?;
                    Ok(f64::from(root_dimension(natural)?))
                },
            )?;
            let cell = PixelRect::new(0., layout_width, 0., layout_height);
            let context = TextRequestContext::new(&prepared.base.theme, &prepared.base.text);
            let plan = text_panel::standalone_measure(
                prepared.source.as_ref(),
                cell,
                &context,
                prepared.intrinsics,
                &FitScope::root(),
            )
            .map_err(fit::PlanError::into_error)?;
            let size = match assigned.exact_size() {
                Some(exact) => exact,
                None => size,
            };
            Ok(MeasuredLayout::new(size, plan))
        },
        |prepared, assigned, plan, stage| {
            standalone::capture_standalone(
                assigned,
                &prepared.base.text,
                stage,
                |root, (layout_width, layout_height)| {
                    Ok(LayoutNode::new(
                        root.clone(),
                        LayoutRole::TextPanel,
                        Rect::new(0., 0., layout_width, layout_height)?,
                        Some(RectRef::panel(root.clone())),
                    ))
                },
                |backend| {
                    with_paint(
                        backend,
                        &PanelPath::root(),
                        PaintRole::TextPanel,
                        None,
                        |backend| {
                            if let Some(id) = owner {
                                backend.begin_pick_owner(id);
                            }
                            let result = crate::canvas::draw_text_panel(&plan, backend);
                            if owner.is_some() {
                                backend.end_pick_owner();
                            }
                            result
                        },
                    )
                },
            )
        },
    )?;
    standalone::validate_replay(&frozen, "prepared prose scene Null replay")?;
    Ok(frozen)
}

pub(super) fn prepare(
    source: PanelProse,
    constraint: Option<RootRequest>,
    theme: Option<&Theme>,
    builds: &SharedLegendBuilds,
    mut picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<crate::Output> {
    let owner = picks
        .as_deref_mut()
        .map(crate::elements::picking::PickCollector::register_prose)
        .transpose()?;
    let frozen = plan_prose(
        source,
        constraint.unwrap_or(RootRequest::Natural),
        theme,
        builds,
        owner,
    )?;
    standalone::finish_output(&frozen, "prepared prose scene replay", picks)
}

pub(super) fn layout_report(source: &PanelProse, theme: Option<&Theme>) -> Result<LayoutReport> {
    let frozen = plan_prose(
        source.clone(),
        RootRequest::Natural,
        theme,
        &SharedLegendBuilds::default(),
        None,
    )?;
    standalone::layout_report(&frozen, "prose")
}
