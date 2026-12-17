//! A placement borrows the live routed slot after the owning level's
//! scientific preparation. Only its assignment depends on the winning report.
use super::super::placement::ResolvedTarget;
use super::super::{fitted_object_size, ink, Placement};
use super::{measure, GuidePanel, SharedLegendBuilds, StandaloneBase};
use crate::layout::{LayoutNode, PanelPath, Rect, RectRef, RootRequest};
use crate::text::TextRequestContext;
use crate::Result;

#[derive(Debug, Clone, Copy)]
pub(crate) struct GuideViewport {
    pub(crate) local: Rect,
    pub(crate) layout_height: f64,
    pub(crate) object: Rect,
    pub(crate) frame: Rect,
}

impl GuideViewport {
    pub(crate) fn scale(self) -> (f64, f64) {
        (
            self.object.width() / self.local.width(),
            self.object.height() / self.local.height(),
        )
    }

    pub(crate) fn page(self, rect: Rect) -> Result<Rect> {
        ink::map_rect(rect, self.local, self.object)
    }

    pub(crate) fn local_clip(self, clip: Rect) -> Result<Option<Rect>> {
        clip.intersection(self.frame)
            .and_then(|clip| clip.intersection(self.object))
            .map(|clip| ink::map_rect(clip, self.object, self.local))
            .transpose()
    }
}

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
    pub(crate) fn empty_guide_frame(
        &self,
        resolve: impl Fn(&RectRef) -> Result<Rect>,
        base: &dyn crate::elements::drawn::PlacementBase,
        raw_origin: (f64, f64),
    ) -> Result<Rect> {
        match self.resolve_target(&resolve, Some(base), raw_origin)? {
            ResolvedTarget::Box(frame) => Ok(frame),
            ResolvedTarget::At((x, y)) => {
                let [w, h] = self.requested.map(Option::unwrap_or_default);
                let (dx, dy) = self
                    .anchor
                    .unwrap_or_default()
                    .point(Rect::new(0., 0., w, h)?)?;
                Rect::new(x - dx, y - dy, w, h)
            }
        }
    }

    pub(crate) fn place_guide(
        &self,
        source: &LiveGuide<'_>,
        resolve: impl Fn(&RectRef) -> Result<Rect>,
        base: &dyn crate::elements::drawn::PlacementBase,
        raw_origin: (f64, f64),
        backend: &mut dyn crate::render::backend::Backend,
        token: usize,
    ) -> Result<(Rect, LayoutNode)> {
        let target = self.resolve_target(&resolve, Some(base), raw_origin)?;
        let request = match target {
            ResolvedTarget::Box(frame) if self.fit.is_none() => {
                RootRequest::size(frame.width(), frame.height())
            }
            ResolvedTarget::Box(_) => RootRequest::Natural,
            ResolvedTarget::At(_) => self.point_request().unwrap_or(RootRequest::Natural),
        };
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
                let local = Rect::new(0., 0., w, h)?;
                let (frame, object) = match target {
                    ResolvedTarget::At((x, y)) => {
                        let (dx, dy) = self.anchor.unwrap_or_default().point(local)?;
                        let frame = Rect::new(x - dx, y - dy, w, h)?;
                        (frame, frame)
                    }
                    ResolvedTarget::Box(frame) => {
                        let (ow, oh) = fitted_object_size(
                            (w, h),
                            w / h,
                            (frame.width(), frame.height()),
                            self.fit.unwrap_or(crate::composition::ObjectFit::Fill),
                        )?;
                        let (dx, dy) = self
                            .position
                            .unwrap_or_default()
                            .offset((frame.width() - ow, frame.height() - oh));
                        (
                            frame,
                            Rect::new(frame.left() + dx, frame.top() + dy, ow, oh)?,
                        )
                    }
                };
                let view = GuideViewport {
                    local,
                    layout_height: size.layout_dimensions()?.1,
                    object,
                    frame,
                };
                let mut node = plan.report_node(source.owner, view.layout_height)?;
                node.allocated = view.page(node.allocated)?;
                let verifier = crate::font::canonical::SealedTextVerifier::new(
                    base.text.prepared_font_environment()?,
                );
                backend.complete_guide(token, view, &verifier, &mut |backend| {
                    plan.paint(backend, source.owner, source.picking)
                })?;
                Ok((frame, node))
            },
        )?;
        Ok(plan.plan().clone())
    }
}
