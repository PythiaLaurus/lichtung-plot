//! Operation-local evaluation of LegendSymbol::build local elements.

use std::sync::Arc;

use crate::coordinates::space::FrameContext;
use crate::coordinates::{DataClip, Transform2D};
use crate::elements::drawn::compute_clipped_ink_bounds;
use crate::elements::scene::{AuthoredLayer, Element, ElementKind};
use crate::font::canonical::OperationContext;
use crate::guides::symbol::BuildCallback;
use crate::layout::fit::FitScope;
use crate::layout::{PixelRect, Rect};
use crate::orchestrator::elements_draw::{
    element_local_fields_valid, emit_local_authored_layer, DrawOp,
};
use crate::text::{TextRequestContext, TextService};
use crate::theme::ResolvedTheme;
use crate::{Error, Result};

/// Fixed wide local measure span so standalone local elements are not clipped.
pub(crate) const LOCAL_MEASURE_SPAN: f64 = 16_384.0;

/// Validated local DrawOps and natural box of one callback-built key.
#[derive(Debug)]
pub(crate) struct BuildContent {
    pub(crate) ops: Arc<[DrawOp]>,
    /// Explicit local viewport or tight clipped local ink bounds, top-down.
    pub(crate) intrinsic: Option<Rect>,
    pub(crate) clip_to_viewport: bool,
}

pub(crate) type BuildCache = std::collections::HashMap<usize, (BuildCallback, Arc<BuildContent>)>;

fn unsupported(message: &str) -> Error {
    Error::Data(format!("legend build callback {message}").into())
}

fn validate_build_element(root: &Element) -> Result<()> {
    let mut stack = Vec::new();
    crate::data::source::reserve_source(&mut stack, 1)?;
    stack.push(root);
    while let Some(element) = stack.pop() {
        crate::operation::check()?;
        if element.closed_env.is_some() {
            return Err(unsupported(
                "must not return a host-bound read_element value",
            ));
        }
        if element.range_effect.is_some() {
            return Err(unsupported("must not use host or data range effects"));
        }
        if !element_local_fields_valid(element) {
            return Err(unsupported(
                "must return standalone local geometry without data or host coordinate spaces, paints, effects or clips",
            ));
        }
        match &element.kind {
            ElementKind::Point { x, y } | ElementKind::Line { x, y } => {
                if x.is_none() || y.is_none() {
                    return Err(unsupported(
                        "coordinates must be inline, not layer-bound data references",
                    ));
                }
            }
            ElementKind::Segment { x0, y0, x1, y1 } => {
                if x0.is_none() || y0.is_none() || x1.is_none() || y1.is_none() {
                    return Err(unsupported(
                        "segment coordinates must be inline, not layer-bound data references",
                    ));
                }
            }
            ElementKind::Arc {
                cx,
                cy,
                radius,
                start,
                end,
                ..
            } => {
                if cx.is_none()
                    || cy.is_none()
                    || radius.is_none()
                    || start.is_none()
                    || end.is_none()
                {
                    return Err(unsupported(
                        "arc coordinates must be inline, not layer-bound data references",
                    ));
                }
            }
            ElementKind::Curve { x0, y0, x1, y1, .. } => {
                if x0.is_none() || y0.is_none() || x1.is_none() || y1.is_none() {
                    return Err(unsupported(
                        "curve coordinates must be inline, not layer-bound data references",
                    ));
                }
            }
            ElementKind::Ribbon { x, lower, upper } => {
                if x.is_none() || lower.is_none() || upper.is_none() {
                    return Err(unsupported(
                        "ribbon coordinates must be inline, not layer-bound data references",
                    ));
                }
            }
            ElementKind::Text { .. } | ElementKind::PathText { .. } => {
                return Err(unsupported("does not support text or path text elements"));
            }
            ElementKind::PixelImage { .. } => {
                return Err(unsupported("does not support PixelImage elements"));
            }
            ElementKind::Markers { .. } => {
                return Err(unsupported("does not support data-bound Markers elements"));
            }
            ElementKind::Custom { .. } => {
                return Err(unsupported(
                    "does not support nested Element::custom callbacks",
                ));
            }
            ElementKind::Frozen { .. } => {
                return Err(unsupported(
                    "does not support pre-rendered frozen fragments",
                ));
            }
            ElementKind::Group { children } => {
                crate::data::source::reserve_source(&mut stack, children.len())?;
                stack.extend(children.iter());
            }
            ElementKind::Path { .. }
            | ElementKind::Polygon { .. }
            | ElementKind::Rect { .. }
            | ElementKind::ImageAsset { .. } => {}
        }
    }
    Ok(())
}

fn build_content(
    element: Element,
    viewport: Option<Rect>,
    theme: &ResolvedTheme,
    operation: Option<&OperationContext>,
) -> Result<BuildContent> {
    if let Some(viewport) = viewport {
        if !viewport.width().is_finite()
            || !viewport.height().is_finite()
            || viewport.width() <= 0.0
            || viewport.height() <= 0.0
        {
            return Err(unsupported(
                "viewport dimensions must be finite and positive",
            ));
        }
    }
    let name = element.get_name().map(str::to_owned);
    let mut layer = AuthoredLayer::new(vec![element]);
    layer.name = name;
    layer.transform = Some(Transform2D::local());
    layer.clip = DataClip::Visible;
    let frame = FrameContext::local_only(LOCAL_MEASURE_SPAN, LOCAL_MEASURE_SPAN);
    let panel_clip = PixelRect::new(0.0, LOCAL_MEASURE_SPAN, 0.0, LOCAL_MEASURE_SPAN);
    let text = TextService::default();
    let request = TextRequestContext::new(theme, &text);
    let mut ops = Vec::new();
    emit_local_authored_layer(
        &layer,
        &frame,
        panel_clip,
        &request,
        &FitScope::root(),
        operation,
        &mut ops,
    )?;
    let (intrinsic, clip_to_viewport, ops) = if let Some(viewport) = viewport {
        (Some(viewport), true, ops)
    } else {
        let ink = compute_clipped_ink_bounds(&ops, &[], LOCAL_MEASURE_SPAN, None)?;
        if ink.is_none() {
            ops.clear();
        }
        (ink, false, ops)
    };
    Ok(BuildContent {
        ops: ops.into(),
        intrinsic,
        clip_to_viewport,
    })
}

pub(crate) fn evaluate_build(
    callback: &BuildCallback,
    theme: &ResolvedTheme,
    operation: Option<&OperationContext>,
) -> Result<Arc<BuildContent>> {
    let identity = callback.identity();
    if let Some(operation) = operation {
        let cache = operation
            .legend_builds
            .lock()
            .map_err(|_| Error::Render("legend build cache synchronization failed".into()))?;
        if let Some((_, content)) = cache.get(&identity) {
            return Ok(Arc::clone(content));
        }
    }
    crate::operation::check()?;
    let element = callback.call()?;
    crate::operation::checkpoint()?;
    let viewport = element.get_viewport();
    validate_build_element(&element)?;
    let content = Arc::new(build_content(element, viewport, theme, operation)?);
    if let Some(operation) = operation {
        let mut cache: std::sync::MutexGuard<'_, BuildCache> = operation
            .legend_builds
            .lock()
            .map_err(|_| Error::Render("legend build cache synchronization failed".into()))?;
        cache
            .try_reserve(1)
            .map_err(|error| Error::Render(format!("legend build cache growth: {error}").into()))?;
        let entry = cache
            .entry(identity)
            .or_insert_with(|| (callback.clone(), Arc::clone(&content)));
        return Ok(Arc::clone(&entry.1));
    }
    Ok(content)
}
