//! Operation-local evaluation of LegendSymbol::build local elements.

use std::sync::Arc;

use crate::coordinates::space::FrameContext;
use crate::coordinates::{Affine2D, DataClip, Transform2D};
use crate::data::InstanceId;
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

/// One validated callback return, retained for the operation's declaration identity.
#[derive(Debug)]
pub(crate) struct BuildSource {
    element: Element,
    viewport: Option<Rect>,
}

/// Theme-prepared local source and natural box of one callback-built key.
#[derive(Debug)]
pub(crate) struct BuildContent {
    source: Arc<BuildSource>,
    theme: ResolvedTheme,
    /// Explicit local viewport or tight clipped local ink bounds, top-down.
    pub(crate) intrinsic: Option<Rect>,
    pub(crate) clip_to_viewport: bool,
}

pub(crate) type BuildCache = std::collections::HashMap<InstanceId, Arc<BuildSource>>;

/// Callback results shared by the independent preparations of one outer
/// operation. Font sealing, numeric presentation, coordinates and picking
/// remain owned by each individual preparation.
#[derive(Debug, Clone, Default)]
pub(crate) struct SharedLegendBuilds(Arc<std::sync::Mutex<BuildCache>>);

impl SharedLegendBuilds {
    pub(crate) fn lock(&self) -> std::result::Result<std::sync::MutexGuard<'_, BuildCache>, Error> {
        self.0
            .lock()
            .map_err(|_| Error::Render("legend build cache synchronization failed".into()))
    }
}

fn unsupported(message: &str) -> Error {
    Error::Data(format!("legend build callback {message}").into())
}

fn reject_component_layout(element: &Element) -> Result<()> {
    if element.has_component_layout() {
        return Err(unsupported(
            "does not support responsive component layouts (Element::layout)",
        ));
    }
    Ok(())
}

fn validate_local_symbol(element: &Element) -> Result<()> {
    reject_component_layout(element)?;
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
    Ok(())
}

fn validate_build_element(root: &Element) -> Result<()> {
    let mut stack = Vec::new();
    crate::data::source::reserve_source(&mut stack, 1)?;
    stack.push(root);
    while let Some(element) = stack.pop() {
        crate::operation::check()?;
        validate_local_symbol(element)?;
        match &element.kind {
            ElementKind::Point { x, y } | ElementKind::Line { x, y, .. } => {
                if x.is_none() || y.is_none() {
                    return Err(unsupported(
                        "coordinates must be inline, not layer-bound data references",
                    ));
                }
            }
            ElementKind::Segment { x0, y0, x1, y1 } | ElementKind::Curve { x0, y0, x1, y1, .. } => {
                if x0.is_none() || y0.is_none() || x1.is_none() || y1.is_none() {
                    return Err(unsupported(
                        "segment or curve coordinates must be inline, not layer-bound data references",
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
            ElementKind::Ribbon { x, lower, upper } => {
                if x.is_none() || lower.is_none() || upper.is_none() {
                    return Err(unsupported(
                        "ribbon coordinates must be inline, not layer-bound data references",
                    ));
                }
            }
            ElementKind::Crossbar { .. } => {
                return Err(unsupported(
                    "crossbar requires scientific panel axes and cannot be used as a legend symbol",
                ));
            }
            ElementKind::Text { .. } | ElementKind::PathText { .. } => {
                return Err(unsupported("does not support text or path text elements"));
            }
            ElementKind::Bracket { .. } => {
                return Err(unsupported("a bracket requires scientific endpoints"))
            }
            ElementKind::Connector { .. } => {
                return Err(unsupported("a connector requires a layout"))
            }
            ElementKind::Guide { .. } => {
                return Err(unsupported("a scientific guide requires panel axes"))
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
            ElementKind::Rects => {
                return Err(crate::Error::Data(
                    "legend rectangle records need a bound layer".into(),
                ))
            }
            ElementKind::Path { .. }
            | ElementKind::Polygon { .. }
            | ElementKind::Geometry { .. }
            | ElementKind::Rect { .. }
            | ElementKind::ImageAsset { .. } => {}
        }
    }
    Ok(())
}

fn emit_build_ops(
    element: &Element,
    theme: &ResolvedTheme,
    post_affine: Option<Affine2D>,
    operation: Option<&OperationContext>,
) -> Result<Vec<DrawOp>> {
    let name = element.get_name().map(str::to_owned);
    let mut layer = AuthoredLayer::new(vec![element.clone()]);
    layer.name = name;
    layer.transform = Some(Transform2D::local());
    layer.clip = DataClip::Visible;
    let frame = match post_affine {
        Some(affine) => FrameContext::local_only(LOCAL_MEASURE_SPAN, LOCAL_MEASURE_SPAN)
            .with_post_affine(affine),
        None => FrameContext::local_only(LOCAL_MEASURE_SPAN, LOCAL_MEASURE_SPAN),
    };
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
    Ok(ops)
}

fn validate_viewport(viewport: Option<Rect>) -> Result<()> {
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
    Ok(())
}

pub(crate) fn prepare_build(
    source: Arc<BuildSource>,
    theme: &ResolvedTheme,
    operation: Option<&OperationContext>,
) -> Result<BuildContent> {
    let (intrinsic, clip_to_viewport) = if let Some(viewport) = source.viewport {
        (Some(viewport), true)
    } else {
        let ops = emit_build_ops(&source.element, theme, None, operation)?;
        let ink = compute_clipped_ink_bounds(&ops, &[], LOCAL_MEASURE_SPAN, None)?;
        (ink, false)
    };
    Ok(BuildContent {
        source,
        theme: theme.clone(),
        intrinsic,
        clip_to_viewport,
    })
}

pub(crate) fn fitted_build_ops(content: &BuildContent, affine: Affine2D) -> Result<Vec<DrawOp>> {
    emit_build_ops(&content.source.element, &content.theme, Some(affine), None)
}

pub(crate) fn evaluate_build(
    callback: &BuildCallback,
    operation: Option<&OperationContext>,
) -> Result<Arc<BuildSource>> {
    let identity = callback.identity();
    if let Some(operation) = operation {
        let cache = operation.legend_builds.lock()?;
        if let Some(source) = cache.get(identity) {
            return Ok(Arc::clone(source));
        }
    }
    crate::operation::check()?;
    let element = callback.call()?;
    crate::operation::checkpoint()?;
    validate_build_element(&element)?;
    let viewport = element.get_viewport();
    validate_viewport(viewport)?;
    let source = Arc::new(BuildSource { element, viewport });
    if let Some(operation) = operation {
        let mut cache = operation.legend_builds.lock()?;
        cache
            .try_reserve(1)
            .map_err(|error| Error::Render(format!("legend build cache growth: {error}").into()))?;
        let entry = cache
            .entry(identity.clone())
            .or_insert_with(|| Arc::clone(&source));
        return Ok(Arc::clone(entry));
    }
    Ok(source)
}
