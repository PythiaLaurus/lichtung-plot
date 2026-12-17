//! A placement borrows the live routed slot after the owning level's
//! scientific preparation. Only its assignment depends on the winning report.
use super::super::Placement;
use super::{measure, GuidePanel, SharedLegendBuilds, StandaloneBase};
use crate::layout::{LayoutNode, PanelPath, Rect, RectRef, RootRequest};
use crate::text::TextRequestContext;
use crate::Result;

pub(crate) struct LiveGuide<'a> {
    pub(crate) panel: &'a GuidePanel,
    pub(crate) theme: &'a crate::theme::ResolvedTheme,
    pub(crate) builds: &'a SharedLegendBuilds,
    pub(crate) owner: &'a PanelPath,
    pub(crate) level: usize,
    pub(crate) index: usize,
    pub(crate) picking: Option<&'a std::sync::Mutex<crate::elements::picking::PickCollector>>,
}

impl Placement {
    pub(crate) fn place_guide(
        &self,
        source: &LiveGuide<'_>,
        resolve: impl Fn(&RectRef) -> Result<Rect>,
        base: &dyn crate::elements::drawn::PlacementBase,
        raw_origin: (f64, f64),
        backend: &mut dyn crate::render::backend::Backend,
        token: usize,
    ) -> Result<(Rect, LayoutNode)> {
        let target = self.native_target(resolve, base, raw_origin)?;
        let request = target.request().unwrap_or(RootRequest::Natural);
        // As for other responsive placements, this assignment happens after
        // the main font seal. Use the source's resolved appearance (including
        // role overrides), never the borrowed slot's parent theme.
        let (plan, _, _) = crate::layout::kernel::plan_root_with_shared_builds(
            request,
            false,
            false,
            source.builds.clone(),
            |stage| {
                let base = StandaloneBase {
                    theme: source.theme.clone(),
                    text: crate::text::TextService::default(),
                };
                let context = TextRequestContext::new(&base.theme, &base.text);
                let mut requirements = Vec::new();
                source
                    .panel
                    .append_requirements(&mut requirements, &context, stage)?;
                base.prepare_fonts(requirements, stage, "routed guide placement")?;
                Ok(base)
            },
            |base, assigned, round| {
                measure(
                    source.panel,
                    &TextRequestContext::new(&base.theme, &base.text),
                    assigned,
                    round,
                    source.level,
                    source.index,
                )
            },
            |base, size, plan, _| {
                let (w, h) = size.dimensions()?;
                let view = target.view(Rect::new(0., 0., w, h)?, size.layout_dimensions()?.1)?;
                let mut node = plan.report_node(source.owner, view.layout_height)?;
                node.allocated = view.page(node.allocated)?;
                let verifier = crate::font::canonical::SealedTextVerifier::new(
                    base.text.prepared_font_environment()?,
                );
                backend.complete_view(token, view, Some(&verifier), &mut |backend| {
                    plan.paint(backend, source.owner, source.picking)
                })?;
                Ok((view.frame, node))
            },
        )?;
        Ok(plan.plan().clone())
    }
}
