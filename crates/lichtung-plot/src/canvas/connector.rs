//! Layout-owned components paint in the owner frame after its panels, with
//! no allocation of their own and no contribution to scientific training.
use super::{
    canvas_scope_for_level, element_panel::LocalMount, Backend, Canvas, CanvasPlacementContext,
    CanvasScope, CapturedCanvasPlacement, FreePanelBackend, PaintRole, PixelRect, PlacementFrames,
    PlacementTask, Root, ScopedPlacementBase,
};
use crate::composition::Placement;
use crate::elements::OccurrenceIdentity;
use crate::layout::{AddressRole, RectRef};
use crate::render::backend::with_paint;
use crate::{Element, Error, Result};
use std::sync::Arc;

impl Canvas {
    /// Attach a connector to this layout. Endpoint paths are relative to this
    /// Canvas even when the Canvas is mounted several times.
    pub fn add_connector(mut self, link: Element) -> Result<Self> {
        self.validate_connector_targets(&link)?;
        let placements = Arc::make_mut(&mut self.connectors);
        crate::layout::fit::reserve_growth(placements, 1, "Canvas connectors")?;
        placements.push(Placement::install_connector(link)?);
        Ok(self)
    }

    pub(super) fn defer_connectors(
        &self,
        scope: CanvasScope<'_, '_>,
        content_box: PixelRect,
        context: &CanvasPlacementContext<'_>,
        backend: &mut dyn Backend,
    ) -> Result<()> {
        if self.connectors.is_empty() {
            return Ok(());
        }
        let mut clipped = FreePanelBackend::new(backend, content_box);
        let owner = scope.prefix_path();
        for order in 0..self.connectors.len() {
            crate::operation::check()?;
            let token = with_paint(&mut clipped, &owner, PaintRole::Annotation, None, |b| {
                b.defer_placement()
            })?;
            context.defer(PlacementTask::Connector(CapturedCanvasPlacement {
                level_id: scope.level_id(),
                order,
                ordinal: order,
                content_box,
                token,
            }))?;
        }
        Ok(())
    }
}

impl CapturedCanvasPlacement {
    pub(super) fn complete_connector(
        &self,
        root: &Root<'_>,
        context: &CanvasPlacementContext<'_>,
        frames: &PlacementFrames,
        backend: &mut dyn Backend,
    ) -> Result<()> {
        let scope = canvas_scope_for_level(root, self.level_id)?;
        let canvas = scope.canvas();
        let placement = &canvas.connectors[self.order];
        let path = scope.prefix_path();
        let report = context
            .report
            .ok_or_else(|| Error::Render("missing connector layout".into()))?;
        let base = ScopedPlacementBase {
            scope,
            report,
            prefix: &path,
            panels: context.panels,
            projections: context
                .projections
                .ok_or_else(|| Error::Render("missing connector projections".into()))?,
            fonts: context.fonts,
        };
        let resolve = |reference: &RectRef| base.resolve_rect(reference, frames);
        let owner = OccurrenceIdentity {
            root: scope.canvas_root_id().clone(),
            ancestors: scope.ancestors().clone(),
            placement: canvas.placements.root_id.clone(),
            declaring_panel: path.clone(),
        };
        let mount = LocalMount::plot(
            &owner,
            &path,
            format!("canvas-{}-connector-{}", self.level_id, self.order),
        );
        let address = scope.prefix_address().child(
            AddressRole::ComponentChild,
            u32::try_from(self.order)
                .map_err(|_| Error::Render("connector address overflow".into()))?,
        )?;
        placement
            .local_source()
            .expect("installed connector")
            .place(
                placement,
                mount,
                &address,
                scope.operation(),
                scope.theme(),
                resolve,
                &base,
                (
                    self.content_box.x0,
                    report.viewport().height() - self.content_box.y1,
                ),
                backend,
                self.token,
            )
            .map_err(|e| e.with_prefix(&format!("Canvas {path:?} connector {}", self.order)))?;
        Ok(())
    }
}

impl CanvasPlacementContext<'_> {
    // One registered producer supplies the declaration and style for the
    // common owner. It is never selected as either endpoint's projection.
    pub(crate) fn defer_plot_connectors(
        &self,
        root: &Root<'_>,
        id: &super::PlotOccurrenceId,
        frame: PixelRect,
        backend: &mut dyn Backend,
    ) -> Result<()> {
        let registered = root.plot(id)?;
        let owner = &registered.scope.occurrence.declaring_panel;
        let mut clipped = FreePanelBackend::new(backend, frame);
        for (index, item) in registered
            .source
            .floating_components_spec()
            .iter()
            .enumerate()
        {
            crate::operation::check()?;
            if item.placement.get_connector().is_none() {
                continue;
            }
            let token = with_paint(&mut clipped, owner, PaintRole::Annotation, None, |b| {
                b.defer_placement()
            })?;
            self.defer(PlacementTask::Float(super::CapturedFloat {
                connector_frame: Some(frame),
                id: id.clone(),
                owner: owner.clone(),
                index,
                token,
            }))?;
        }
        Ok(())
    }
}
