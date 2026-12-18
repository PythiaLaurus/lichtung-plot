//! A Placement owns a real local tree. Its viewport is known only after the
//! declaring host and all of its target suppliers have their final frames.
use super::{
    ElementPanelIntrinsics, ElementPanelPlan, ElementPanelSource, FitOutcome, FitScope, LocalMount,
    PixelRect, Rect, TextRequestContext,
};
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
    pub(in crate::canvas) fn place(
        &self,
        placement: &Placement,
        mount: LocalMount<'_>,
        address: &crate::layout::ComponentAddress,
        operation: &crate::font::canonical::OperationContext,
        theme: &crate::Theme,
        resolve: impl Fn(&RectRef) -> Result<Rect>,
        base: &dyn PlacementBase,
        origin: (f64, f64),
        backend: &mut dyn Backend,
        token: usize,
    ) -> Result<Rect> {
        crate::operation::checkpoint()?;
        super::check_component_stack()?;
        let target = placement.native_target(resolve, base, origin)?;
        let resolved;
        let source = if let Some(link) = target.resolved_connector() {
            resolved = ElementPanelSource {
                layer: super::local_element_layer(link.try_snapshot()?),
                mount: self.mount.clone(),
                index: super::LocalIndex::default(),
                viewport: None,
            };
            &resolved
        } else {
            self
        };
        let theme = theme.resolve()?;
        let mut prepared = prepare_local_element(source, &theme)?;
        // Owner ids go straight into the root's pick arena. Drawn entries
        // stay local until the viewport and inherited clip are both sealed.
        prepared
            .operation
            .pick_collector
            .clone_from(&operation.pick_collector);
        let request = TextRequestContext::new(&theme, &prepared.text);
        let owner = mount.scope.active_panel;
        let fit = FitScope::new(address, 0);
        crate::operation::phase(OperationPhase::Layout)?;
        let intrinsic = ElementPanelIntrinsics::prepare(source, &request, &prepared.operation)?;
        let (bounds, selected) = intrinsic.placement_plan(target.request(), &fit, &request)?;
        // This self-sized cell has no track constraint. Match the ceiling
        // used by select's fit check; the viewport keeps the precise bounds.
        let size = (
            super::required_length(bounds.width())?,
            super::required_length(bounds.height())?,
        );
        let empty = size.0 <= 0. || size.1 <= 0.;
        let plan = match ElementPanelPlan::select(
            0,
            source,
            &intrinsic,
            PixelRect::new(0., size.0, 0., size.1),
            size,
            mount,
            &request,
            &prepared.operation,
            &fit,
            address,
            selected,
            false,
            None,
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
        let (frame, viewport) = if empty || plan.ops.is_empty() {
            // Suppressed content has no paint batch. A measured box can
            // still be a target for later placements even with zero ink.
            backend.cancel_placement(token)?;
            let frame = if empty {
                target.empty_frame()?
            } else {
                target.view(bounds, size.1)?.frame
            };
            (frame, None)
        } else {
            let view = target.view(bounds, size.1)?;
            let viewport =
                backend.complete_view(token, view, verifier.as_ref(), &mut |backend| {
                    plan.paint(backend, owner)
                })?;
            (view.frame, Some(viewport))
        };
        let mut local = prepared
            .operation
            .drawn_collector
            .lock()
            .map_err(|_| Error::Render("local drawn collector lock poisoned".into()))?;
        operation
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
