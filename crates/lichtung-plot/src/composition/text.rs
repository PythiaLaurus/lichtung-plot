//! Independently prepared PanelProse sources without a wrapper Canvas.

use crate::canvas::{text_panel, PanelProse};
use crate::decorations::legend::build::SharedLegendBuilds;
use crate::layout::fit::{self, FitScope};
use crate::layout::kernel::root_dimension;
use crate::layout::{
    ComponentAddress, FrozenRoot, LayoutNode, LayoutReport, LayoutRole, MeasuredLayout, PaintRole,
    PanelPath, PixelRect, PreparedTextRequirement, Rect, RectRef, RootRequest, RootSize,
};
use crate::orchestrator::{capture_calls, validate_text_replay_plan, TextReplayPlan};
use crate::render::backend::with_paint;
use crate::scene::RenderedScene;
use crate::text::target::LayoutTexts;
use crate::text::{TextRequestContext, TextService};
use crate::theme::{ResolvedTheme, Theme};
use crate::{Color, Error, Output, Result};

struct PreparedProse {
    source: PanelProse,
    theme: ResolvedTheme,
    text: TextService,
    intrinsics: text_panel::TextPanelIntrinsics,
}

#[expect(
    clippy::too_many_lines,
    reason = "one prose lifecycle keeps census, sizing, measurement and capture together"
)]
fn plan_prose(
    source: PanelProse,
    request: RootRequest,
    theme: Option<&Theme>,
    builds: &SharedLegendBuilds,
) -> Result<FrozenRoot<TextReplayPlan>> {
    let theme = theme.cloned().unwrap_or_else(Theme::publication);
    let (frozen, _, _) = crate::layout::kernel::plan_root_with_shared_builds(
        request,
        false,
        false,
        builds.clone(),
        |stage| {
            let resolved = theme.resolve()?;
            let text = TextService::default();
            let context = TextRequestContext::new(&resolved, &text);
            let mut requirements = Vec::new();
            source.append_census_requirements(
                &context,
                &ComponentAddress::root(),
                0,
                &mut requirements,
                stage,
            )?;
            PreparedTextRequirement::append_preference_metrics(
                &mut requirements,
                &context,
                &ComponentAddress::root(),
                stage,
            )?;
            text.prepare_font_environment_from_requirements(
                requirements,
                stage,
                "prepared prose census",
            )?;
            let context = TextRequestContext::new(&resolved, &text);
            let intrinsics = text_panel::TextPanelIntrinsics::prepare(&source, &context)?;
            Ok(PreparedProse {
                source,
                theme: resolved,
                text,
                intrinsics,
            })
        },
        |prepared, assigned, _round| {
            let width = match assigned.exact_size() {
                Some(size) => size.dimensions()?.0,
                None => assigned.select_width(prepared.intrinsics.preferred_width)?,
            };
            let height = match assigned.exact_size() {
                Some(size) => size.dimensions()?.1,
                None => {
                    if let Some(height) = assigned.exact_height() {
                        height
                    } else {
                        let context = TextRequestContext::new(&prepared.theme, &prepared.text);
                        let natural =
                            text_panel::natural_height(&prepared.source, width, &context)?;
                        f64::from(root_dimension(natural)?)
                    }
                }
            };
            let size = match assigned.exact_size() {
                Some(size) => size,
                None => RootSize::new(width, height),
            };
            let (layout_width, layout_height) = size.layout_dimensions()?;
            let cell = PixelRect::new(0., layout_width, 0., layout_height);
            let context = TextRequestContext::new(&prepared.theme, &prepared.text);
            let plan = text_panel::standalone_measure(
                &prepared.source,
                cell,
                &context,
                prepared.intrinsics,
                &FitScope::root(),
            )
            .map_err(fit::PlanError::into_error)?;
            Ok(MeasuredLayout::new(size, plan))
        },
        |prepared, assigned, plan, stage| {
            let (width, height) = assigned.dimensions()?;
            let (layout_width, layout_height) = assigned.layout_dimensions()?;
            let viewport = Rect::new(0., 0., width, height)?;
            let mut root = LayoutNode::new(
                PanelPath::root(),
                LayoutRole::Viewport,
                viewport,
                Some(RectRef::viewport()),
            );
            root.children.push(LayoutNode::new(
                PanelPath::root(),
                LayoutRole::TextPanel,
                Rect::new(0., 0., layout_width, layout_height)?,
                Some(RectRef::panel(PanelPath::root())),
            ));
            let report = LayoutReport::new(viewport, root, Vec::new(), [0.; 4], Color::TRANSPARENT);
            let verifier = crate::font::canonical::SealedTextVerifier::new(
                prepared.text.prepared_font_environment()?,
            );
            capture_calls(
                assigned,
                &verifier,
                stage,
                Some((report, LayoutTexts::default())),
                |backend| {
                    with_paint(
                        backend,
                        &PanelPath::root(),
                        PaintRole::TextPanel,
                        None,
                        |backend| crate::canvas::draw_text_panel(&plan, backend),
                    )
                },
            )
        },
    )?;
    let (width, height) = frozen.size().layout_dimensions()?;
    validate_text_replay_plan(
        width,
        height,
        frozen.plan(),
        "prepared prose scene Null replay",
    )?;
    Ok(frozen)
}

pub(super) fn prepare(
    source: PanelProse,
    constraint: Option<RootRequest>,
    theme: Option<&Theme>,
    builds: &SharedLegendBuilds,
) -> Result<Output> {
    let frozen = plan_prose(
        source,
        constraint.unwrap_or(RootRequest::Natural),
        theme,
        builds,
    )?;
    let size = frozen.size();
    let plan = frozen.plan();
    let (width, height) = size.layout_dimensions()?;
    let mut backend = plan.take_svg_backend()?;
    plan.replay(width, height, &mut backend, "prepared prose scene replay")?;
    let report = plan
        .layout_report
        .clone()
        .ok_or_else(|| Error::Render("prepared prose scene lost its layout report".into()))?;
    let scene = RenderedScene::new(size, backend.into_output())?
        .with_layout_texts(plan.layout_texts.clone())
        .with_layout_report(report);
    Ok(Output::new(scene))
}

pub(super) fn layout_report(source: &PanelProse, theme: Option<&Theme>) -> Result<LayoutReport> {
    let frozen = plan_prose(
        source.clone(),
        RootRequest::Natural,
        theme,
        &SharedLegendBuilds::default(),
    )?;
    frozen
        .plan()
        .layout_report
        .clone()
        .ok_or_else(|| Error::Render("prepared prose scene lost its layout report".into()))
}
