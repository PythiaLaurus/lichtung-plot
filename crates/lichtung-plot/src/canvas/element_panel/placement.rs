//! A Placement owns a real local tree. Its viewport is known only after the
//! declaring Canvas and all of its target suppliers have their final frames.
use super::{
    ElementPanelIntrinsics, ElementPanelPlan, ElementPanelSource, FitOutcome, FitScope, PixelRect,
    Rect, TextRequestContext,
};
use crate::canvas::CanvasScope;
use crate::composition::Placement;
use crate::elements::drawn::PlacementBase;
use crate::errors::OperationPhase;
use crate::font::canonical::SealedTextVerifier;
use crate::layout::RectRef;
use crate::orchestrator::elements_draw::{
    prepare_local_element, standalone_responsive_constraints,
};
use crate::render::backend::Backend;
use crate::{Error, Result};

impl ElementPanelSource {
    #[expect(
        clippy::too_many_arguments,
        reason = "a deferred native placement binds its installed occurrence, target suppliers and reserved paint position"
    )]
    pub(crate) fn place(
        &self,
        placement: &Placement,
        scope: CanvasScope<'_, '_>,
        index: usize,
        theme: &crate::Theme,
        resolve: impl Fn(&RectRef) -> Result<Rect>,
        base: &dyn PlacementBase,
        origin: (f64, f64),
        backend: &mut dyn Backend,
        token: usize,
    ) -> Result<Rect> {
        let target = placement.native_target(resolve, base, origin)?;
        let theme = theme.resolve()?;
        let mut prepared = prepare_local_element(self, &theme)?;
        // Owner ids go straight into the root's pick arena. Drawn entries
        // stay local until the viewport and inherited clip are both sealed.
        prepared
            .operation
            .pick_collector
            .clone_from(&scope.operation().pick_collector);
        let request = TextRequestContext::new(&theme, &prepared.text);
        let owner = scope.owner_path(index);
        let address = scope.owner_container_address(index)?;
        let fit = FitScope::new(&address, 0);
        crate::operation::phase(OperationPhase::Layout)?;
        let intrinsic = ElementPanelIntrinsics::prepare(self, &request, &prepared.operation)?;
        let (bounds, selected) = intrinsic.placement_plan(target.request(), &fit, &request)?;
        let size = (bounds.width(), bounds.height());
        let empty = size.0 <= 0. || size.1 <= 0.;
        let plan = match ElementPanelPlan::select(
            index,
            self,
            &intrinsic,
            PixelRect::new(0., size.0, 0., size.1),
            size,
            scope,
            &owner,
            &request,
            &prepared.operation,
            &fit,
            &address,
            None,
            selected,
            false,
        )? {
            FitOutcome::Measured(plan) => plan,
            FitOutcome::Miss(failure) => return Err(failure.into_error()),
        };
        crate::operation::phase(OperationPhase::Freeze)?;
        prepared.operation.seal_fonts()?;
        let verifier = prepared
            .census
            .as_ref()
            .map(|_| {
                prepared
                    .text
                    .prepared_font_environment()
                    .map(SealedTextVerifier::new)
            })
            .transpose()?;
        let (frame, viewport) = if empty {
            backend.cancel_placement(token)?;
            (target.empty_frame()?, None)
        } else {
            let view = target.view(bounds, size.1)?;
            let viewport =
                backend.complete_view(token, view, verifier.as_ref(), &mut |backend| {
                    plan.paint(backend, &owner)
                })?;
            (view.frame, Some(viewport))
        };
        let mut local = prepared
            .operation
            .drawn_collector
            .lock()
            .map_err(|_| Error::Render("local drawn collector lock poisoned".into()))?;
        scope
            .operation()
            .drawn_collector
            .lock()
            .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?
            .append_local(&mut local, viewport)?;
        Ok(frame)
    }
}

impl ElementPanelIntrinsics {
    pub(crate) fn placement_plan(
        &self,
        constraint: Option<crate::layout::RootRequest>,
        fit: &FitScope,
        request: &TextRequestContext<'_, '_>,
    ) -> Result<(Rect, Option<crate::layout::ComponentPlan>)> {
        Ok(match self {
            ElementPanelIntrinsics::Responsive(_) => {
                let viewport = self.responsive_viewport();
                let constraints = standalone_responsive_constraints(constraint, viewport)?;
                let plan = match self.measure_plan(constraints, fit, request)? {
                    FitOutcome::Measured(plan) => plan,
                    FitOutcome::Miss(failure) => return Err(failure.into_error()),
                };
                let (w, h) = plan.size();
                (viewport.unwrap_or(Rect::new(0., 0., w, h)?), Some(plan))
            }
            ElementPanelIntrinsics::Static { bounds, .. } => {
                (bounds.unwrap_or(Rect::new(0., 0., 0., 0.)?), None)
            }
        })
    }
}
