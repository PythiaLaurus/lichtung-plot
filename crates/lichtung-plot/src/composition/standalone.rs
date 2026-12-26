//! Shared lifecycle pieces for independently prepared native content without
//! a wrapper Canvas. Each source keeps its own operation, font census, paint
//! batch and report; only this ordering is common.

use crate::layout::kernel::{FinalStage, FrozenRoot, PreparedStage};
use crate::layout::{
    ComponentAddress, LayoutNode, LayoutReport, LayoutRole, PanelPath, PreparedTextRequirement,
    Rect, RectRef, RootRequest, RootSize,
};
use crate::orchestrator::{capture_calls, validate_text_replay_plan, TextReplayPlan};
use crate::render::backend::Backend;
use crate::scene::RenderedScene;
use crate::text::target::LayoutTexts;
use crate::text::{TextRequestContext, TextService};
use crate::theme::{ResolvedTheme, Theme};
use crate::{Color, Error, Output, Result};

pub(crate) struct StandaloneBase {
    pub(crate) theme: ResolvedTheme,
    pub(crate) text: TextService,
}

impl StandaloneBase {
    pub(crate) fn resolve(theme: Option<&Theme>) -> Result<Self> {
        let theme = theme.cloned().unwrap_or_else(Theme::publication);
        Ok(Self {
            theme: theme.resolve()?,
            text: TextService::default(),
        })
    }

    pub(crate) fn prepare_fonts(
        &self,
        mut requirements: Vec<PreparedTextRequirement>,
        stage: &mut PreparedStage<'_>,
        label: &str,
    ) -> Result<()> {
        let context = TextRequestContext::new(&self.theme, &self.text);
        PreparedTextRequirement::append_preference_metrics(
            &mut requirements,
            &context,
            &ComponentAddress::root(),
            stage,
        )?;
        self.text
            .prepare_font_environment_from_requirements(requirements, stage, label)?;
        Ok(())
    }
}

pub(crate) fn measure_dimensions(
    assigned: RootRequest,
    preferred_width: f64,
    natural_height: impl FnOnce(f64) -> Result<f64>,
) -> Result<(RootSize, f64, f64)> {
    let exact = assigned.exact_size();
    let width = match exact {
        Some(size) => size.dimensions()?.0,
        None => assigned.select_width(preferred_width)?,
    };
    let height = match exact {
        Some(size) => size.dimensions()?.1,
        None => {
            if let Some(height) = assigned.exact_height() {
                height
            } else {
                natural_height(width)?
            }
        }
    };
    let size = match exact {
        Some(size) => size,
        None => RootSize::new(width, height),
    };
    let (layout_width, layout_height) = size.layout_dimensions()?;
    Ok((size, layout_width, layout_height))
}

pub(crate) fn capture_standalone(
    assigned: RootSize,
    text: &TextService,
    stage: &mut FinalStage<'_>,
    child: impl FnOnce(&PanelPath, (f64, f64)) -> Result<LayoutNode>,
    draw: impl FnOnce(&mut dyn Backend) -> Result<()>,
) -> Result<TextReplayPlan> {
    let (width, height) = assigned.dimensions()?;
    let layout_dimensions = assigned.layout_dimensions()?;
    let viewport = Rect::new(0., 0., width, height)?;
    let root_path = PanelPath::root();
    let mut root = LayoutNode::new(
        root_path.clone(),
        LayoutRole::Viewport,
        viewport,
        Some(RectRef::viewport()),
    );
    root.children.push(child(&root_path, layout_dimensions)?);
    let report = LayoutReport::new(viewport, root, Vec::new(), [0.; 4], Color::TRANSPARENT);
    let verifier =
        crate::font::canonical::SealedTextVerifier::new(text.prepared_font_environment()?);
    capture_calls(
        assigned,
        &verifier,
        stage,
        None,
        LayoutTexts::default(),
        None,
        |backend| {
            draw(backend)?;
            Ok(Some(report))
        },
    )
}

pub(crate) fn validate_replay(frozen: &FrozenRoot<TextReplayPlan>, label: &str) -> Result<()> {
    let (width, height) = frozen.size().layout_dimensions()?;
    validate_text_replay_plan(width, height, frozen.plan(), label)
}

pub(crate) fn finish_output(
    frozen: &FrozenRoot<TextReplayPlan>,
    replay_label: &str,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<Output> {
    let size = frozen.size();
    let plan = frozen.plan();
    let (width, height) = size.layout_dimensions()?;
    let mut backend = plan.take_svg_backend()?;
    plan.replay(width, height, &mut backend, replay_label)?;
    let report = plan
        .layout_report
        .clone()
        .ok_or_else(|| Error::Render("prepared standalone scene lost its layout report".into()))?;
    let scene = RenderedScene::planned(size, backend.into_output(), Some(plan))?
        .with_layout_texts(plan.layout_texts.clone())
        .with_layout_report(report);
    if let Some(picks) = picks {
        picks.set_scene(plan.replay_picks(
            width,
            height,
            scene.native_frozen_fonts(),
            crate::elements::picking::PlacedAxes::new(),
        )?);
    }
    Ok(Output::new(scene))
}

pub(crate) fn layout_report(
    frozen: &FrozenRoot<TextReplayPlan>,
    label: &str,
) -> Result<LayoutReport> {
    frozen.plan().layout_report.clone().ok_or_else(|| {
        Error::Render(format!("prepared {label} scene lost its layout report").into())
    })
}
