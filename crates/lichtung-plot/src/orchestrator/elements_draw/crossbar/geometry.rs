//! Resolve the supplied body fill and outline before emitting either mark.

use super::super::{
    paint_mapping, resolve_paint, resolve_style_stroke, AuthoredLayer, AuthoredLayerScaleContext,
    Element, FrameContext, ResolvedTheme, Transform2D,
};
use crate::render::vector::{CanonicalSvgPaint, CanonicalSvgStroke};
use crate::style::{Stroke, StyleOverride};
use crate::{Color, Result};

pub(super) struct BoxStyle {
    pub(super) fill: Option<CanonicalSvgPaint>,
    pub(super) stroke: Option<CanonicalSvgStroke>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "paint resolution threads layer scales, theme, and element overrides"
)]
pub(super) fn resolve_box_style(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    layer_scales: Option<&AuthoredLayerScaleContext<'_>>,
    row_index: usize,
    row_color: Color,
    default_box_stroke: &Stroke,
    eff_tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
) -> Result<BoxStyle> {
    let mut fill = match &el.fill {
        StyleOverride::Disabled => None,
        StyleOverride::Set(p) => Some(resolve_paint(p, eff_tf, frame, theme)?),
        StyleOverride::Inherited => Some(CanonicalSvgPaint::Solid(row_color)),
    };
    let mut stroke =
        resolve_style_stroke(&el.stroke, Some(default_box_stroke), eff_tf, frame, theme)?;
    if el.has_paint_mapping() {
        let (baseline, skips) = paint_mapping::ribbon_baseline(el, row_color, None);
        let fill_alpha = paint_mapping::element_fill_alpha(el);
        let stroke_alpha = paint_mapping::element_stroke_alpha(el);
        let mapped = paint_mapping::evaluate_paint_mappings(
            el,
            layer,
            layer_scales,
            row_index,
            &baseline,
            skips,
            fill_alpha,
            stroke_alpha,
        )?;
        if let Some(f) = mapped.fill {
            fill = Some(resolve_paint(&f, eff_tf, frame, theme)?);
        }
        if let Some(s) = mapped.stroke {
            let resolved = resolve_paint(&s, eff_tf, frame, theme)?;
            if let Some(st) = &mut stroke {
                st.paint = resolved;
            }
        }
    }
    Ok(BoxStyle { fill, stroke })
}
