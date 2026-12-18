//! Resolve the host role at each actual size, before selecting lines.
//! All edges include the outward half stroke. Only the remaining interior
//! participates in line alignment and common ascent/descent.

use super::{font_fit::stability::Stability, TextPlanError};
use crate::{
    coordinates::{space::FrameContext, Transform2D},
    elements::Path2D,
    layout::{
        kernel::{ceil_spatial_quanta, SpatialRounding},
        Length,
    },
    orchestrator::elements_draw::{resolve_paint, resolve_stroke},
    render::vector::{CanonicalSvgPaint, CanonicalSvgStroke},
    style::{FillRule, Paint, Stroke, StyleOverride},
    text::{TextAppearance, TextFrame, TextFrameShape, TextRequestContext},
    theme::{LocalMetric, ResolvedTheme},
};
use kurbo::Shape;
use std::sync::Arc;

pub(super) fn add(a: i64, b: i64) -> Result<i64, TextPlanError> {
    a.checked_add(b)
        .ok_or(TextPlanError::Arithmetic("text frame extent"))
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Edges {
    pub(crate) left: i64,
    pub(crate) top: i64,
    pub(crate) right: i64,
    pub(crate) bottom: i64,
}

impl Edges {
    pub(super) fn at(
        theme: &ResolvedTheme,
        layout: &crate::text::TextLayout,
        size: f64,
    ) -> Result<Self, TextPlanError> {
        match layout.get_frame() {
            Some(frame) => Ok(Input::at(theme, frame, size, None)?.edges),
            None => Ok(Self::default()),
        }
    }

    pub(crate) fn horizontal(self) -> Result<i64, TextPlanError> {
        add(self.left, self.right)
    }
    pub(super) fn vertical(self) -> Result<i64, TextPlanError> {
        add(self.top, self.bottom)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Input<'a> {
    theme: &'a ResolvedTheme,
    frame: &'a TextFrame,
    fill: Option<&'a Paint>,
    stroke: Option<&'a Stroke>,
    pub(crate) edges: Edges,
    outset: i64,
}

fn select<'a, T>(value: &'a StyleOverride<T>, role: Option<&'a T>) -> Option<&'a T> {
    match value {
        StyleOverride::Inherited => role,
        StyleOverride::Disabled => None,
        StyleOverride::Set(value) => Some(value),
    }
}

fn edge(
    length: &Length,
    size: f64,
    trace: Option<&Stability>,
    outset: i64,
) -> Result<i64, TextPlanError> {
    let resolve = |size| -> Result<i64, TextPlanError> {
        Ok(length
            .resolve(LocalMetric::css_pixels(size)?, None)?
            .round(SpatialRounding::Ceil)?
            .quanta())
    };
    let value = resolve(size)?;
    if let Some(trace) = trace {
        trace.observe(value, resolve)?;
    }
    add(value, outset)
}

impl<'a> Input<'a> {
    pub(crate) fn resolve(
        ctx: &'a TextRequestContext<'_, '_>,
        appearance: TextAppearance<'a>,
    ) -> crate::Result<Option<Self>> {
        let Some(frame) = appearance
            .layout
            .and_then(crate::text::TextLayout::get_frame)
        else {
            return Ok(None);
        };
        Ok(Some(Self::at(
            ctx.theme,
            frame,
            appearance.theme.get_font_size(),
            ctx.trial.size_trace.map(Arc::as_ref),
        )?))
    }

    fn at(
        theme: &'a ResolvedTheme,
        frame: &'a TextFrame,
        size: f64,
        trace: Option<&Stability>,
    ) -> Result<Self, TextPlanError> {
        let role = theme.annotations().get_text_frame();
        let padding = frame.get_padding().unwrap_or_else(|| role.get_padding());
        padding
            .validate_em_px()
            .map_err(|e| e.with_prefix("text frame padding"))?;
        let fill = select(frame.get_fill(), role.get_fill()).filter(|p| !p.is_fully_transparent());
        let stroke = select(frame.get_stroke(), role.get_stroke()).filter(|s| !s.is_invisible());
        if fill.is_some_and(Paint::has_custom_callback)
            || stroke.is_some_and(Stroke::has_custom_callback)
        {
            return Err(crate::Error::Data(
                "text frame tile paints require callback-free elements".into(),
            )
            .into());
        }
        let outset = ceil_spatial_quanta(stroke.map_or(0., Stroke::get_width) / 2.)?;
        let inset = |length| edge(length, size, trace, outset);
        let edges = Edges {
            left: inset(padding.get_left())?,
            top: inset(padding.get_top())?,
            right: inset(padding.get_right())?,
            bottom: inset(padding.get_bottom())?,
        };
        Ok(Self {
            theme,
            frame,
            fill,
            stroke,
            edges,
            outset,
        })
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "frozen frame coordinates use the measured block's CSS quanta"
    )]
    pub(super) fn finish(self, width: i64, height: i64) -> crate::Result<Arc<Measured>> {
        let px = |v: i64| v as f64 / 1024.;
        let d = px(self.outset);
        let rect = kurbo::Rect::new(d, d, px(width - self.outset), px(height - self.outset));
        let limit = rect.width().min(rect.height()) / 2.;
        let radius = match self.frame.get_shape() {
            TextFrameShape::Pill => limit,
            TextFrameShape::Round => self.frame.get_radius_px().unwrap_or_default().min(limit),
            TextFrameShape::Square => 0.,
        };
        let bez = if radius == 0. {
            rect.to_path(0.)
        } else {
            rect.to_rounded_rect(radius).to_path(1. / 1024.)
        };
        let path = Path2D::from_bez_checked(&bez, FillRule::NonZero)?;
        let local = FrameContext::local_only(px(width), px(height));
        let tf = Transform2D::local();
        let fill = self
            .fill
            .filter(|_| rect.width() > 0. && rect.height() > 0.)
            .map(|p| resolve_paint(p, &tf, &local, self.theme))
            .transpose()?;
        let stroke = self
            .stroke
            .map(|s| resolve_stroke(s, &tf, &local, self.theme))
            .transpose()?;
        Ok(Arc::new(Measured {
            bounds: crate::layout::Rect::new(d, d, rect.width(), rect.height())?,
            edges: self.edges,
            path,
            fill,
            stroke,
        }))
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Measured {
    pub(crate) bounds: crate::layout::Rect,
    pub(crate) edges: Edges,
    pub(crate) path: Path2D,
    pub(crate) fill: Option<CanonicalSvgPaint>,
    pub(crate) stroke: Option<CanonicalSvgStroke>,
}
// Canonical paint operands originate from validated finite declarations.
impl Eq for Measured {}
