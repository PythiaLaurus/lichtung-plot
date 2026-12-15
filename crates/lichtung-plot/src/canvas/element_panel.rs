//! Native grid placement for standalone local bare geometry elements.

use crate::coordinates::{DataClip, Transform2D};
use crate::data::InstanceId;
use crate::elements::drawn::compute_clipped_ink_bounds;
use crate::elements::AuthoredLayer;
use crate::font::canonical::OperationContext;
use crate::layout::fit::{FitOutcome, FitScope};
use crate::layout::kernel::{nearest_spatial_quanta, required_length, FeedbackRound, FitKind};
use crate::layout::{PaintRole, PanelPath, PixelRect, Rect};
use crate::orchestrator::elements_draw::{
    emit_local_authored_layer, emit_local_authored_layer_captured, replay_draw_ops, DrawOp,
};
use crate::render::backend::{with_layer, with_paint, Backend};
use crate::render::geometry::GeometrySnapshot;
use crate::text::TextRequestContext;
use crate::{Element, Result};

/// Fixed wide measure width shared by intrinsic preparation and final selection
/// so unwrapped standalone `Element::text` lays out identically regardless of
/// Canvas root width.
const LOCAL_MEASURE_SPAN: f64 = 16_384.0;

/// Validated standalone local geometry owned by a Canvas grid anchor.
#[derive(Clone)]
pub(crate) struct ElementPanelSource {
    pub(crate) layer: AuthoredLayer,
    viewport: Option<Rect>,
}

impl ElementPanelSource {
    pub(crate) fn new(el: Element) -> Result<Self> {
        el.visit_text(&mut crate::Text::validate_content)?;
        let viewport = el.viewport;
        let name = el.name.clone();
        let mut layer = AuthoredLayer::new(vec![el]);
        layer.name = name;
        layer.transform = Some(Transform2D::local());
        layer.clip = DataClip::Visible;
        Ok(Self { layer, viewport })
    }
}

/// Post-census natural logical viewport (or measured tight local ink) of one standalone element.
#[derive(Clone, Copy)]
pub(crate) struct ElementPanelIntrinsics {
    bounds: Option<Rect>,
    clip_to_viewport: bool,
}

impl ElementPanelIntrinsics {
    pub(crate) fn prepare(
        source: &ElementPanelSource,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
    ) -> Result<Self> {
        if !source.layer.visible {
            return Ok(Self {
                bounds: None,
                clip_to_viewport: false,
            });
        }
        if let Some(vp) = source.viewport {
            let bounds = (vp.width().is_finite()
                && vp.height().is_finite()
                && vp.width() > 0.0
                && vp.height() > 0.0)
                .then_some(vp);
            return Ok(Self {
                bounds,
                clip_to_viewport: true,
            });
        }
        let frame = crate::coordinates::space::FrameContext::local_only(
            LOCAL_MEASURE_SPAN,
            LOCAL_MEASURE_SPAN,
        );
        let clip = PixelRect::new(0.0, LOCAL_MEASURE_SPAN, 0.0, LOCAL_MEASURE_SPAN);
        let mut ops = Vec::new();
        emit_local_authored_layer(
            &source.layer,
            &frame,
            clip,
            request,
            &FitScope::root(),
            Some(operation),
            &mut ops,
        )?;
        let needs_fonts = ops
            .iter()
            .any(|op| matches!(op, DrawOp::Text { fonts: None, .. }));
        let bounds = if needs_fonts {
            request
                .text
                .prepared_font_environment()?
                .with_materialized_fonts(|fonts| {
                    compute_clipped_ink_bounds(&ops, &[], LOCAL_MEASURE_SPAN, Some(fonts))
                })?
        } else {
            compute_clipped_ink_bounds(&ops, &[], LOCAL_MEASURE_SPAN, None)?
        };
        Ok(Self {
            bounds,
            clip_to_viewport: false,
        })
    }

    pub(crate) fn size(self) -> Option<(f64, f64)> {
        self.bounds.map(|b| (b.width(), b.height()))
    }
}

pub(crate) struct ElementPanelPlan {
    pub(crate) anchor: usize,
    pub(super) layer: String,
    ops: Vec<DrawOp>,
}

impl ElementPanelPlan {
    #[expect(
        clippy::too_many_arguments,
        reason = "emits one allocated local element into DrawOps, DrawnRegistry, and PickCollector"
    )]
    pub(crate) fn select(
        anchor: usize,
        source: &ElementPanelSource,
        intrinsic: ElementPanelIntrinsics,
        cell: PixelRect,
        root_size: (f64, f64),
        root_id: &InstanceId,
        placement_id: &InstanceId,
        panel_path: &PanelPath,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
        scope: &FitScope,
        owner_address: &crate::layout::ComponentAddress,
        round: &mut FeedbackRound,
    ) -> Result<FitOutcome<Self>> {
        if let Ok(mut guard) = operation.drawn_collector.lock() {
            guard.reset_panel_authored(panel_path);
        }
        if let Some(pick_arc) = &operation.pick_collector {
            if let Ok(mut guard) = pick_arc.lock() {
                guard.reset_panel_authored(panel_path);
            }
        }
        round.observe_box(cell)?;
        let Some(bounds) = intrinsic.bounds else {
            return Ok(FitOutcome::Measured(Self {
                anchor,
                layer: format!("panel-{anchor}-element"),
                ops: Vec::new(),
            }));
        };
        let req_w = nearest_spatial_quanta(required_length(bounds.width())?)?;
        let req_h = nearest_spatial_quanta(required_length(bounds.height())?)?;
        let avail_w = nearest_spatial_quanta(cell.width())?;
        let avail_h = nearest_spatial_quanta(cell.height())?;
        if avail_w < req_w || avail_h < req_h {
            let owner_scope = FitScope::new(owner_address, scope.ordinal);
            return Ok(FitOutcome::Miss(owner_scope.failure(
                FitKind::TrackOrResidual,
                "Canvas local element does not fit its allocated cell",
            )));
        }
        let cell_left = cell.x0;
        let cell_top = root_size.1 - cell.y1;
        let frame =
            crate::coordinates::space::FrameContext::local_only(LOCAL_MEASURE_SPAN, root_size.1)
                .with_local_shift((cell_left - bounds.left(), cell_top - bounds.top()));
        let vp_clip = PixelRect::new(
            cell_left,
            cell_left + bounds.width(),
            root_size.1 - (cell_top + bounds.height()),
            root_size.1 - cell_top,
        );
        let mut ops = Vec::new();
        if intrinsic.clip_to_viewport {
            ops.push(DrawOp::BeginRectClip(vp_clip));
        }
        let capturing_picks = operation.pick_collector.is_some();
        emit_local_authored_layer_captured(
            &source.layer,
            &frame,
            vp_clip,
            root_size.1,
            request.theme,
            request,
            scope,
            Some(operation),
            Some((root_id, placement_id, panel_path, panel_path)),
            capturing_picks,
            &mut ops,
        )?;
        if intrinsic.clip_to_viewport {
            ops.push(DrawOp::EndClip);
        }
        let has_drawable = ops
            .iter()
            .any(|op| matches!(op, DrawOp::Path(_) | DrawOp::Image(_) | DrawOp::Text { .. }));
        if !has_drawable {
            ops.clear();
            if let Some(pick_arc) = &operation.pick_collector {
                if let Ok(mut guard) = pick_arc.lock() {
                    guard.reset_panel_authored(panel_path);
                }
            }
        }
        Ok(FitOutcome::Measured(Self {
            anchor,
            layer: format!("panel-{anchor}-element"),
            ops,
        }))
    }

    pub(crate) fn observe_geometry(&self, geometry: &mut GeometrySnapshot) -> Result<()> {
        for op in &self.ops {
            if let DrawOp::Text { placed, .. } = op {
                geometry.text(placed.placement, &placed.plan, None)?;
            }
        }
        Ok(())
    }

    pub(crate) fn paint(&self, backend: &mut dyn Backend, owner: &PanelPath) -> Result<()> {
        if self.ops.is_empty() {
            return Ok(());
        }
        with_paint(backend, owner, PaintRole::Annotation, None, |backend| {
            with_layer(backend, &self.layer, |backend| {
                replay_draw_ops(&self.ops, backend)
            })
        })
    }
}
