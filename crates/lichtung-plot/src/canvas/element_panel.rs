//! Native grid placement for standalone local bare geometry elements.

use std::{cell::RefCell, rc::Rc};

use crate::coordinates::{DataClip, Transform2D};
use crate::data::InstanceId;
use crate::elements::drawn::{clip_op_rect, compute_clipped_ink_bounds};
use crate::elements::{AuthoredLayer, Element, ElementKind};
use crate::font::canonical::OperationContext;
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::kernel::{nearest_spatial_quanta, required_length, FeedbackRound, FitKind};
use crate::layout::{
    ChildMeasureResult, ComponentIntrinsicContext, ComponentMeasureBackend,
    ComponentMeasureContext, ComponentOutcome, ComponentPlan, ConstraintKey, Constraints,
    InkExtent, LeafChildPlan, PaintRole, PanelPath, PixelRect, Rect, Requirements,
    SharedComponentLayout,
};
use crate::orchestrator::elements_draw::{
    emit_local_authored_layer, emit_local_authored_layer_captured, replay_draw_ops, DrawOp,
};
use crate::render::backend::{with_layer, with_paint, Backend};
use crate::render::geometry::GeometrySnapshot;
use crate::text::TextRequestContext;
use crate::{Error, Result};

const LOCAL_MEASURE_SPAN: f64 = 16_384.0;

/// Validated standalone local geometry owned by a Canvas grid anchor.
#[derive(Clone)]
pub(crate) struct ElementPanelSource {
    pub(crate) layer: AuthoredLayer,
    viewport: Option<Rect>,
}

fn validate_responsive_children(el: &Element) -> Result<()> {
    let ElementKind::Group { children } = &el.kind else {
        return Err(Error::Data(
            "responsive Element group layout is only valid on Element::group".into(),
        ));
    };
    for (index, child) in children.iter().enumerate() {
        if child.has_component_layout() {
            return Err(Error::Data(
                format!("nested responsive Element group layout at child {index} is not supported")
                    .into(),
            ));
        }
        match &child.kind {
            ElementKind::Text { .. } | ElementKind::PathText { .. } => {
                return Err(Error::Data(
                    format!(
                        "responsive Element group layout does not yet support text child {index}"
                    )
                    .into(),
                ));
            }
            ElementKind::Custom { .. }
            | ElementKind::Markers { .. }
            | ElementKind::PixelImage { .. } => {
                return Err(Error::Data(
                    format!(
                        "responsive Element group layout requires standalone local geometry child {index}"
                    )
                    .into(),
                ));
            }
            ElementKind::Group { .. } => validate_responsive_children(child)?,
            _ => {}
        }
        if child.has_component_layout_in_tree() {
            return Err(Error::Data(
                format!(
                    "nested responsive Element group layout below child {index} is not supported"
                )
                .into(),
            ));
        }
    }
    Ok(())
}

fn validate_component_declaration(el: &Element) -> Result<()> {
    if el.has_component_layout() {
        if !matches!(el.kind, ElementKind::Group { .. }) {
            return Err(Error::Data(
                "Element::layout is only valid on Element::group".into(),
            ));
        }
        validate_responsive_children(el)
    } else if el.has_component_layout_in_tree() {
        Err(Error::Data(
            "responsive Element group layout must be the root standalone local Element group"
                .into(),
        ))
    } else {
        Ok(())
    }
}

impl ElementPanelSource {
    pub(crate) fn new(el: Element) -> Result<Self> {
        el.visit_text(&mut crate::Text::validate_content)?;
        validate_component_declaration(&el)?;
        let viewport = el.viewport;
        let name = el.name.clone();
        let mut layer = AuthoredLayer::new(vec![el]);
        layer.name = name;
        layer.transform = Some(Transform2D::local());
        layer.clip = DataClip::Visible;
        Ok(Self { layer, viewport })
    }
}

fn ops_ink_bounds(
    ops: &[DrawOp],
    request: &TextRequestContext<'_, '_>,
    root_height: f64,
) -> Result<Option<Rect>> {
    let needs_fonts = ops
        .iter()
        .any(|op| matches!(op, DrawOp::Text { fonts: None, .. }));
    if needs_fonts {
        request
            .text
            .prepared_font_environment()?
            .with_materialized_fonts(|fonts| {
                compute_clipped_ink_bounds(ops, &[], root_height, Some(fonts))
            })
    } else {
        compute_clipped_ink_bounds(ops, &[], root_height, None)
    }
}

struct MeasuredChildIntrinsic {
    origin: (f64, f64),
    size: (f64, f64),
    ink: InkExtent,
    clips: Vec<Rect>,
}

fn valid_child_viewport(el: &Element) -> Option<Rect> {
    el.viewport.filter(|viewport| {
        viewport.left().is_finite()
            && viewport.top().is_finite()
            && viewport.width().is_finite()
            && viewport.height().is_finite()
            && viewport.width() > 0.0
            && viewport.height() > 0.0
    })
}

fn collect_child_clips(ops: &[DrawOp], origin: (f64, f64)) -> Result<Vec<Rect>> {
    let mut clips = Vec::new();
    for op in ops {
        if let Some(rect) = clip_op_rect(op, LOCAL_MEASURE_SPAN) {
            fit::reserve(&mut clips, 1, "component child clip bounds")?;
            clips.push(Rect::new(
                rect.left() - origin.0,
                rect.top() - origin.1,
                rect.width(),
                rect.height(),
            )?);
        }
    }
    Ok(clips)
}

fn measure_child_intrinsic(
    el: &Element,
    frame: &crate::coordinates::space::FrameContext<'_>,
    clip: PixelRect,
    request: &TextRequestContext<'_, '_>,
    operation: &OperationContext,
) -> Result<MeasuredChildIntrinsic> {
    let viewport = valid_child_viewport(el);
    let mut layer = AuthoredLayer::new(vec![el.clone()]);
    layer.transform = Some(Transform2D::local());
    layer.clip = DataClip::Visible;
    let mut ops = Vec::new();
    if let Some(viewport) = viewport {
        ops.push(DrawOp::BeginRectClip(PixelRect::new(
            viewport.left(),
            viewport.left() + viewport.width(),
            LOCAL_MEASURE_SPAN - (viewport.top() + viewport.height()),
            LOCAL_MEASURE_SPAN - viewport.top(),
        )));
    }
    emit_local_authored_layer(
        &layer,
        frame,
        clip,
        request,
        &FitScope::root(),
        Some(operation),
        &mut ops,
    )?;
    if viewport.is_some() {
        ops.push(DrawOp::EndClip);
    }
    let bounds = ops_ink_bounds(&ops, request, LOCAL_MEASURE_SPAN)?;
    if let Some(viewport) = viewport {
        let origin = (viewport.left(), viewport.top());
        let size = (viewport.width(), viewport.height());
        let ink = match bounds {
            Some(bounds) => InkExtent::Bounds(Rect::new(
                bounds.left() - origin.0,
                bounds.top() - origin.1,
                bounds.width(),
                bounds.height(),
            )?),
            None => InkExtent::Empty,
        };
        return Ok(MeasuredChildIntrinsic {
            origin,
            size,
            ink,
            clips: collect_child_clips(&ops, origin)?,
        });
    }
    let Some(bounds) = bounds else {
        return Ok(MeasuredChildIntrinsic {
            origin: (0.0, 0.0),
            size: (0.0, 0.0),
            ink: InkExtent::Empty,
            clips: Vec::new(),
        });
    };
    let origin = (bounds.left(), bounds.top());
    let size = (bounds.width(), bounds.height());
    Ok(MeasuredChildIntrinsic {
        origin,
        size,
        ink: InkExtent::Bounds(Rect::new(0.0, 0.0, size.0, size.1)?),
        clips: collect_child_clips(&ops, origin)?,
    })
}

struct ResponsiveChild {
    requirements: Requirements,
    origin: (f64, f64),
    size: (f64, f64),
    ink: InkExtent,
    clips: Vec<Rect>,
}

struct ComponentCacheEntry {
    constraints: ConstraintKey,
    outcome: ComponentOutcome,
}

pub(crate) struct ResponsivePanel {
    host_id: InstanceId,
    layout: SharedComponentLayout,
    requirements: Requirements,
    children: Vec<ResponsiveChild>,
    viewport: Option<Rect>,
    cache: RefCell<Vec<ComponentCacheEntry>>,
}

struct ResponsiveBackend<'a> {
    children: &'a [ResponsiveChild],
}

impl ComponentMeasureBackend for ResponsiveBackend<'_> {
    fn child_count(&self) -> usize {
        self.children.len()
    }

    fn child_requirements(&self, index: usize) -> Result<Requirements> {
        self.children
            .get(index)
            .map(|child| child.requirements)
            .ok_or_else(|| {
                Error::Data(
                    format!(
                        "component child index {index} is outside {} declared children",
                        self.children.len()
                    )
                    .into(),
                )
            })
    }

    fn measure_child(
        &mut self,
        index: usize,
        constraints: Constraints,
    ) -> Result<ChildMeasureResult> {
        let Some(child) = self.children.get(index) else {
            return Err(Error::Data(
                format!(
                    "component child index {index} is outside {} declared children",
                    self.children.len()
                )
                .into(),
            ));
        };
        let hard = child.requirements.hard;
        if let Some(bound) = constraints.max_width.filter(|bound| hard.0 > *bound) {
            return Ok(ChildMeasureResult::Miss {
                kind: FitKind::Constraint,
                message: format!(
                    "component child {index} requires hard width {} px but constraints allow at most {bound} px",
                    hard.0
                ),
            });
        }
        if let Some(bound) = constraints.max_height.filter(|bound| hard.1 > *bound) {
            return Ok(ChildMeasureResult::Miss {
                kind: FitKind::Constraint,
                message: format!(
                    "component child {index} requires hard height {} px but constraints allow at most {bound} px",
                    hard.1
                ),
            });
        }
        let size = (
            child.size.0.max(constraints.min_width),
            child.size.1.max(constraints.min_height),
        );
        let mut clips = Vec::new();
        fit::reserve(
            &mut clips,
            child.clips.len(),
            "component child planned clips",
        )?;
        clips.extend_from_slice(&child.clips);
        Ok(ChildMeasureResult::Measured(LeafChildPlan {
            size,
            origin: child.origin,
            ink: child.ink,
            baseline: None,
            clips,
        }))
    }
}

fn outcome_to_fit(outcome: &ComponentOutcome) -> FitOutcome<ComponentPlan> {
    match outcome {
        ComponentOutcome::Measured(plan) => FitOutcome::Measured(plan.clone()),
        ComponentOutcome::Miss(miss) => FitOutcome::Miss(miss.clone().into_failure()),
    }
}

impl ResponsivePanel {
    fn measure(
        &self,
        constraints: Constraints,
        scope: &FitScope,
    ) -> Result<FitOutcome<ComponentPlan>> {
        constraints.validate()?;
        let key = constraints.key();
        {
            let cache = self.cache.borrow();
            if let Some(entry) = cache.iter().find(|entry| entry.constraints == key) {
                return Ok(outcome_to_fit(&entry.outcome));
            }
        }
        let mut backend = ResponsiveBackend {
            children: &self.children,
        };
        let mut ctx = ComponentMeasureContext::new(
            self.host_id.clone(),
            constraints,
            scope.clone(),
            &mut backend,
        )?;
        let token = ctx.token().clone();
        let outcome = self.layout.layout().measure(&mut ctx, constraints)?;
        match &outcome {
            ComponentOutcome::Measured(plan) => {
                if !plan.is_finished_group() {
                    return Err(Error::Render(
                        "component layout returned a child plan without finishing the group".into(),
                    ));
                }
                if plan.token() != &token {
                    return Err(Error::Render(
                        "component layout returned a plan for another host or constraints".into(),
                    ));
                }
            }
            ComponentOutcome::Miss(miss) => {
                if miss.token() != &token {
                    return Err(Error::Render(
                        "component layout returned a fit miss for another host or constraints"
                            .into(),
                    ));
                }
            }
        }
        crate::operation::check()?;
        let mut cache = self.cache.borrow_mut();
        fit::reserve(&mut cache, 1, "component measure cache")?;
        cache.push(ComponentCacheEntry {
            constraints: key,
            outcome: outcome.clone(),
        });
        Ok(outcome_to_fit(&outcome))
    }
}

/// Post-census natural logical viewport or measured tight local ink of one standalone element.
#[derive(Clone)]
pub(crate) enum ElementPanelIntrinsics {
    Static {
        bounds: Option<Rect>,
        clip_to_viewport: bool,
    },
    Responsive(Rc<ResponsivePanel>),
}

fn prepare_responsive(
    source: &ElementPanelSource,
    root: &Element,
    request: &TextRequestContext<'_, '_>,
    operation: &OperationContext,
) -> Result<ElementPanelIntrinsics> {
    if !source.layer.visible
        || root.visible == Some(false)
        || root.opacity.is_some_and(|opacity| opacity <= 0.0)
    {
        return Ok(ElementPanelIntrinsics::Static {
            bounds: None,
            clip_to_viewport: false,
        });
    }
    let layout = root
        .component_layout_handle()
        .ok_or_else(|| Error::Render("responsive component group lost its layout handle".into()))?;
    let ElementKind::Group { children } = &root.kind else {
        return Err(Error::Data(
            "Element::layout is only valid on Element::group".into(),
        ));
    };
    let frame =
        crate::coordinates::space::FrameContext::local_only(LOCAL_MEASURE_SPAN, LOCAL_MEASURE_SPAN);
    let clip = PixelRect::new(0.0, LOCAL_MEASURE_SPAN, 0.0, LOCAL_MEASURE_SPAN);
    let mut child_requirements = Vec::new();
    let mut child_data = Vec::new();
    fit::reserve(
        &mut child_requirements,
        children.len(),
        "component child requirements",
    )?;
    fit::reserve(
        &mut child_data,
        children.len(),
        "component child intrinsics",
    )?;
    for child in children {
        crate::operation::check()?;
        let measured = measure_child_intrinsic(child, &frame, clip, request, operation)?;
        let requirements = Requirements::new(measured.size, measured.size, false)?;
        child_requirements.push(requirements);
        child_data.push(ResponsiveChild {
            requirements,
            origin: measured.origin,
            size: measured.size,
            ink: measured.ink,
            clips: measured.clips,
        });
    }
    let mut intrinsic_ctx = ComponentIntrinsicContext::new(&child_requirements);
    let mut requirements = layout.layout().intrinsic(&mut intrinsic_ctx)?;
    requirements.validate()?;
    let viewport = source.viewport.and_then(|viewport| {
        (viewport.width().is_finite()
            && viewport.height().is_finite()
            && viewport.width() > 0.0
            && viewport.height() > 0.0)
            .then_some(viewport)
    });
    if source.viewport.is_some() {
        let Some(viewport) = viewport else {
            return Ok(ElementPanelIntrinsics::Static {
                bounds: None,
                clip_to_viewport: true,
            });
        };
        requirements = Requirements::new(
            (viewport.width(), viewport.height()),
            (viewport.width(), viewport.height()),
            false,
        )?;
    }
    let host_id = InstanceId::new();
    Ok(ElementPanelIntrinsics::Responsive(Rc::new(
        ResponsivePanel {
            host_id,
            layout,
            requirements,
            children: child_data,
            viewport,
            cache: RefCell::new(Vec::new()),
        },
    )))
}

impl ElementPanelIntrinsics {
    pub(crate) fn prepare(
        source: &ElementPanelSource,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
    ) -> Result<Self> {
        let Some(root) = source.layer.elements.first() else {
            return Ok(Self::Static {
                bounds: None,
                clip_to_viewport: false,
            });
        };
        if root.has_component_layout() {
            return prepare_responsive(source, root, request, operation);
        }
        if !source.layer.visible {
            return Ok(Self::Static {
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
            return Ok(Self::Static {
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
        let bounds = ops_ink_bounds(&ops, request, LOCAL_MEASURE_SPAN)?;
        Ok(Self::Static {
            bounds,
            clip_to_viewport: false,
        })
    }

    pub(crate) fn hard_requirement(&self) -> Option<(f64, f64)> {
        match self {
            Self::Static { bounds, .. } => bounds.map(|bounds| (bounds.width(), bounds.height())),
            Self::Responsive(panel) => Some(panel.requirements.hard),
        }
    }

    pub(crate) fn width_requirements(&self) -> Option<((f64, f64), f64)> {
        match self {
            Self::Static { bounds, .. } => {
                bounds.map(|bounds| ((bounds.width(), bounds.height()), bounds.width()))
            }
            Self::Responsive(panel) => {
                Some((panel.requirements.hard, panel.requirements.preferred.0))
            }
        }
    }

    pub(crate) fn has_requirements(&self) -> bool {
        self.hard_requirement().is_some()
    }

    pub(crate) fn is_responsive(&self) -> bool {
        matches!(self, Self::Responsive(_))
    }

    pub(crate) fn natural_height(&self, width: f64, scope: &FitScope) -> Result<FitOutcome<f64>> {
        match self {
            Self::Static { bounds, .. } => {
                Ok(FitOutcome::Measured(bounds.map_or(0.0, Rect::height)))
            }
            Self::Responsive(panel) => {
                if !panel.requirements.width_dependent {
                    return Ok(FitOutcome::Measured(panel.requirements.preferred.1));
                }
                let constraints = Constraints::new(
                    0.0,
                    Some(panel.viewport.map_or(width, Rect::width)),
                    0.0,
                    panel.viewport.map(Rect::height),
                )?;
                match panel.measure(constraints, scope)? {
                    FitOutcome::Measured(plan) => Ok(FitOutcome::Measured(plan.size().1)),
                    FitOutcome::Miss(failure) => Ok(FitOutcome::Miss(failure)),
                }
            }
        }
    }

    pub(crate) fn measure_plan(
        &self,
        constraints: Constraints,
        scope: &FitScope,
    ) -> Result<FitOutcome<ComponentPlan>> {
        match self {
            Self::Responsive(panel) => panel.measure(constraints, scope),
            Self::Static { .. } => Err(Error::Render(
                "static local element panel has no responsive component plan".into(),
            )),
        }
    }

    fn static_bounds(&self) -> Option<(Option<Rect>, bool)> {
        match self {
            Self::Static {
                bounds,
                clip_to_viewport,
            } => Some((*bounds, *clip_to_viewport)),
            Self::Responsive(_) => None,
        }
    }
}

pub(crate) struct ElementPanelPlan {
    pub(crate) anchor: usize,
    ops: Vec<DrawOp>,
}

impl ElementPanelPlan {
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "emits one allocated local element into DrawOps, DrawnRegistry, and PickCollector through its fitted frame, clip and capture lifecycle"
    )]
    pub(crate) fn select(
        anchor: usize,
        source: &ElementPanelSource,
        intrinsic: &ElementPanelIntrinsics,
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
        automatic_height: bool,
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

        if let ElementPanelIntrinsics::Responsive(panel) = intrinsic {
            let cell_scope = FitScope::new(owner_address, scope.ordinal);
            let constraints = Constraints::new(
                0.0,
                Some(panel.viewport.map_or(cell.width(), Rect::width)),
                0.0,
                panel.viewport.map_or_else(
                    || (!automatic_height).then_some(cell.height()),
                    |viewport| Some(viewport.height()),
                ),
            )?;
            let plan = match panel.measure(constraints, &cell_scope)? {
                FitOutcome::Measured(plan) => plan,
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            };
            let (logical_origin, logical_size) = panel.viewport.map_or_else(
                || ((0.0, 0.0), plan.size()),
                |viewport| {
                    (
                        (viewport.left(), viewport.top()),
                        (viewport.width(), viewport.height()),
                    )
                },
            );
            let req_w = nearest_spatial_quanta(required_length(logical_size.0)?)?;
            let req_h = nearest_spatial_quanta(required_length(logical_size.1)?)?;
            let avail_w = nearest_spatial_quanta(cell.width())?;
            let avail_h = nearest_spatial_quanta(cell.height())?;
            if avail_w < req_w || avail_h < req_h {
                return Ok(FitOutcome::Miss(cell_scope.failure(
                    FitKind::TrackOrResidual,
                    "Canvas local element does not fit its allocated cell",
                )));
            }
            if matches!(plan.ink(), InkExtent::Empty) {
                return Ok(FitOutcome::Measured(Self {
                    anchor,
                    ops: Vec::new(),
                }));
            }
            let cell_left = cell.x0;
            let cell_top = root_size.1 - cell.y1;
            let frame = crate::coordinates::space::FrameContext::local_only(
                LOCAL_MEASURE_SPAN,
                root_size.1,
            )
            .with_local_shift((cell_left - logical_origin.0, cell_top - logical_origin.1))
            .with_component_plan(Some(&plan));
            let vp_clip = PixelRect::new(
                cell_left,
                cell_left + logical_size.0,
                root_size.1 - (cell_top + logical_size.1),
                root_size.1 - cell_top,
            );
            let mut ops = Vec::new();
            if panel.viewport.is_some() {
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
                &cell_scope,
                Some(operation),
                Some((root_id, placement_id, panel_path, panel_path)),
                capturing_picks,
                &mut ops,
            )?;
            if panel.viewport.is_some() {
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
            return Ok(FitOutcome::Measured(Self { anchor, ops }));
        }

        let Some((bounds_opt, clip_to_viewport)) = intrinsic.static_bounds() else {
            return Err(Error::Render(
                "local element panel intrinsic selection is inconsistent".into(),
            ));
        };
        let Some(bounds) = bounds_opt else {
            return Ok(FitOutcome::Measured(Self {
                anchor,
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
        if clip_to_viewport {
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
        if clip_to_viewport {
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
        Ok(FitOutcome::Measured(Self { anchor, ops }))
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
            with_layer(
                backend,
                &format!("panel-{}-element", self.anchor),
                |backend| replay_draw_ops(&self.ops, backend),
            )
        })
    }
}
