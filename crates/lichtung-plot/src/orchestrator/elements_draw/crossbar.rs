//! Native 2D rendering for `ElementKind::Crossbar` (`BoxBody` + `MiddleLine`).
//!
//! Draws each supplied `(x, lower, middle, upper)` entity directly without
//! estimating medians, whiskers, or outliers. Supports vertical and horizontal
//! orientations, explicit paired notches, `MarkWidth` (slot/data/duration/px),
//! `Position::dodge()` with `by` scopes, independent `BoxBody` and `MiddleLine`
//! styling/editing, and exact viewport & axis-break clipping (never fabricating
//! cut borders, moving a hidden middle line to a break/window edge, or dropping
//! visible pieces when one endpoint lies in a break gap).

mod geometry;
mod layout;
mod validate;
mod windows;

use super::{
    authored_row_meta, resolve_style_stroke, AuthoredLayer, AuthoredLayerScaleContext, Element,
    ElementKind, FrameContext, PreparedRowColors, PreparedShape, ResolvedTheme, ShapePath,
    Transform2D,
};
use crate::coordinates::{DataClip, Orientation};
use crate::elements::drawn_store::ScatterPointMeta;
use crate::elements::{ElementRole, ElementSelection};
use crate::layout::Projection;
use crate::style::{FillRule, Stroke, StyleOverride};
use crate::{Color, Error, Result};

use geometry::{build_box_path, build_middle_path, resolve_box_style, BoxStyle};
use layout::{compute_placements, resolve_row_width, RowPlacement, WidthSpec};
use validate::{collect_rows, entity_label, resolve_columns, CrossbarRow};

struct PanelWindow {
    clip: bool,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

impl PanelWindow {
    fn from_frame(el: &Element, layer: Option<&AuthoredLayer>, frame: &FrameContext<'_>) -> Self {
        let eff_clip = el.clip.as_ref().or_else(|| layer.map(|l| &l.clip));
        let clip = eff_clip.is_none_or(|c| matches!(c, DataClip::Panel));
        Self {
            clip,
            left: frame.panel_left,
            right: frame.panel_left + frame.panel_width,
            top: frame.panel_top,
            bottom: frame.panel_top + frame.panel_height,
        }
    }

    fn overlaps_bounds(&self, bounds: Option<(f64, f64, f64, f64)>) -> bool {
        !self.clip
            || bounds.is_some_and(|(bx0, by0, bx1, by1)| {
                bx1 >= self.left - 1e-6
                    && bx0 <= self.right + 1e-6
                    && by1 >= self.top - 1e-6
                    && by0 <= self.bottom + 1e-6
            })
    }

    fn contains_middle(&self, is_vertical: bool, mx: f64, my: f64, half_w: f64) -> bool {
        if !self.clip {
            return true;
        }
        if is_vertical {
            my >= self.top - 1e-6
                && my <= self.bottom + 1e-6
                && (mx + half_w) >= self.left - 1e-6
                && (mx - half_w) <= self.right + 1e-6
        } else {
            mx >= self.left - 1e-6
                && mx <= self.right + 1e-6
                && (my + half_w) >= self.top - 1e-6
                && (my - half_w) <= self.bottom + 1e-6
        }
    }
}

fn resolve_half_width_px(
    width_spec: WidthSpec,
    placement: RowPlacement,
    val_ref: f64,
    is_vertical: bool,
    project_pt: &impl Fn(f64, f64) -> Option<(f64, f64)>,
    label: &str,
) -> Result<Option<f64>> {
    let pos_c = match placement {
        RowPlacement::Data { center, .. } | RowPlacement::Px { center, .. } => center,
    };
    match width_spec {
        WidthSpec::Data(w) => {
            let hw = 0.5 * w;
            let (Some((p0x, p0y)), Some((p1x, p1y))) = (
                project_pt(pos_c - hw, val_ref),
                project_pt(pos_c + hw, val_ref),
            ) else {
                return Ok(None);
            };
            let span_px = if is_vertical {
                (p1x - p0x).abs()
            } else {
                (p1y - p0y).abs()
            };
            Ok(Some(0.5 * span_px))
        }
        WidthSpec::Px(w_px) => {
            if let RowPlacement::Data {
                subslot,
                dodged: true,
                ..
            } = placement
            {
                let sh = 0.5 * subslot;
                if let (Some((s0x, s0y)), Some((s1x, s1y))) = (
                    project_pt(pos_c - sh, val_ref),
                    project_pt(pos_c + sh, val_ref),
                ) {
                    let subslot_px = if is_vertical {
                        (s1x - s0x).abs()
                    } else {
                        (s1y - s0y).abs()
                    };
                    if w_px > subslot_px + 0.5 {
                        return Err(Error::Data(
                            format!(
                                "crossbar {label}: px body_width {w_px} exceeds dodged slot pixel width {subslot_px:.2} [role: body_width]"
                            )
                            .into(),
                        ));
                    }
                }
            }
            Ok(Some(0.5 * w_px))
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "crossbar preparation integrates bindings, dodge slots, notches, breaks, edits, and clipping"
)]
pub(super) fn prepare<'a>(
    el: &'a Element,
    layer: Option<&'a AuthoredLayer>,
    layer_scales: Option<&'a AuthoredLayerScaleContext<'a>>,
    row_mask: Option<&[bool]>,
    eff_tf: &Transform2D,
    frame: &FrameContext<'_>,
    theme: &ResolvedTheme,
    default_fill_color: Color,
    default_stroke_color: Color,
    mut member_recorder: Option<&mut crate::elements::drawn_store::MemberSpanRecorder>,
    shapes: &mut Vec<PreparedShape<'a>>,
) -> Result<()> {
    let ElementKind::Crossbar { spec } = &el.kind else {
        return Ok(());
    };
    let is_vertical = spec.orientation == Orientation::Vertical;
    let cols = resolve_columns(spec, layer)?;
    let rows = collect_rows(spec, &cols, layer, row_mask, frame)?;
    if rows.is_empty() {
        return Ok(());
    }
    let effective_position = spec
        .position
        .as_ref()
        .or_else(|| layer.and_then(|l| l.position.as_ref()));
    let placements = compute_placements(
        &rows,
        cols.x,
        spec.orientation,
        effective_position,
        layer,
        eff_tf,
        frame,
    )?;
    let effective_width = spec
        .body_width
        .as_ref()
        .or_else(|| layer.and_then(|l| l.body_width.as_ref()));
    let colors = if !spec.has_inline_data() && matches!(el.fill, StyleOverride::Inherited) {
        PreparedRowColors::prepare(None, layer, layer_scales, row_mask, theme)?
    } else {
        PreparedRowColors::None
    };
    let window = PanelWindow::from_frame(el, layer, frame);
    let break_ctx = frame
        .projection
        .filter(|_| {
            eff_tf.is_pure_data_space()
                && eff_tf.get_x_axis().is_none()
                && eff_tf.get_y_axis().is_none()
        })
        .map(|p| windows::Windows::new(p, frame, is_vertical))
        .transpose()?
        .flatten();
    let default_box_stroke = Stroke::new(default_stroke_color, 1.5)?;
    let default_mid_stroke = Stroke::new(default_stroke_color, 2.0)?;

    let project_pt = |pos: f64, val: f64| -> Option<(f64, f64)> {
        if is_vertical {
            eff_tf.resolve_css((pos, val), frame)
        } else {
            eff_tf.resolve_css((val, pos), frame)
        }
    };

    for (row, placement) in rows.iter().zip(placements) {
        crate::operation::check()?;
        let label = entity_label(layer, row.index);
        let width_spec = resolve_row_width(
            effective_width,
            cols.x,
            row.index,
            placement,
            frame,
            is_vertical,
            &label,
        )?;
        let row_color = colors.color_at(row.index).unwrap_or(default_fill_color);
        let style = resolve_box_style(
            el,
            layer,
            layer_scales,
            row.index,
            row_color,
            &default_box_stroke,
            eff_tf,
            frame,
            theme,
        )?;
        let data_pos = if is_vertical {
            (row.pos, row.middle)
        } else {
            (row.middle, row.pos)
        };
        let base_meta = authored_row_meta(layer, row.index)
            .unwrap_or_else(|| ScatterPointMeta::row(row.index, None))
            .with_data_pos(Some(data_pos));

        if el.visible == Some(false) {
            if let Some(rec) = member_recorder.as_deref_mut() {
                rec.hidden_members
                    .push(crate::elements::drawn_store::HiddenMember::Selection(
                        ElementSelection::RowSlot(row.index),
                    ));
            }
            continue;
        }

        if let Some(windows) = &break_ctx {
            let middle = if spec.middle_visible == Some(false) {
                None
            } else {
                resolve_style_stroke(
                    &spec.middle_stroke,
                    Some(&default_mid_stroke),
                    eff_tf,
                    frame,
                    theme,
                )?
            };
            let ink = windows::Ink {
                body: &style,
                middle,
                fill_rule: el.fill_rule.unwrap_or(FillRule::NonZero),
                meta: &base_meta,
            };
            windows.emit(
                row,
                placement,
                width_spec,
                spec.notch_width_ratio,
                &project_pt,
                &ink,
                shapes,
            )?;
            continue;
        }

        let (pos_c, shift_px) = match placement {
            RowPlacement::Data { center, .. } => (center, 0.0),
            RowPlacement::Px {
                center, shift_px, ..
            } => (center, shift_px),
        };
        let (Some((mut c_x, mut c_y)), Some((mut u_x, mut u_y))) =
            (project_pt(pos_c, row.lower), project_pt(pos_c, row.upper))
        else {
            continue;
        };
        if is_vertical {
            c_x += shift_px;
            u_x += shift_px;
        } else {
            c_y += shift_px;
            u_y += shift_px;
        }
        let Some(half_w_px) = resolve_half_width_px(
            width_spec,
            placement,
            row.lower,
            is_vertical,
            &project_pt,
            &label,
        )?
        else {
            continue;
        };
        let mid_pt = project_pt(pos_c, row.middle).map(|(mx, my)| {
            if is_vertical {
                (mx + shift_px, my)
            } else {
                (mx, my + shift_px)
            }
        });
        let notch_vals = row.notch.and_then(|(nlo, nhi)| {
            let a = project_pt(pos_c, nlo)?;
            let b = project_pt(pos_c, nhi)?;
            Some(if is_vertical { (a.1, b.1) } else { (a.0, b.0) })
        });
        let waist_half_w = if notch_vals.is_some() && mid_pt.is_some() {
            half_w_px * spec.notch_width_ratio
        } else {
            half_w_px
        };
        let (center_px, lo_px, hi_px, mid_val_px) = if is_vertical {
            (c_x, c_y, u_y, mid_pt.map(|p| p.1))
        } else {
            (c_y, c_x, u_x, mid_pt.map(|p| p.0))
        };
        let box_path = build_box_path(
            is_vertical,
            center_px,
            lo_px,
            hi_px,
            half_w_px,
            waist_half_w,
            notch_vals,
            mid_val_px,
        )?;
        if window.overlaps_bounds(box_path.bounds()) {
            shapes.push(PreparedShape {
                path_css: ShapePath::Plain(box_path),
                base_fill: style.fill,
                base_stroke: style.stroke,
                fill_rule: el.fill_rule.unwrap_or(FillRule::NonZero),
                member: Some(base_meta.clone().with_role(ElementRole::BoxBody)),
            });
        }
        if spec.middle_visible != Some(false) {
            if let Some((mx, my)) = mid_pt {
                if window.contains_middle(is_vertical, mx, my, waist_half_w) {
                    let mid_path = build_middle_path(is_vertical, mx, my, waist_half_w)?;
                    let mid_stroke = resolve_style_stroke(
                        &spec.middle_stroke,
                        Some(&default_mid_stroke),
                        eff_tf,
                        frame,
                        theme,
                    )?;
                    if mid_stroke.is_some() {
                        shapes.push(PreparedShape {
                            path_css: ShapePath::Plain(mid_path),
                            base_fill: None,
                            base_stroke: mid_stroke,
                            fill_rule: FillRule::NonZero,
                            member: Some(base_meta.with_role(ElementRole::MiddleLine)),
                        });
                    }
                }
            }
        }
    }
    Ok(())
}
