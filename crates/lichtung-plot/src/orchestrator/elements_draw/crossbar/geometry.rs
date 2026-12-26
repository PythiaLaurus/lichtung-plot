//! Screen-space polygon and middle-line emission for `ElementKind::Crossbar`.

use super::super::{
    paint_mapping, resolve_paint, resolve_style_stroke, AuthoredLayer, AuthoredLayerScaleContext,
    Element, FrameContext, Path2D, ResolvedTheme, Transform2D,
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

#[expect(
    clippy::too_many_arguments,
    reason = "box polygon builder takes screen center, bounds, widths, and optional notch coordinates"
)]
pub(super) fn build_box_path(
    is_vertical: bool,
    center: f64,
    lo_val: f64,
    hi_val: f64,
    half_w_px: f64,
    waist_half_w: f64,
    notch_vals: Option<(f64, f64)>,
    mid_val: Option<f64>,
) -> Result<Path2D> {
    if is_vertical {
        if let (Some((y_nlo, y_nhi)), Some(y_mid)) = (notch_vals, mid_val) {
            Path2D::from_points(
                [
                    (center - half_w_px, lo_val),
                    (center - half_w_px, y_nlo),
                    (center - waist_half_w, y_mid),
                    (center - half_w_px, y_nhi),
                    (center - half_w_px, hi_val),
                    (center + half_w_px, hi_val),
                    (center + half_w_px, y_nhi),
                    (center + waist_half_w, y_mid),
                    (center + half_w_px, y_nlo),
                    (center + half_w_px, lo_val),
                ],
                true,
            )
        } else {
            Path2D::from_points(
                [
                    (center - half_w_px, lo_val),
                    (center - half_w_px, hi_val),
                    (center + half_w_px, hi_val),
                    (center + half_w_px, lo_val),
                ],
                true,
            )
        }
    } else if let (Some((x_nlo, x_nhi)), Some(x_mid)) = (notch_vals, mid_val) {
        Path2D::from_points(
            [
                (lo_val, center - half_w_px),
                (x_nlo, center - half_w_px),
                (x_mid, center - waist_half_w),
                (x_nhi, center - half_w_px),
                (hi_val, center - half_w_px),
                (hi_val, center + half_w_px),
                (x_nhi, center + half_w_px),
                (x_mid, center + waist_half_w),
                (x_nlo, center + half_w_px),
                (lo_val, center + half_w_px),
            ],
            true,
        )
    } else {
        Path2D::from_points(
            [
                (lo_val, center - half_w_px),
                (hi_val, center - half_w_px),
                (hi_val, center + half_w_px),
                (lo_val, center + half_w_px),
            ],
            true,
        )
    }
}

pub(super) fn build_middle_path(
    is_vertical: bool,
    mx: f64,
    my: f64,
    waist_half_w: f64,
) -> Result<Path2D> {
    if is_vertical {
        Path2D::from_points([(mx - waist_half_w, my), (mx + waist_half_w, my)], false)
    } else {
        Path2D::from_points([(mx, my - waist_half_w), (mx, my + waist_half_w)], false)
    }
}
