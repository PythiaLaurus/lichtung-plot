//! Native Canvas and rail placement for standalone local elements.

mod placement;

use std::{cell::RefCell, rc::Rc};

use crate::coordinates::{Affine2D, DataClip, Transform2D};
use crate::data::InstanceId;
use crate::elements::drawn::{
    clip_op_rect, compute_clipped_ink_bounds, compute_clipped_text_logical_bounds,
};
use crate::elements::ops::local::{LocalIndex, LocalTree};
use crate::elements::{AuthoredLayer, Element, ElementKind, ElementMount, ElementScope};
use crate::font::canonical::OperationContext;
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::kernel::{nearest_spatial_quanta, required_length, FeedbackRound, FitKind};
use crate::layout::{
    AddressRole, ChildMeasureResult, ComponentIntrinsicContext, ComponentMeasureBackend,
    ComponentMeasureContext, ComponentOutcome, ComponentPlan, ConstraintKey, Constraints,
    GroupChildPlan, InkExtent, LeafChildPlan, LeafTextPlan, PaintRole, PanelPath, PixelRect, Rect,
    Requirements, ResolvedTextPlan, SharedComponentLayout,
};
use crate::orchestrator::elements_draw::{
    authored_text_alignment, capture_empty_local_text, emit_local_authored_layer,
    emit_local_authored_layer_captured, is_text_template, local_element_clip_rect, replay_draw_ops,
    DrawOp, LocalElementClip,
};
use crate::render::backend::{with_layer, with_paint, Backend};
use crate::render::geometry::GeometrySnapshot;
use crate::text::TextRequestContext;
use crate::{Error, Result};

const LOCAL_MEASURE_SPAN: f64 = 16_384.0;
/// Minimum real thread stack headroom required before entering another
/// synchronous recursive `ComponentLayout::measure` frame.
const MIN_COMPONENT_CALLBACK_STACK: usize = 192 * 1024;

fn check_component_stack() -> Result<()> {
    if let Some(remaining) = stacker::remaining_stack() {
        if remaining < MIN_COMPONENT_CALLBACK_STACK {
            return Err(Error::Render(
                "insufficient thread stack space for nested responsive component layout".into(),
            ));
        }
    }
    Ok(())
}

/// Validated standalone local geometry owned by one attachment.
#[derive(Clone)]
pub(crate) struct ElementPanelSource {
    pub(crate) layer: AuthoredLayer,
    pub(crate) mount: ElementMount,
    pub(crate) index: LocalIndex,
    viewport: Option<Rect>,
}

fn validate_responsive_children(root: &Element) -> Result<()> {
    let mut stack = Vec::new();
    fit::reserve_growth(&mut stack, 1, "responsive component validation stack")?;
    stack.push((root, true));
    while let Some((el, allow_text)) = stack.pop() {
        crate::operation::check()?;
        let ElementKind::Group { children } = &el.kind else {
            return Err(Error::Data(
                "responsive Element group layout is only valid on Element::group".into(),
            ));
        };
        for (index, child) in children.iter().enumerate() {
            crate::operation::check()?;
            if child.has_component_layout() {
                if !allow_text {
                    return Err(Error::Data(
                        format!(
                            "nested responsive Element group layout inside non-layout group at child {index} is not supported"
                        )
                        .into(),
                    ));
                }
                if !matches!(child.kind, ElementKind::Group { .. }) {
                    return Err(Error::Data(
                        "Element::layout is only valid on Element::group".into(),
                    ));
                }
                fit::reserve_growth(&mut stack, 1, "responsive component validation stack")?;
                stack.push((child, true));
                continue;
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
                ElementKind::Group { .. } => {
                    fit::reserve_growth(&mut stack, 1, "responsive component validation stack")?;
                    stack.push((child, false));
                }
                _ => {}
            }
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
    validate_rail_kinds(el)
}

pub(crate) fn validate_rail_kinds(el: &Element) -> Result<()> {
    let mut stack = Vec::new();
    fit::reserve_growth(&mut stack, 1, "Plot component rail validation stack")?;
    stack.push(el);
    while let Some(current) = stack.pop() {
        crate::operation::check()?;
        match &current.kind {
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
                fit::reserve_growth(
                    &mut stack,
                    children.len(),
                    "Plot component rail validation stack",
                )?;
                stack.extend(children.iter().rev());
            }
            _ => {}
        }
    }
    Ok(())
}

impl ElementPanelSource {
    pub(crate) fn accepts(el: &Element) -> Result<bool> {
        let local = crate::orchestrator::elements_draw::element_is_standalone_local(el);
        if !local && el.has_component_layout_in_tree() {
            return Err(Error::Data(
                "responsive Element group layout requires an unhosted standalone local Canvas Element group".into(),
            ));
        }
        Ok(local)
    }

    pub(crate) fn root(&self) -> &Element {
        &self.layer.elements[0]
    }

    pub(crate) fn replace(
        &mut self,
        target: &crate::elements::ops::local::Target,
        replacement: crate::elements::ElementSnapshot,
    ) -> Result<()> {
        target.replace(&mut self.layer.elements[0], replacement)?;
        validate_component_declaration(self.root())?;
        if target.path.is_empty() && matches!(self.mount, ElementMount::Component(_)) {
            self.mount = ElementMount::Component(self.root().id.clone());
        }
        self.viewport = self.root().viewport;
        self.index = LocalIndex::default();
        Ok(())
    }

    pub(super) fn can_have_baseline(&self) -> bool {
        matches!(self.root().kind, ElementKind::Text { .. }) || self.root().has_component_layout()
    }

    pub(crate) fn tree(
        &self,
        owner: crate::elements::OccurrenceIdentity,
        order: usize,
    ) -> LocalTree<'_> {
        LocalTree {
            root: self.root(),
            index: &self.index,
            mount: self.mount.clone(),
            owner,
            order,
        }
    }

    fn from_validated(el: Element, mount: impl FnOnce(&Element) -> ElementMount) -> Self {
        let el = el.with_fresh_identity();
        Self {
            viewport: el.viewport,
            mount: mount(&el),
            layer: local_element_layer(el),
            index: LocalIndex::default(),
        }
    }

    pub(crate) fn new(el: Element) -> Result<Self> {
        el.visit_text(&mut crate::Text::validate_content)?;
        validate_component_declaration(&el)?;
        Ok(Self::from_validated(el, |_| ElementMount::Panel))
    }

    /// Wrap one already validated Plot rail declaration with fresh attachment identity.
    pub(crate) fn from_attached_rail(el: Element) -> Self {
        Self::from_validated(el, |root| ElementMount::Component(root.id.clone()))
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
            fit::reserve_growth(&mut clips, 1, "component child clip bounds")?;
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

fn text_op_baseline(ops: &[DrawOp]) -> Result<Option<f64>> {
    for op in ops {
        if let DrawOp::Text { placed, .. } = op {
            return Ok(placed
                .placement
                .horizontal_baseline(&placed.plan)?
                .map(|y| LOCAL_MEASURE_SPAN - y));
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

struct ResponsiveChildGroup {
    panel: ResponsivePanel,
    opacity_zero: bool,
    local_transform: Option<Transform2D>,
    local_clip: LocalElementClip,
}

enum ResponsiveChildKind {
    Static,
    Text(Box<ResponsiveTextChild>),
    Group(Box<ResponsiveChildGroup>),
}

struct ResponsiveChild {
    requirements: Requirements,
    origin: (f64, f64),
    size: (f64, f64),
    ink: InkExtent,
    baseline: Option<f64>,
    clips: Vec<Rect>,
    kind: ResponsiveChildKind,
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
    rigid_at_width: bool,
}

impl Drop for ResponsivePanel {
    fn drop(&mut self) {
        if self.children.is_empty() {
            return;
        }
        let mut work = Vec::new();
        for child in std::mem::take(&mut self.children) {
            if let ResponsiveChildKind::Group(group) = child.kind {
                work.push(group.panel);
            }
        }
        while let Some(mut panel) = work.pop() {
            for child in std::mem::take(&mut panel.children) {
                if let ResponsiveChildKind::Group(group) = child.kind {
                    work.push(group.panel);
                }
            }
        }
    }
}

struct ResponsiveBackend<'a, 'r, 'v, 'src> {
    children: &'a [ResponsiveChild],
    request: &'r TextRequestContext<'v, 'src>,
}

fn child_miss(
    parent_scope: &FitScope,
    index: usize,
    kind: FitKind,
    message: impl Into<String>,
) -> Result<ChildMeasureResult> {
    let scope = parent_scope.child(AddressRole::ComponentChild, index)?;
    Ok(ChildMeasureResult::Miss(scope.failure(kind, message)))
}

fn child_local_transform(el: &Element) -> Result<Option<Transform2D>> {
    if el.at.is_some() || (el.transform.is_none() && el.offset.is_none()) {
        return Ok(None);
    }
    let mut tf = el.transform.clone().unwrap_or_else(Transform2D::local);
    if let Some((dx, dy)) = el.offset {
        tf = tf.after(Affine2D::translate(dx, dy)?);
    }
    Ok(Some(tf))
}

fn transform_local_rect(rect: Rect, tf: &Transform2D) -> Result<Option<Rect>> {
    let frame =
        crate::coordinates::space::FrameContext::local_only(LOCAL_MEASURE_SPAN, LOCAL_MEASURE_SPAN);
    let corners = [
        (rect.left(), rect.top()),
        (rect.left() + rect.width(), rect.top()),
        (rect.left(), rect.top() + rect.height()),
        (rect.left() + rect.width(), rect.top() + rect.height()),
    ];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for corner in corners {
        let Some((x, y)) = tf.resolve_css(corner, &frame) else {
            return Ok(None);
        };
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    let width = max_x - min_x;
    let height = max_y - min_y;
    if !(min_x.is_finite()
        && min_y.is_finite()
        && width.is_finite()
        && height.is_finite()
        && width > 0.0
        && height > 0.0)
    {
        return Ok(None);
    }
    Ok(Some(Rect::new(min_x, min_y, width, height)?))
}

fn transform_local_baseline(baseline: f64, tf: &Transform2D) -> Option<f64> {
    let frame =
        crate::coordinates::space::FrameContext::local_only(LOCAL_MEASURE_SPAN, LOCAL_MEASURE_SPAN);
    let (_, y0) = tf.resolve_css((0.0, baseline), &frame)?;
    let (_, y1) = tf.resolve_css((1.0, baseline), &frame)?;
    ((y0 - y1).abs() <= 1e-9 && y0.is_finite()).then_some(y0)
}

fn clip_ink_extent(ink: InkExtent, clip: Rect) -> InkExtent {
    match ink {
        InkExtent::Empty => InkExtent::Empty,
        InkExtent::Unknown => InkExtent::Unknown,
        InkExtent::Bounds(rect) => rect
            .intersection(clip)
            .map_or(InkExtent::Empty, InkExtent::Bounds),
    }
}

fn shift_local_rect(rect: Rect, origin: (f64, f64)) -> Result<Rect> {
    Rect::new(
        rect.left() - origin.0,
        rect.top() - origin.1,
        rect.width(),
        rect.height(),
    )
}

#[inline(never)]
fn apply_child_group_plan(
    group: &ResponsiveChildGroup,
    inner: ComponentPlan,
    constraints: Constraints,
) -> Result<GroupChildPlan> {
    let origin = group
        .panel
        .viewport
        .map_or((0.0, 0.0), |viewport| (viewport.left(), viewport.top()));
    let mut ink = if group.opacity_zero {
        InkExtent::Empty
    } else {
        inner.ink()
    };
    let mut baseline = inner.baseline();
    let mut clips = Vec::new();
    let extra_clips = usize::from(group.panel.viewport.is_some())
        + usize::from(matches!(group.local_clip, LocalElementClip::Bounds(_)));
    let clip_capacity = inner
        .clips()
        .len()
        .checked_add(extra_clips)
        .ok_or_else(|| Error::Render("component child clip count overflowed".into()))?;
    fit::reserve(&mut clips, clip_capacity, "component child planned clips")?;
    if let Some(viewport) = group.panel.viewport {
        clips.push(Rect::new(0.0, 0.0, viewport.width(), viewport.height())?);
    }
    for &clip in inner.clips() {
        let clip = match &group.local_transform {
            Some(tf) => {
                let Some(mapped) = transform_local_rect(clip, tf)? else {
                    continue;
                };
                mapped
            }
            None => clip,
        };
        clips.push(shift_local_rect(clip, origin)?);
    }
    if let Some(tf) = &group.local_transform {
        ink = match ink {
            InkExtent::Empty => InkExtent::Empty,
            InkExtent::Unknown => InkExtent::Unknown,
            InkExtent::Bounds(rect) => {
                transform_local_rect(rect, tf)?.map_or(InkExtent::Empty, InkExtent::Bounds)
            }
        };
        baseline = baseline.and_then(|value| transform_local_baseline(value, tf));
    }
    match group.local_clip {
        LocalElementClip::None => {}
        LocalElementClip::Empty => ink = InkExtent::Empty,
        LocalElementClip::Bounds(clip_rect) => {
            ink = clip_ink_extent(ink, clip_rect);
            clips.push(shift_local_rect(clip_rect, origin)?);
        }
    }
    let size = if let Some(viewport) = group.panel.viewport {
        ink = match clip_ink_extent(ink, viewport) {
            InkExtent::Empty => InkExtent::Empty,
            InkExtent::Unknown => InkExtent::Unknown,
            InkExtent::Bounds(clipped) => InkExtent::Bounds(shift_local_rect(clipped, origin)?),
        };
        baseline = baseline.map(|value| value - origin.1);
        (
            viewport.width().max(constraints.min_width),
            viewport.height().max(constraints.min_height),
        )
    } else {
        inner.size()
    };
    Ok(GroupChildPlan {
        size,
        origin,
        ink,
        baseline,
        clips,
        plan: inner,
    })
}

#[inline(never)]
fn group_viewport_miss(
    viewport: Rect,
    index: usize,
    constraints: Constraints,
    parent_scope: &FitScope,
) -> Result<Option<ChildMeasureResult>> {
    if let Some(bound) = constraints
        .max_width
        .filter(|bound| viewport.width() > *bound)
    {
        return Ok(Some(child_miss(
            parent_scope,
            index,
            FitKind::Constraint,
            format!(
                "component child {index} requires hard width {} px but constraints allow at most {bound} px",
                viewport.width()
            ),
        )?));
    }
    if let Some(bound) = constraints
        .max_height
        .filter(|bound| viewport.height() > *bound)
    {
        return Ok(Some(child_miss(
            parent_scope,
            index,
            FitKind::Constraint,
            format!(
                "component child {index} requires hard height {} px but constraints allow at most {bound} px",
                viewport.height()
            ),
        )?));
    }
    Ok(None)
}

fn measure_group_child(
    group: &ResponsiveChildGroup,
    index: usize,
    constraints: Constraints,
    parent_scope: &FitScope,
    request: &TextRequestContext<'_, '_>,
) -> Result<ChildMeasureResult> {
    if let Some(viewport) = group.panel.viewport {
        if let Some(miss) = group_viewport_miss(viewport, index, constraints, parent_scope)? {
            return Ok(miss);
        }
    }
    let child_constraints = group
        .panel
        .viewport
        .map_or(constraints, |viewport| Constraints {
            min_width: 0.0,
            max_width: Some(viewport.width()),
            min_height: 0.0,
            max_height: Some(viewport.height()),
        });
    let inner = match group.panel.measure_in_scope(
        child_constraints,
        || parent_scope.child(AddressRole::ComponentChild, index),
        request,
    )? {
        FitOutcome::Measured(plan) => plan,
        FitOutcome::Miss(failure) => return Ok(ChildMeasureResult::Miss(failure)),
    };
    Ok(ChildMeasureResult::MeasuredGroup(apply_child_group_plan(
        group,
        inner,
        constraints,
    )?))
}

#[inline(never)]
fn measure_text_child(
    child: &ResponsiveChild,
    text_child: &ResponsiveTextChild,
    index: usize,
    constraints: Constraints,
    parent_scope: &FitScope,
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
                return child_miss(parent_scope, index, failure.reason.kind, failure.message);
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
        return child_miss(
            parent_scope,
            index,
            FitKind::Constraint,
            format!(
                "component child {index} text width {} px exceeds constraints {bound} px",
                measured.size.0
            ),
        );
    }
    if let Some(bound) = constraints
        .max_height
        .filter(|bound| measured.size.1 > *bound)
    {
        return child_miss(
            parent_scope,
            index,
            FitKind::Constraint,
            format!(
                "component child {index} text height {} px exceeds constraints {bound} px",
                measured.size.1
            ),
        );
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

#[inline(never)]
fn measure_non_group_child(
    child: &ResponsiveChild,
    index: usize,
    constraints: Constraints,
    parent_scope: &FitScope,
    request: &TextRequestContext<'_, '_>,
) -> Result<ChildMeasureResult> {
    let hard = child.requirements.hard;
    if let Some(bound) = constraints.max_width.filter(|bound| hard.0 > *bound) {
        return child_miss(
            parent_scope,
            index,
            FitKind::Constraint,
            format!(
                "component child {index} requires hard width {} px but constraints allow at most {bound} px",
                hard.0
            ),
        );
    }
    if let Some(bound) = constraints.max_height.filter(|bound| hard.1 > *bound) {
        return child_miss(
            parent_scope,
            index,
            FitKind::Constraint,
            format!(
                "component child {index} requires hard height {} px but constraints allow at most {bound} px",
                hard.1
            ),
        );
    }
    if let ResponsiveChildKind::Text(text_child) = &child.kind {
        return measure_text_child(child, text_child, index, constraints, parent_scope, request);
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
        parent_scope: &FitScope,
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
        if let ResponsiveChildKind::Group(group) = &child.kind {
            return measure_group_child(group, index, constraints, parent_scope, self.request);
        }
        measure_non_group_child(child, index, constraints, parent_scope, self.request)
    }
}

fn outcome_to_fit(outcome: &ComponentOutcome) -> FitOutcome<ComponentPlan> {
    match outcome {
        ComponentOutcome::Measured(plan) => FitOutcome::Measured(plan.clone()),
        ComponentOutcome::Miss(miss) => FitOutcome::Miss(miss.clone().into_failure()),
    }
}

impl ResponsivePanel {
    fn constraints(&self, cell: PixelRect, automatic_height: bool) -> Result<Constraints> {
        Constraints::new(
            0.0,
            Some(self.viewport.map_or(cell.width(), Rect::width)),
            0.0,
            self.viewport.map_or_else(
                || (!automatic_height).then_some(cell.height()),
                |viewport| Some(viewport.height()),
            ),
        )
    }

    fn measure(
        &self,
        constraints: Constraints,
        scope: &FitScope,
        request: &TextRequestContext<'_, '_>,
    ) -> Result<FitOutcome<ComponentPlan>> {
        self.measure_in_scope(constraints, || Ok(scope.clone()), request)
    }

    #[inline(never)]
    fn cache_lookup(&self, key: &ConstraintKey) -> Result<Option<FitOutcome<ComponentPlan>>> {
        let cache = self
            .cache
            .try_borrow()
            .map_err(|_| Error::Render("re-entrant responsive component layout borrow".into()))?;
        Ok(cache
            .iter()
            .find(|entry| &entry.constraints == key)
            .map(|entry| outcome_to_fit(&entry.outcome)))
    }

    #[inline(never)]
    fn validate_and_cache(
        &self,
        key: ConstraintKey,
        token: &crate::layout::ComponentPlanToken,
        outcome: &ComponentOutcome,
    ) -> Result<FitOutcome<ComponentPlan>> {
        match outcome {
            ComponentOutcome::Measured(plan) => {
                if !plan.is_finished_group() {
                    return Err(Error::Render(
                        "component layout returned a child plan without finishing the group".into(),
                    ));
                }
                if plan.token() != token {
                    return Err(Error::Render(
                        "component layout returned a plan for another host or constraints".into(),
                    ));
                }
            }
            ComponentOutcome::Miss(miss) => {
                if miss.token() != token {
                    return Err(Error::Render(
                        "component layout returned a fit miss for another host or constraints"
                            .into(),
                    ));
                }
            }
        }
        crate::operation::check()?;
        let mut cache = self
            .cache
            .try_borrow_mut()
            .map_err(|_| Error::Render("re-entrant responsive component layout borrow".into()))?;
        if !cache.iter().any(|entry| entry.constraints == key) {
            fit::reserve_growth(&mut cache, 1, "component measure cache")?;
            cache.push(ComponentCacheEntry {
                constraints: key,
                outcome: outcome.clone(),
            });
        }
        Ok(outcome_to_fit(outcome))
    }

    fn measure_in_scope(
        &self,
        constraints: Constraints,
        make_scope: impl FnOnce() -> Result<FitScope>,
        request: &TextRequestContext<'_, '_>,
    ) -> Result<FitOutcome<ComponentPlan>> {
        crate::operation::check()?;
        constraints.validate()?;
        let key = constraints.key();
        if let Some(cached) = self.cache_lookup(&key)? {
            return Ok(cached);
        }
        check_component_stack()?;
        let scope = make_scope()?;
        let mut backend = ResponsiveBackend {
            children: &self.children,
            request,
        };
        let mut ctx =
            ComponentMeasureContext::new(self.host_id.clone(), constraints, scope, &mut backend)?;
        let token = ctx.token().clone();
        let outcome = self.layout.layout().measure(&mut ctx, constraints)?;
        self.validate_and_cache(key, &token, &outcome)
    }
}

/// Post-census natural logical viewport or measured tight local ink of one standalone element.
#[derive(Clone)]
pub(crate) enum ElementPanelIntrinsics {
    Static {
        bounds: Option<Rect>,
        clip_to_viewport: bool,
        text_plan: Option<ResolvedTextPlan>,
        baseline: Option<f64>,
    },
    Responsive(Rc<ResponsivePanel>),
}

struct PrepareResponsiveFrame<'a> {
    el: &'a Element,
    layout: SharedComponentLayout,
    viewport: Option<Rect>,
    children: &'a [Element],
    next_child: usize,
    child_requirements: Vec<Requirements>,
    child_data: Vec<ResponsiveChild>,
}

fn enter_prepare_frame(el: &Element, viewport: Option<Rect>) -> Result<PrepareResponsiveFrame<'_>> {
    let layout = el
        .component_layout_handle()
        .ok_or_else(|| Error::Render("responsive component group lost its layout handle".into()))?;
    let ElementKind::Group { children } = &el.kind else {
        return Err(Error::Data(
            "Element::layout is only valid on Element::group".into(),
        ));
    };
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
    Ok(PrepareResponsiveFrame {
        el,
        layout,
        viewport,
        children,
        next_child: 0,
        child_requirements,
        child_data,
    })
}

fn prepare_leaf_responsive_child(
    child: &Element,
    frame: &crate::coordinates::space::FrameContext<'_>,
    clip: PixelRect,
    request: &TextRequestContext<'_, '_>,
    operation: &OperationContext,
) -> Result<(ResponsiveChild, Requirements)> {
    let (measured, kind, requirements) = if matches!(child.kind, ElementKind::Text { .. }) {
        let resolved = crate::orchestrator::elements_draw::local_leaf(child, request.theme);
        let child = resolved.as_ref();
        let text = child.kind.declared_text().expect("text child");
        let appearance = text.appearance(&request.typography.axes.tick_label);
        if child.visible != Some(false) && !appearance.hidden() && !is_text_template(text) {
            let (text, measured, requirements) =
                prepare_text_child_intrinsic(child, text, request)?;
            (
                measured,
                ResponsiveChildKind::Text(Box::new(text)),
                requirements,
            )
        } else {
            let measured = measure_child_intrinsic(child, frame, clip, request, operation)?;
            let requirements = Requirements::new(measured.size, measured.size, false)?;
            (measured, ResponsiveChildKind::Static, requirements)
        }
    } else {
        let measured = measure_child_intrinsic(child, frame, clip, request, operation)?;
        let requirements = Requirements::new(measured.size, measured.size, false)?;
        (measured, ResponsiveChildKind::Static, requirements)
    };
    Ok((
        ResponsiveChild {
            requirements,
            origin: measured.origin,
            size: measured.size,
            ink: measured.ink,
            baseline: measured.baseline,
            clips: measured.clips,
            kind,
        },
        requirements,
    ))
}

fn wrap_prepared_child_group(
    child: &Element,
    panel: ResponsivePanel,
) -> Result<(ResponsiveChild, Requirements)> {
    let requirements = panel.requirements;
    let local_transform = child_local_transform(child)?;
    let clip_tf = local_transform.clone().unwrap_or_else(Transform2D::local);
    let local_clip = local_element_clip_rect(child, &clip_tf, LOCAL_MEASURE_SPAN);
    let origin = panel
        .viewport
        .map_or((0.0, 0.0), |vp| (vp.left(), vp.top()));
    Ok((
        ResponsiveChild {
            requirements,
            origin,
            size: requirements.preferred,
            ink: InkExtent::Empty,
            baseline: None,
            clips: Vec::new(),
            kind: ResponsiveChildKind::Group(Box::new(ResponsiveChildGroup {
                panel,
                opacity_zero: child.opacity.is_some_and(|opacity| opacity <= 0.0),
                local_transform,
                local_clip,
            })),
        },
        requirements,
    ))
}

fn prepare_responsive_panel(
    root: &Element,
    viewport: Option<Rect>,
    request: &TextRequestContext<'_, '_>,
    operation: &OperationContext,
) -> Result<ResponsivePanel> {
    let frame =
        crate::coordinates::space::FrameContext::local_only(LOCAL_MEASURE_SPAN, LOCAL_MEASURE_SPAN);
    let clip = PixelRect::new(0.0, LOCAL_MEASURE_SPAN, 0.0, LOCAL_MEASURE_SPAN);
    let mut stack = Vec::new();
    fit::reserve_growth(&mut stack, 1, "responsive component preparation stack")?;
    stack.push(enter_prepare_frame(root, viewport)?);
    while let Some(top) = stack.last_mut() {
        let mut pushed_child = false;
        while top.next_child < top.children.len() {
            crate::operation::check()?;
            let child = &top.children[top.next_child];
            top.next_child += 1;
            if child.has_component_layout() && child.visible != Some(false) {
                let next = enter_prepare_frame(child, valid_child_viewport(child))?;
                fit::reserve_growth(&mut stack, 1, "responsive component preparation stack")?;
                stack.push(next);
                pushed_child = true;
                break;
            }
            let (entry, requirements) =
                prepare_leaf_responsive_child(child, &frame, clip, request, operation)?;
            top.child_requirements.push(requirements);
            top.child_data.push(entry);
        }
        if pushed_child {
            continue;
        }
        let finished = stack.pop().expect("non-empty prepare stack");
        crate::operation::check()?;
        let mut intrinsic_ctx = ComponentIntrinsicContext::new(&finished.child_requirements);
        let mut requirements = finished.layout.layout().intrinsic(&mut intrinsic_ctx)?;
        requirements.validate()?;
        if let Some(vp) = finished.viewport {
            requirements =
                Requirements::new((vp.width(), vp.height()), (vp.width(), vp.height()), false)?;
        }
        // Native flow uses height only to reject overflow. That remains true
        // through nested flows iff every child is height-independent too.
        // A custom layout's width_dependent flag describes a preference,
        // not this stronger property.
        let rigid_at_width = finished.layout.is_native_flow()
            && finished.child_data.iter().all(|child| match &child.kind {
                ResponsiveChildKind::Static => true,
                ResponsiveChildKind::Group(group) => group.panel.rigid_at_width,
                ResponsiveChildKind::Text(text) => {
                    let ElementKind::Text { text } = &text.element.kind else {
                        return false;
                    };
                    text.appearance(&request.typography.axes.tick_label)
                        .layout
                        .and_then(crate::text::TextLayout::get_fit)
                        .is_none()
                }
            });
        let panel = ResponsivePanel {
            rigid_at_width,
            host_id: InstanceId::new(),
            layout: finished.layout,
            requirements,
            children: finished.child_data,
            viewport: finished.viewport,
            cache: RefCell::new(Vec::new()),
        };
        if let Some(parent) = stack.last_mut() {
            let (entry, child_req) = wrap_prepared_child_group(finished.el, panel)?;
            parent.child_requirements.push(child_req);
            parent.child_data.push(entry);
        } else {
            return Ok(panel);
        }
    }
    Err(Error::Render(
        "responsive component preparation finished without root panel".into(),
    ))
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
            baseline: None,
        });
    }
    let viewport = source.viewport.and_then(|viewport| {
        (viewport.width().is_finite()
            && viewport.height().is_finite()
            && viewport.width() > 0.0
            && viewport.height() > 0.0)
            .then_some(viewport)
    });
    if source.viewport.is_some() && viewport.is_none() {
        return Ok(ElementPanelIntrinsics::Static {
            bounds: None,
            clip_to_viewport: true,
            text_plan: None,
            baseline: None,
        });
    }
    let panel = prepare_responsive_panel(root, viewport, request, operation)?;
    Ok(ElementPanelIntrinsics::Responsive(Rc::new(panel)))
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
            baseline: None,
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
        baseline: metrics.baseline,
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
                baseline: None,
            });
        };
        if root.has_component_layout() {
            return prepare_responsive(source, root, request, operation);
        }
        if matches!(root.kind, ElementKind::Text { .. }) {
            let resolved = crate::orchestrator::elements_draw::local_leaf(root, request.theme);
            let root = resolved.as_ref();
            let text = root.kind.declared_text().expect("text root");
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
                baseline: None,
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
                baseline: None,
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
            baseline: None,
        })
    }

    pub(super) fn baseline(
        &self,
        source: &ElementPanelSource,
        cell: PixelRect,
        automatic_height: bool,
        request: &TextRequestContext<'_, '_>,
        scope: &FitScope,
    ) -> std::result::Result<Option<(f64, f64, Option<ComponentPlan>)>, fit::PlanError> {
        let Self::Responsive(panel) = self else {
            return Ok(match self {
                Self::Static {
                    bounds: Some(bounds),
                    baseline: Some(y),
                    ..
                } => Some((*y, bounds.height(), None)),
                _ => None,
            });
        };
        // Prefer an already selected content plan. Otherwise measure exactly
        // once with the actual upper bounds, before consuming any slack.
        let automatic = automatic_height
            && self
                .cached_natural_height(cell.width())?
                .is_some_and(|height| height <= cell.height());
        let constraints = panel.constraints(cell, automatic)?;
        let plan = fit::measured(panel.measure(constraints, scope, request))?;
        let root = &source.layer.elements[0];
        let Some(mut y) = crate::orchestrator::elements_draw::component_baseline(
            root,
            &plan,
            LOCAL_MEASURE_SPAN,
            request,
        )?
        else {
            return Ok(None);
        };
        let height = if let Some(viewport) = panel.viewport {
            y -= viewport.top();
            viewport.height()
        } else {
            plan.size().1
        };
        Ok(Some((y, height, Some(plan))))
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

    pub(crate) fn responsive_viewport(&self) -> Option<Rect> {
        match self {
            Self::Responsive(panel) => panel.viewport,
            Self::Static { .. } => None,
        }
    }

    /// Emit one already-measured standalone local responsive component into
    /// its own transparent viewport using the Canvas local-element capture path.
    pub(crate) fn emit_standalone(
        &self,
        source: &ElementPanelSource,
        plan: &ComponentPlan,
        scope: &FitScope,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
        ops: &mut Vec<DrawOp>,
    ) -> Result<(f64, f64)> {
        let Self::Responsive(panel) = self else {
            return Err(Error::Render(
                "standalone responsive element capture requires a responsive component plan".into(),
            ));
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
        if !(logical_size.0.is_finite()
            && logical_size.1.is_finite()
            && logical_size.0 > 0.0
            && logical_size.1 > 0.0)
        {
            return Ok(logical_size);
        }
        emit_responsive_panel_plan(
            source,
            panel,
            plan,
            logical_origin,
            logical_size,
            PixelRect::new(0.0, logical_size.0, 0.0, logical_size.1),
            logical_size,
            request,
            operation,
            scope,
            None,
            false,
            ops,
        )?;
        let has_drawable = ops.iter().any(|op| {
            matches!(
                op,
                DrawOp::Path(_) | DrawOp::Image(_) | DrawOp::Frozen(_) | DrawOp::Text { .. }
            )
        });
        if !has_drawable {
            ops.clear();
        }
        Ok(logical_size)
    }

    /// Read a witness from normal content sizing without invoking layout.
    /// A responsive plan at this width can be retained if it fits, but
    /// failure to retain it says nothing about a shorter assignment.
    pub(super) fn cached_natural_height(&self, width: f64) -> Result<Option<f64>> {
        let Self::Responsive(panel) = self else {
            return Ok(None);
        };
        if panel.viewport.is_some() || !panel.requirements.width_dependent {
            return Ok(None);
        }
        let key = Constraints::new(0.0, Some(width), 0.0, None)?.key();
        Ok(match panel.cache_lookup(&key)? {
            Some(FitOutcome::Measured(plan)) => Some(plan.size().1),
            _ => None,
        })
    }

    pub(super) fn has_height_floor_at_width(&self) -> bool {
        matches!(self, Self::Responsive(panel) if panel.rigid_at_width && panel.viewport.is_none())
    }

    /// A flow with a height-independent child tree has a unique measured
    /// height at this width. Use the operation's actual plan cache; never
    /// probe a user callback or equate an intrinsic preference with a floor.
    pub(super) fn height_floor(
        &self,
        width: f64,
        scope: &FitScope,
        request: &TextRequestContext<'_, '_>,
    ) -> Result<Option<f64>> {
        let Self::Responsive(panel) = self else {
            return Ok(None);
        };
        if !self.has_height_floor_at_width() {
            return Ok(None);
        }
        let constraints = Constraints::new(0.0, Some(width), 0.0, None)?;
        match panel.measure(constraints, scope, request)? {
            FitOutcome::Measured(plan) => Ok(Some(plan.size().1)),
            FitOutcome::Miss(failure) => Err(failure.into_error()),
        }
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

#[expect(
    clippy::too_many_arguments,
    reason = "captures one measured responsive Element component through the shared local layer emission path"
)]
fn emit_responsive_panel_plan(
    source: &ElementPanelSource,
    panel: &ResponsivePanel,
    plan: &ComponentPlan,
    logical_origin: (f64, f64),
    logical_size: (f64, f64),
    cell: PixelRect,
    root_size: (f64, f64),
    request: &TextRequestContext<'_, '_>,
    operation: &OperationContext,
    scope: &FitScope,
    pick_ref: Option<ElementScope<'_>>,
    capturing_picks: bool,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    if matches!(plan.ink(), InkExtent::Empty) {
        if let Some(context) = pick_ref {
            capture_empty_local_text(
                source.mount.clone(),
                &source.layer,
                context,
                root_size.1,
                request.theme,
                operation,
            )?;
        }
        return Ok(());
    }
    let cell_left = cell.x0;
    let cell_top = root_size.1 - cell.y1;
    let frame =
        crate::coordinates::space::FrameContext::local_only(LOCAL_MEASURE_SPAN, root_size.1)
            .with_local_shift((cell_left - logical_origin.0, cell_top - logical_origin.1))
            .with_component_plan(Some(plan));
    let vp_clip = PixelRect::new(
        cell_left,
        cell_left + logical_size.0,
        root_size.1 - (cell_top + logical_size.1),
        root_size.1 - cell_top,
    );
    if panel.viewport.is_some() {
        ops.push(DrawOp::BeginRectClip(vp_clip));
    }
    emit_local_authored_layer_captured(
        &source.mount,
        &source.layer,
        &frame,
        vp_clip,
        root_size.1,
        request.theme,
        request,
        scope,
        Some(operation),
        pick_ref,
        capturing_picks,
        ops,
    )?;
    if panel.viewport.is_some() {
        ops.push(DrawOp::EndClip);
    }
    Ok(())
}

pub(crate) struct ElementPanelPlan {
    pub(crate) anchor: usize,
    layer: String,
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
        canvas: super::CanvasScope<'_, '_>,
        panel_path: &PanelPath,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
        scope: &FitScope,
        owner_address: &crate::layout::ComponentAddress,
        round: Option<&mut FeedbackRound>,
        selected: Option<ComponentPlan>,
        automatic_height: bool,
    ) -> Result<FitOutcome<Self>> {
        use std::fmt::Write;
        // Only allocation feedback revisits a panel. A deferred placement
        // binds once and must not scan the existing root capture for a reset.
        let reset = round.is_some();
        if let Some(round) = round {
            round.observe_box(cell)?;
        }
        let placement_id = canvas
            .canvas()
            .placements
            .owner_identity(anchor)
            .expect("element owner identity");
        let mut layer = String::new();
        crate::data::source::reserve_source_string(&mut layer, 64)?;
        if !canvas.is_root_level() {
            write!(layer, "canvas-{}-", canvas.level_id())
                .expect("admitted nested Canvas element layer");
        }
        write!(layer, "panel-{anchor}-element").expect("admitted Canvas element layer");
        Self::select_inner(
            anchor,
            source,
            intrinsic,
            cell,
            root_size,
            canvas.canvas_root_id(),
            canvas.ancestors(),
            placement_id,
            panel_path,
            panel_path,
            layer,
            request,
            operation,
            scope,
            owner_address,
            selected,
            automatic_height,
            reset,
            false,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "rail selection carries the exact plot owner, ancestry, layer and strict ink containment"
    )]
    pub(crate) fn select_rail(
        source: &ElementPanelSource,
        intrinsic: &ElementPanelIntrinsics,
        cell: PixelRect,
        root_size: (f64, f64),
        root_id: &InstanceId,
        ancestors: &crate::elements::AncestorChain,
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
        round.observe_box(cell)?;
        Self::select_inner(
            0,
            source,
            intrinsic,
            cell,
            root_size,
            root_id,
            ancestors,
            placement_id,
            panel_path,
            declaring_panel,
            layer,
            request,
            operation,
            scope,
            owner_address,
            None,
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
        ancestors: &crate::elements::AncestorChain,
        placement_id: &InstanceId,
        panel_path: &PanelPath,
        declaring_panel: &PanelPath,
        layer: String,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
        scope: &FitScope,
        owner_address: &crate::layout::ComponentAddress,
        selected: Option<ComponentPlan>,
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
        let pick_ref = ElementScope {
            root: root_id,
            ancestors,
            placement: placement_id,
            declaring_panel,
            active_panel: panel_path,
        };

        if let ElementPanelIntrinsics::Responsive(panel) = intrinsic {
            let cell_scope = FitScope::new(owner_address, scope.ordinal);
            let plan = if let Some(plan) = selected {
                plan
            } else {
                let constraints = panel.constraints(cell, automatic_height)?;
                match panel.measure(constraints, &cell_scope, request)? {
                    FitOutcome::Measured(plan) => plan,
                    FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
                }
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
            let mut ops = Vec::new();
            let capturing_picks = operation.pick_collector.is_some();
            emit_responsive_panel_plan(
                source,
                panel,
                &plan,
                logical_origin,
                logical_size,
                cell,
                root_size,
                request,
                operation,
                &cell_scope,
                Some(pick_ref),
                capturing_picks,
                &mut ops,
            )?;
            let has_drawable = ops.iter().any(|op| {
                matches!(
                    op,
                    DrawOp::Path(_) | DrawOp::Image(_) | DrawOp::Frozen(_) | DrawOp::Text { .. }
                )
            });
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
            capture_empty_local_text(
                source.mount.clone(),
                &source.layer,
                pick_ref,
                root_size.1,
                request.theme,
                operation,
            )?;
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
            &source.mount,
            &source.layer,
            &frame,
            vp_clip,
            root_size.1,
            request.theme,
            request,
            scope,
            Some(operation),
            Some(pick_ref),
            capturing_picks,
            &mut ops,
        )?;
        if clip_to_viewport {
            ops.push(DrawOp::EndClip);
        }
        let has_drawable = ops.iter().any(|op| {
            matches!(
                op,
                DrawOp::Path(_) | DrawOp::Image(_) | DrawOp::Frozen(_) | DrawOp::Text { .. }
            )
        });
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
