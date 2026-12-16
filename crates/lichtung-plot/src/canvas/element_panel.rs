//! Native grid placement for standalone local bare geometry elements.

use std::{cell::RefCell, rc::Rc};

use crate::coordinates::{DataClip, Transform2D};
use crate::data::InstanceId;
use crate::elements::drawn::{
    clip_op_rect, compute_clipped_ink_bounds, compute_clipped_text_logical_bounds,
};
use crate::elements::{AuthoredLayer, Element, ElementKind};
use crate::font::canonical::OperationContext;
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::kernel::{nearest_spatial_quanta, required_length, FeedbackRound, FitKind};
use crate::layout::{
    ChildMeasureResult, ComponentIntrinsicContext, ComponentMeasureBackend,
    ComponentMeasureContext, ComponentOutcome, ComponentPlan, ConstraintKey, Constraints,
    InkExtent, LeafChildPlan, LeafTextPlan, PaintRole, PanelPath, PixelRect, Rect, Requirements,
    ResolvedTextPlan, SharedComponentLayout,
};
use crate::orchestrator::elements_draw::{
    authored_text_alignment, emit_local_authored_layer, emit_local_authored_layer_captured,
    is_text_template, replay_draw_ops, DrawOp,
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

fn validate_responsive_children(el: &Element, allow_text: bool) -> Result<()> {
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
            ElementKind::Text { .. } if allow_text => {}
            ElementKind::Text { .. } => {
                return Err(Error::Data(
                    format!(
                        "responsive Element group layout does not yet support text child {index} inside a nested group"
                    )
                    .into(),
                ));
            }
            ElementKind::PathText { .. } => {
                return Err(Error::Data(
                    format!(
                        "responsive Element group layout does not yet support path text child {index}"
                    )
                    .into(),
                ));
            }
            ElementKind::Custom { .. }
            | ElementKind::Markers { .. }
            | ElementKind::PixelImage { .. } => {
                return Err(Error::Data(
                    format!(
                        "responsive Element group layout requires standalone local geometry or text child {index}"
                    )
                    .into(),
                ));
            }
            ElementKind::Group { .. } => validate_responsive_children(child, false)?,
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
        validate_responsive_children(el, true)
    } else if el.has_component_layout_in_tree() {
        Err(Error::Data(
            "responsive Element group layout must be the root standalone local Element group"
                .into(),
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn local_element_layer(el: Element) -> AuthoredLayer {
    let name = el.name.clone();
    let mut layer = AuthoredLayer::new(vec![el]);
    layer.name = name;
    layer.transform = Some(Transform2D::local());
    layer.clip = DataClip::Visible;
    layer
}

pub(crate) fn validate_plot_rail_element(el: &Element) -> Result<()> {
    el.visit_text(&mut crate::Text::validate_content)?;
    validate_component_declaration(el)?;
    validate_local_rail_kind(el, true)
}

fn validate_local_rail_kind(el: &Element, root: bool) -> Result<()> {
    match &el.kind {
        ElementKind::Text { .. } if root => {
            return Err(Error::Data(
                "bare Element::text cannot be attached as a Plot component rail; wrap text in Element::group".into(),
            ));
        }
        ElementKind::PathText { .. }
        | ElementKind::ImageAsset { .. }
        | ElementKind::PixelImage { .. }
        | ElementKind::Markers { .. }
        | ElementKind::Custom { .. }
        | ElementKind::Frozen { .. } => {
            return Err(Error::Data(
                "Plot component rails support only local group, text, and static geometry elements"
                    .into(),
            ));
        }
        ElementKind::Group { children } => {
            for child in children {
                validate_local_rail_kind(child, false)?;
            }
        }
        _ => {}
    }
    Ok(())
}

impl ElementPanelSource {
    pub(crate) fn new(el: Element) -> Result<Self> {
        el.visit_text(&mut crate::Text::validate_content)?;
        validate_component_declaration(&el)?;
        let viewport = el.viewport;
        let layer = local_element_layer(el);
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
    baseline: Option<f64>,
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
            baseline: None,
            clips: collect_child_clips(&ops, origin)?,
        });
    }
    let Some(bounds) = bounds else {
        return Ok(MeasuredChildIntrinsic {
            origin: (0.0, 0.0),
            size: (0.0, 0.0),
            ink: InkExtent::Empty,
            baseline: None,
            clips: Vec::new(),
        });
    };
    let origin = (bounds.left(), bounds.top());
    let size = (bounds.width(), bounds.height());
    Ok(MeasuredChildIntrinsic {
        origin,
        size,
        ink: InkExtent::Bounds(Rect::new(0.0, 0.0, size.0, size.1)?),
        baseline: None,
        clips: collect_child_clips(&ops, origin)?,
    })
}

fn measure_element_text_plan(
    el: &Element,
    text: &crate::Text,
    request: &TextRequestContext<'_, '_>,
    width: f64,
    max_height: Option<f64>,
    owner: &str,
) -> Result<FitOutcome<ResolvedTextPlan>> {
    let appearance = text
        .appearance(&request.typography.axes.tick_label)
        .require_single()?;
    let alignment = authored_text_alignment(el, appearance);
    let authored = request.authored(text, appearance)?;
    let (bound, display) = authored.bind(request);
    let scope = FitScope::root();
    let alignment = crate::layout::PhysicalTextAlignment::from(alignment);
    if let (Some(height), Some(_)) = (
        max_height,
        appearance
            .layout
            .filter(|layout| layout.get_fit().is_some()),
    ) {
        crate::layout::text::request::measure_height(
            &bound, display, appearance, width, height, alignment, owner, &scope,
        )
    } else {
        fit::text(&bound, display, appearance, width, alignment, owner, &scope)
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the first text baseline is a bounded layout quantum converted to CSS pixels"
)]
fn text_op_baseline(ops: &[DrawOp]) -> Result<Option<f64>> {
    for op in ops {
        if let DrawOp::Text { placed, .. } = op {
            let Some(first) = placed.plan.first_baseline_quanta else {
                continue;
            };
            let logical =
                crate::layout::text::placement::logical_bounds(placed.placement, &placed.plan)?;
            let top = LOCAL_MEASURE_SPAN - logical.y1;
            return Ok(Some(top + first as f64 / 1024.0));
        }
    }
    Ok(None)
}

fn measure_text_box(
    el: &Element,
    plan: &ResolvedTextPlan,
    request: &TextRequestContext<'_, '_>,
) -> Result<MeasuredChildIntrinsic> {
    let viewport = valid_child_viewport(el);
    let frame =
        crate::coordinates::space::FrameContext::local_only(LOCAL_MEASURE_SPAN, LOCAL_MEASURE_SPAN)
            .with_component_text(Some(plan));
    let clip = PixelRect::new(0.0, LOCAL_MEASURE_SPAN, 0.0, LOCAL_MEASURE_SPAN);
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
        &frame,
        clip,
        request,
        &FitScope::root(),
        None,
        &mut ops,
    )?;
    if viewport.is_some() {
        ops.push(DrawOp::EndClip);
    }
    let ink_bounds = ops_ink_bounds(&ops, request, LOCAL_MEASURE_SPAN)?;
    let logical_bounds = compute_clipped_text_logical_bounds(&ops, LOCAL_MEASURE_SPAN)?;
    let baseline = text_op_baseline(&ops)?;
    if let Some(viewport) = viewport {
        let origin = (viewport.left(), viewport.top());
        let size = (viewport.width(), viewport.height());
        let ink = match ink_bounds {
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
            baseline: baseline.map(|value| value - origin.1),
            clips: collect_child_clips(&ops, origin)?,
        });
    }
    let Some(bounds) = logical_bounds else {
        return Ok(MeasuredChildIntrinsic {
            origin: (0.0, 0.0),
            size: (0.0, 0.0),
            ink: InkExtent::Empty,
            baseline: None,
            clips: Vec::new(),
        });
    };
    let origin = (bounds.left(), bounds.top());
    let size = (bounds.width(), bounds.height());
    let ink = match ink_bounds {
        Some(ink) => InkExtent::Bounds(Rect::new(
            ink.left() - origin.0,
            ink.top() - origin.1,
            ink.width(),
            ink.height(),
        )?),
        None => InkExtent::Empty,
    };
    Ok(MeasuredChildIntrinsic {
        origin,
        size,
        ink,
        baseline: baseline.map(|value| value - origin.1),
        clips: collect_child_clips(&ops, origin)?,
    })
}

fn prepare_text_child_intrinsic(
    el: &Element,
    text: &crate::Text,
    request: &TextRequestContext<'_, '_>,
) -> Result<(ResponsiveTextChild, MeasuredChildIntrinsic, Requirements)> {
    let appearance = text
        .appearance(&request.typography.axes.tick_label)
        .require_single()?;
    let (hard_width, natural_width) =
        fit::authored_widths(request, text, appearance, "responsive component child text")?;
    let intrinsic_width = natural_width.max(hard_width);
    let plan = match measure_element_text_plan(
        el,
        text,
        request,
        intrinsic_width,
        None,
        "responsive component child text",
    )? {
        FitOutcome::Measured(plan) => plan,
        FitOutcome::Miss(failure) => return Err(failure.into_error()),
    };
    let (plan_width, plan_height) = plan.occupied_size();
    let measure_width = intrinsic_width.max(plan_width);
    let measured = measure_text_box(el, &plan, request)?;
    let viewport = valid_child_viewport(el).is_some();
    let wraps = appearance
        .layout
        .and_then(crate::text::TextLayout::get_wrapping)
        != Some(crate::text::TextWrapping::NoSoftWrap);
    let (hard, preferred, width_dependent) = if viewport {
        (measured.size, measured.size, false)
    } else {
        let preferred = (measured.size.0.max(hard_width), measured.size.1);
        let hard = (hard_width.min(preferred.0), plan_height.min(preferred.1));
        (
            hard,
            preferred,
            wraps && preferred.0 > hard_width && preferred.1 > 0.0,
        )
    };
    let requirements = Requirements::new(hard, preferred, width_dependent)?;
    Ok((
        ResponsiveTextChild {
            element: el.clone(),
            measure_width,
            intrinsic_plan: plan.without_analysis(),
        },
        measured,
        requirements,
    ))
}

struct ResponsiveTextChild {
    element: Element,
    measure_width: f64,
    intrinsic_plan: ResolvedTextPlan,
}

struct ResponsiveChild {
    requirements: Requirements,
    origin: (f64, f64),
    size: (f64, f64),
    ink: InkExtent,
    baseline: Option<f64>,
    clips: Vec<Rect>,
    text: Option<Box<ResponsiveTextChild>>,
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

struct ResponsiveBackend<'a, 'r, 'v, 'src> {
    children: &'a [ResponsiveChild],
    request: &'r TextRequestContext<'v, 'src>,
}

fn measure_text_child(
    child: &ResponsiveChild,
    text_child: &ResponsiveTextChild,
    index: usize,
    constraints: Constraints,
    request: &TextRequestContext<'_, '_>,
) -> Result<ChildMeasureResult> {
    let ElementKind::Text { text } = &text_child.element.kind else {
        return Err(Error::Render(
            "responsive text child lost its text declaration".into(),
        ));
    };
    let appearance = text.appearance(&request.typography.axes.tick_label);
    let fit_capable = appearance
        .layout
        .and_then(crate::text::TextLayout::get_fit)
        .is_some();
    let viewport = valid_child_viewport(&text_child.element).is_some();
    let width_constrained = !viewport
        && constraints
            .max_width
            .is_some_and(|bound| bound < text_child.measure_width);
    let height_fit = !viewport && constraints.max_height.is_some() && fit_capable;
    let (plan, measured) = if width_constrained || height_fit {
        let width = constraints
            .max_width
            .map_or(text_child.measure_width, |bound| {
                bound.min(text_child.measure_width)
            });
        let owner = format!("responsive component child {index}");
        let plan = match measure_element_text_plan(
            &text_child.element,
            text,
            request,
            width,
            constraints.max_height,
            &owner,
        )? {
            FitOutcome::Measured(plan) => plan,
            FitOutcome::Miss(failure) => {
                return Ok(ChildMeasureResult::Miss {
                    kind: failure.reason.kind,
                    message: failure.message,
                });
            }
        };
        let measured = measure_text_box(&text_child.element, &plan, request)?;
        (plan, measured)
    } else {
        (
            text_child.intrinsic_plan.clone(),
            MeasuredChildIntrinsic {
                origin: child.origin,
                size: child.size,
                ink: child.ink,
                baseline: child.baseline,
                clips: child.clips.clone(),
            },
        )
    };
    if let Some(bound) = constraints
        .max_width
        .filter(|bound| measured.size.0 > *bound)
    {
        return Ok(ChildMeasureResult::Miss {
            kind: FitKind::Constraint,
            message: format!(
                "component child {index} text width {} px exceeds constraints {bound} px",
                measured.size.0
            ),
        });
    }
    if let Some(bound) = constraints
        .max_height
        .filter(|bound| measured.size.1 > *bound)
    {
        return Ok(ChildMeasureResult::Miss {
            kind: FitKind::Constraint,
            message: format!(
                "component child {index} text height {} px exceeds constraints {bound} px",
                measured.size.1
            ),
        });
    }
    let size = (
        measured.size.0.max(constraints.min_width),
        measured.size.1.max(constraints.min_height),
    );
    let mut clips = Vec::new();
    fit::reserve(
        &mut clips,
        measured.clips.len(),
        "component child planned clips",
    )?;
    clips.extend_from_slice(&measured.clips);
    Ok(ChildMeasureResult::Measured(LeafChildPlan {
        size,
        origin: measured.origin,
        ink: measured.ink,
        baseline: measured.baseline,
        clips,
        text: Some(LeafTextPlan {
            plan: plan.without_analysis(),
        }),
    }))
}

impl ComponentMeasureBackend for ResponsiveBackend<'_, '_, '_, '_> {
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
        if let Some(text_child) = child.text.as_deref() {
            return measure_text_child(child, text_child, index, constraints, self.request);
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
            baseline: child.baseline,
            clips,
            text: None,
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
        request: &TextRequestContext<'_, '_>,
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
            request,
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
        text_plan: Option<ResolvedTextPlan>,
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
            text_plan: None,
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
        let (measured, text, requirements) = if let ElementKind::Text { text } = &child.kind {
            let appearance = text.appearance(&request.typography.axes.tick_label);
            if child.visible != Some(false) && !appearance.hidden() && !is_text_template(text) {
                let (text, measured, requirements) =
                    prepare_text_child_intrinsic(child, text, request)?;
                (measured, Some(Box::new(text)), requirements)
            } else {
                let measured = measure_child_intrinsic(child, &frame, clip, request, operation)?;
                let requirements = Requirements::new(measured.size, measured.size, false)?;
                (measured, None, requirements)
            }
        } else {
            let measured = measure_child_intrinsic(child, &frame, clip, request, operation)?;
            let requirements = Requirements::new(measured.size, measured.size, false)?;
            (measured, None, requirements)
        };
        child_requirements.push(requirements);
        child_data.push(ResponsiveChild {
            requirements,
            origin: measured.origin,
            size: measured.size,
            ink: measured.ink,
            baseline: measured.baseline,
            clips: measured.clips,
            text,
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
                text_plan: None,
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

fn prepare_static_text(
    source: &ElementPanelSource,
    root: &Element,
    text: &crate::Text,
    request: &TextRequestContext<'_, '_>,
) -> Result<ElementPanelIntrinsics> {
    if source.viewport.is_some_and(|viewport| {
        !(viewport.left().is_finite()
            && viewport.top().is_finite()
            && viewport.width().is_finite()
            && viewport.height().is_finite()
            && viewport.width() > 0.0
            && viewport.height() > 0.0)
    }) {
        return Ok(ElementPanelIntrinsics::Static {
            bounds: None,
            clip_to_viewport: true,
            text_plan: None,
        });
    }
    let appearance = text
        .appearance(&request.typography.axes.tick_label)
        .require_single()?;
    let (hard_width, natural_width) =
        fit::authored_widths(request, text, appearance, "standalone local element text")?;
    let width = natural_width.max(hard_width);
    let plan = match measure_element_text_plan(
        root,
        text,
        request,
        width,
        None,
        "standalone local element text",
    )? {
        FitOutcome::Measured(plan) => plan,
        FitOutcome::Miss(failure) => return Err(failure.into_error()),
    };
    let metrics = measure_text_box(root, &plan, request)?;
    let (bounds, clip_to_viewport) = if let Some(viewport) = source.viewport {
        (Some(viewport), true)
    } else if metrics.size.0 > 0.0 && metrics.size.1 > 0.0 {
        (
            Some(Rect::new(
                metrics.origin.0,
                metrics.origin.1,
                metrics.size.0,
                metrics.size.1,
            )?),
            false,
        )
    } else {
        (None, false)
    };
    Ok(ElementPanelIntrinsics::Static {
        bounds,
        clip_to_viewport,
        text_plan: Some(plan.without_analysis()),
    })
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
                text_plan: None,
            });
        };
        if root.has_component_layout() {
            return prepare_responsive(source, root, request, operation);
        }
        if let ElementKind::Text { text } = &root.kind {
            let appearance = text.appearance(&request.typography.axes.tick_label);
            if source.layer.visible
                && root.visible != Some(false)
                && !appearance.hidden()
                && !is_text_template(text)
            {
                return prepare_static_text(source, root, text, request);
            }
        }
        if !source.layer.visible {
            return Ok(Self::Static {
                bounds: None,
                clip_to_viewport: false,
                text_plan: None,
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
                text_plan: None,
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
            text_plan: None,
        })
    }

    pub(crate) fn hard_requirement(&self) -> Option<(f64, f64)> {
        match self {
            Self::Static { bounds, .. } => bounds.map(|bounds| (bounds.width(), bounds.height())),
            Self::Responsive(panel) => Some(panel.requirements.hard),
        }
    }

    pub(crate) fn hard_and_preferred(&self) -> Option<((f64, f64), (f64, f64))> {
        match self {
            Self::Static { bounds, .. } => bounds.map(|bounds| {
                let size = (bounds.width(), bounds.height());
                (size, size)
            }),
            Self::Responsive(panel) => {
                Some((panel.requirements.hard, panel.requirements.preferred))
            }
        }
    }

    pub(crate) fn width_dependent(&self) -> bool {
        matches!(self, Self::Responsive(panel) if panel.requirements.width_dependent)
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

    pub(crate) fn natural_height(
        &self,
        width: f64,
        scope: &FitScope,
        request: &TextRequestContext<'_, '_>,
    ) -> Result<FitOutcome<f64>> {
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
                match panel.measure(constraints, scope, request)? {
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
        request: &TextRequestContext<'_, '_>,
    ) -> Result<FitOutcome<ComponentPlan>> {
        match self {
            Self::Responsive(panel) => panel.measure(constraints, scope, request),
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
                ..
            } => Some((*bounds, *clip_to_viewport)),
            Self::Responsive(_) => None,
        }
    }

    fn static_text_plan(&self) -> Option<&ResolvedTextPlan> {
        match self {
            Self::Static { text_plan, .. } => text_plan.as_ref(),
            Self::Responsive(_) => None,
        }
    }
}

#[derive(Clone)]
pub(crate) struct PreparedPlotRail {
    pub(crate) side: crate::coordinates::AxisSide,
    pub(crate) gap: f64,
    pub(crate) source: ElementPanelSource,
    pub(crate) intrinsic: ElementPanelIntrinsics,
}

#[derive(Clone, Default)]
pub(crate) struct PlotRailSet {
    pub(crate) rails: Vec<PreparedPlotRail>,
}

impl std::fmt::Debug for PlotRailSet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlotRailSet")
            .field("rails", &self.rails.len())
            .finish()
    }
}

pub(crate) fn prepare_plot_rails(
    declarations: &[crate::builder::description::PlotElementComponent],
    request: &TextRequestContext<'_, '_>,
    operation: &OperationContext,
) -> Result<PlotRailSet> {
    let mut rails = Vec::new();
    fit::reserve(
        &mut rails,
        declarations.len(),
        "prepared Plot component rails",
    )?;
    for declaration in declarations {
        crate::operation::check()?;
        let source = ElementPanelSource::new(declaration.declaration.clone())?;
        let intrinsic = ElementPanelIntrinsics::prepare(&source, request, operation)?;
        rails.push(PreparedPlotRail {
            side: declaration.side,
            gap: declaration.gap,
            source,
            intrinsic,
        });
    }
    Ok(PlotRailSet { rails })
}

pub(crate) struct ElementPanelPlan {
    pub(crate) anchor: usize,
    pub(super) layer: String,
    ops: Vec<DrawOp>,
}

impl ElementPanelPlan {
    #[expect(
        clippy::too_many_arguments,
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
        Self::select_inner(
            anchor,
            source,
            intrinsic,
            cell,
            root_size,
            root_id,
            placement_id,
            panel_path,
            panel_path,
            format!("panel-{anchor}-element"),
            request,
            operation,
            scope,
            owner_address,
            round,
            automatic_height,
            true,
            false,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "rail selection carries the exact plot owner, layer and strict ink containment"
    )]
    pub(crate) fn select_rail(
        source: &ElementPanelSource,
        intrinsic: &ElementPanelIntrinsics,
        cell: PixelRect,
        root_size: (f64, f64),
        root_id: &InstanceId,
        placement_id: &InstanceId,
        panel_path: &PanelPath,
        declaring_panel: &PanelPath,
        layer: String,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
        scope: &FitScope,
        owner_address: &crate::layout::ComponentAddress,
        round: &mut FeedbackRound,
        automatic_height: bool,
    ) -> Result<FitOutcome<Self>> {
        Self::select_inner(
            0,
            source,
            intrinsic,
            cell,
            root_size,
            root_id,
            placement_id,
            panel_path,
            declaring_panel,
            layer,
            request,
            operation,
            scope,
            owner_address,
            round,
            automatic_height,
            false,
            true,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "one local element selection keeps allocation, clipping, picking and strict ink validation explicit"
    )]
    fn select_inner(
        anchor: usize,
        source: &ElementPanelSource,
        intrinsic: &ElementPanelIntrinsics,
        cell: PixelRect,
        root_size: (f64, f64),
        root_id: &InstanceId,
        placement_id: &InstanceId,
        panel_path: &PanelPath,
        declaring_panel: &PanelPath,
        layer: String,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
        scope: &FitScope,
        owner_address: &crate::layout::ComponentAddress,
        round: &mut FeedbackRound,
        automatic_height: bool,
        reset_authored: bool,
        strict_ink: bool,
    ) -> Result<FitOutcome<Self>> {
        if reset_authored {
            if let Ok(mut guard) = operation.drawn_collector.lock() {
                guard.reset_panel_authored(panel_path);
            }
            if let Some(pick_arc) = &operation.pick_collector {
                if let Ok(mut guard) = pick_arc.lock() {
                    guard.reset_panel_authored(panel_path);
                }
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
            let plan = match panel.measure(constraints, &cell_scope, request)? {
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
            if strict_ink {
                match plan.ink() {
                    InkExtent::Empty => {}
                    InkExtent::Bounds(ink) => {
                        if ink.left() < 0.0
                            || ink.top() < 0.0
                            || ink.left() + ink.width() > logical_size.0
                            || ink.top() + ink.height() > logical_size.1
                        {
                            return Ok(FitOutcome::Miss(cell_scope.failure(
                                FitKind::TrackOrResidual,
                                "Plot component rail ink exceeds its allocated track",
                            )));
                        }
                    }
                    InkExtent::Unknown => {
                        return Ok(FitOutcome::Miss(cell_scope.failure(
                            FitKind::TrackOrResidual,
                            "Plot component rail ink cannot be proved inside its allocated track",
                        )));
                    }
                }
            }
            if matches!(plan.ink(), InkExtent::Empty) {
                return Ok(FitOutcome::Measured(Self {
                    anchor,
                    layer,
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
                Some((root_id, placement_id, declaring_panel, panel_path)),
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
                if reset_authored {
                    if let Some(pick_arc) = &operation.pick_collector {
                        if let Ok(mut guard) = pick_arc.lock() {
                            guard.reset_panel_authored(panel_path);
                        }
                    }
                }
            }
            return Ok(FitOutcome::Measured(Self { anchor, layer, ops }));
        }

        let Some((bounds_opt, clip_to_viewport)) = intrinsic.static_bounds() else {
            return Err(Error::Render(
                "local element panel intrinsic selection is inconsistent".into(),
            ));
        };
        let Some(bounds) = bounds_opt else {
            return Ok(FitOutcome::Measured(Self {
                anchor,
                layer,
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
                .with_local_shift((cell_left - bounds.left(), cell_top - bounds.top()))
                .with_component_text(intrinsic.static_text_plan());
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
            Some((root_id, placement_id, declaring_panel, panel_path)),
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
            if reset_authored {
                if let Some(pick_arc) = &operation.pick_collector {
                    if let Ok(mut guard) = pick_arc.lock() {
                        guard.reset_panel_authored(panel_path);
                    }
                }
            }
        }
        Ok(FitOutcome::Measured(Self { anchor, layer, ops }))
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
