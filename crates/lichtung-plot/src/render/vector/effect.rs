//! Resolve one effect on the original geometry, before any stroke cuts.
//! Native and scientific emitters bind paints in their own effective frames.
use super::{CanonicalSvgPaint, CanonicalSvgStroke};
use crate::{
    elements::Path2D,
    style::{Paint, PathEffect, Stroke},
    Result,
};
use std::borrow::Cow;

pub(crate) struct EffectPass {
    pub(crate) fill: Option<CanonicalSvgPaint>,
    pub(crate) stroke: Option<CanonicalSvgStroke>,
    pub(crate) shadow_opacity: Option<f64>,
}

pub(crate) fn passes(effects: &[PathEffect]) -> &[PathEffect] {
    if effects.is_empty() {
        &[PathEffect::Normal]
    } else {
        effects
    }
}

pub(crate) fn shifted(path: &Path2D, (dx, dy): (f64, f64)) -> Result<Cow<'_, Path2D>> {
    if dx == 0. && dy == 0. {
        Ok(Cow::Borrowed(path))
    } else {
        path.try_map_affine(|(x, y)| Ok((x + dx, y + dy)), |_| crate::operation::check())
            .map(Cow::Owned)
    }
}

impl EffectPass {
    pub(crate) fn resolve(
        effect: &PathEffect,
        fill: Option<&CanonicalSvgPaint>,
        stroke: Option<&CanonicalSvgStroke>,
        bind_fill: impl FnOnce(&Paint) -> Result<CanonicalSvgPaint>,
        bind_stroke: impl FnOnce(&Stroke) -> Result<CanonicalSvgStroke>,
    ) -> Result<Option<Self>> {
        let mut shadow_opacity = None;
        let (fill, stroke) = match effect {
            PathEffect::Normal => (fill.cloned(), stroke.cloned()),
            PathEffect::Shadow { color, .. } => {
                if color.get_alpha() <= 0. {
                    return Ok(None);
                }
                // A translucent filled silhouette receives its alpha once,
                // including the overlap between the fill and its stroke.
                let color = if color.get_alpha() < 1. && fill.is_some() && stroke.is_some() {
                    shadow_opacity = Some(color.get_alpha());
                    color.with_alpha(1.)
                } else {
                    *color
                };
                let paint = CanonicalSvgPaint::Solid(color);
                let shadow = stroke.map(|st| CanonicalSvgStroke {
                    paint: paint.clone(),
                    width: st.width,
                    dasharray: st.dasharray.clone(),
                    dashoffset: st.dashoffset,
                    gap_paint: None,
                    cap: st.cap,
                    join: st.join,
                    miter_limit: st.miter_limit,
                });
                (fill.map(|_| paint), shadow)
            }
            PathEffect::Stroke { stroke, .. } => (
                None,
                (!stroke.is_invisible())
                    .then(|| bind_stroke(stroke))
                    .transpose()?,
            ),
            PathEffect::Paint { fill, stroke, .. } => (
                fill.as_ref()
                    .filter(|p| !p.is_fully_transparent())
                    .map(bind_fill)
                    .transpose()?,
                stroke
                    .as_ref()
                    .filter(|s| !s.is_invisible())
                    .map(bind_stroke)
                    .transpose()?,
            ),
        };
        Ok(
            (fill.is_some() || stroke.is_some() || matches!(effect, PathEffect::Normal)).then_some(
                Self {
                    fill,
                    stroke,
                    shadow_opacity,
                },
            ),
        )
    }
}
