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
use crate::{Color, Result};

use geometry::{resolve_box_style, BoxStyle};
use layout::{compute_placements, resolve_row_width, RowPlacement, WidthSpec};
use validate::{collect_rows, entity_label, resolve_columns, CrossbarRow};

fn native_projection<'a>(eff_tf: &Transform2D, frame: &FrameContext<'a>) -> Option<&'a Projection> {
    frame.projection.filter(|proj| {
        eff_tf.is_pure_data_space()
            && eff_tf.get_x_axis().is_none()
            && eff_tf.get_y_axis().is_none()
            && eff_tf.before_affines().is_empty()
            && eff_tf.after_affines().is_empty()
            && !proj.has_custom_coordinates()
    })
}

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
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "resolve authored crossbar roles, bindings and styles in the owning frame"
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
    let projection = native_projection(eff_tf, frame);
    let windows = windows::Windows::new(projection, frame, is_vertical, window)?;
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
            &label,
            &project_pt,
            &ink,
            shapes,
        )?;
    }
    Ok(())
}
