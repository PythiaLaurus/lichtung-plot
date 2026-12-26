//! Native 2D rendering for `ElementKind::Crossbar` (`BoxBody` + `MiddleLine`).
//!
//! Draws each supplied `(x, lower, middle, upper)` entity directly without
//! estimating medians, whiskers, or outliers. Supports vertical and horizontal
//! orientations, explicit paired notches, `MarkWidth` (slot/data/duration/px),
//! `Position::dodge()`, independent `BoxBody` and `MiddleLine` styling/editing,
//! and exact viewport clipping (never moving a clipped middle line to a window edge).

use std::collections::HashMap;

use super::{
    authored_row_meta, axis_coord, paint_mapping, resolve_paint, resolve_style_stroke,
    AuthoredLayer, AuthoredLayerScaleContext, Element, ElementKind, FrameContext, Path2D,
    PreparedRowColors, PreparedShape, ResolvedTheme, ShapePath, Transform2D,
};
use crate::coordinates::{DataClip, Orientation};
use crate::data::{AxisValues, QuantityValues};
use crate::elements::{ElementRole, ElementSelection};
use crate::plots::{MarkWidth, PositionKind, WidthUnit};
use crate::style::{FillRule, Stroke, StyleOverride};
use crate::{Color, Error, NumericValues, Result};

const DEFAULT_SLOT_FRACTION: f64 = 0.8;

fn entity_label(layer: Option<&AuthoredLayer>, row: usize) -> String {
    if let Some(id) = layer
        .and_then(|l| l.source_rows.as_ref())
        .and_then(|sr| sr.get(row))
    {
        format!("entity {id} (row {row})")
    } else {
        format!("row {row}")
    }
}

fn is_categorical_axis(x: &AxisValues) -> bool {
    matches!(x, AxisValues::Category(_) | AxisValues::Keys(_))
}

fn is_temporal_axis(x: &AxisValues) -> bool {
    matches!(
        x,
        AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_)
    )
}

fn compute_base_slot(x: &AxisValues, positions: &[f64]) -> f64 {
    if is_categorical_axis(x) {
        return 1.0;
    }
    let mut unique: Vec<f64> = positions
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .collect();
    unique.sort_by(f64::total_cmp);
    unique.dedup_by(|a, b| (*a - *b).abs() <= 1e-12);
    if unique.len() < 2 {
        return 1.0;
    }
    let mut min_diff = f64::INFINITY;
    for pair in unique.windows(2) {
        let d = pair[1] - pair[0];
        if d > 1e-12 && d < min_diff {
            min_diff = d;
        }
    }
    if min_diff.is_finite() {
        min_diff
    } else {
        1.0
    }
}

fn width_value_at(
    mw: &MarkWidth,
    row: usize,
    label: &str,
) -> Result<(f64, Option<crate::units::Unit>)> {
    let unit = mw.get_unit();
    match mw.get_value() {
        QuantityValues::Scalar(v) => match (unit, v) {
            (WidthUnit::Duration, crate::coordinates::AxisValue::Duration(d)) => {
                let ns = d.nanoseconds();
                if ns <= 0 {
                    return Err(Error::Data(
                        format!(
                            "crossbar {label}: duration body_width must be positive [role: body_width]"
                        )
                        .into(),
                    ));
                }
                #[expect(clippy::cast_precision_loss, reason = "duration nanoseconds to seconds")]
                Ok((ns as f64 / 1e9, None))
            }
            (_, crate::coordinates::AxisValue::Numeric(n)) => {
                if !n.is_finite() || *n <= 0.0 {
                    return Err(Error::Data(
                        format!(
                            "crossbar {label}: body_width must be positive and finite [role: body_width]"
                        )
                        .into(),
                    ));
                }
                Ok((*n, None))
            }
            _ => Err(Error::Data(
                format!(
                    "crossbar {label}: incompatible scalar value for {} body_width [role: body_width]",
                    unit.name()
                )
                .into(),
            )),
        },
        QuantityValues::Vector(vec) => match (unit, vec) {
            (WidthUnit::Duration, AxisValues::Duration(dv)) => {
                let d = dv.get(row).flatten().ok_or_else(|| {
                    Error::Data(
                        format!(
                            "crossbar {label}: missing duration body_width [role: body_width]"
                        )
                        .into(),
                    )
                })?;
                let ns = d.nanoseconds();
                if ns <= 0 {
                    return Err(Error::Data(
                        format!(
                            "crossbar {label}: duration body_width must be positive [role: body_width]"
                        )
                        .into(),
                    ));
                }
                #[expect(clippy::cast_precision_loss, reason = "duration nanoseconds to seconds")]
                Ok((ns as f64 / 1e9, None))
            }
            (_, AxisValues::Numeric(nv)) => {
                let n = nv.get(row).flatten().ok_or_else(|| {
                    Error::Data(
                        format!("crossbar {label}: missing body_width [role: body_width]").into(),
                    )
                })?;
                if !n.is_finite() || n <= 0.0 {
                    return Err(Error::Data(
                        format!(
                            "crossbar {label}: body_width must be positive and finite [role: body_width]"
                        )
                        .into(),
                    ));
                }
                Ok((n, nv.get_unit().cloned()))
            }
            _ => Err(Error::Data(
                format!(
                    "crossbar {label}: incompatible vector type for {} body_width [role: body_width]",
                    unit.name()
                )
                .into(),
            )),
        },
        _ => Err(Error::Data(
            format!(
                "crossbar {label}: unsupported body_width value shape [role: body_width]"
            )
            .into(),
        )),
    }
}

enum WidthSpec {
    Data(f64),
    Px(f64),
}

fn resolve_row_width(
    mw: Option<&MarkWidth>,
    x: &AxisValues,
    row: usize,
    subslot: f64,
    dodged: bool,
    label: &str,
) -> Result<WidthSpec> {
    let Some(mw) = mw else {
        return Ok(WidthSpec::Data(DEFAULT_SLOT_FRACTION * subslot));
    };
    let (val, val_unit) = width_value_at(mw, row, label)?;
    match mw.get_unit() {
        WidthUnit::Slot => {
            if dodged && val > 1.0 + 1e-9 {
                return Err(Error::Data(
                    format!(
                        "crossbar {label}: slot body_width {val} exceeds dodged slot capacity 1.0 [role: body_width]"
                    )
                    .into(),
                ));
            }
            Ok(WidthSpec::Data(val * subslot))
        }
        WidthUnit::Data => {
            if !matches!(x, AxisValues::Numeric(_)) {
                return Err(Error::Data(
                    format!(
                        "crossbar {label}: data body_width requires a numeric position axis [role: body_width]"
                    )
                    .into(),
                ));
            }
            let w = if let (Some(from), Some(to)) = (
                val_unit.as_ref(),
                x.as_numeric().and_then(NumericValues::get_unit),
            ) {
                let from_d = from.difference().map_err(|e| {
                    e.with_prefix(&format!("crossbar {label} body_width [role: body_width]"))
                })?;
                let to_d = to.difference().map_err(|e| {
                    e.with_prefix(&format!("crossbar {label} body_width [role: body_width]"))
                })?;
                from_d
                    .converter_in(&to_d, None)
                    .map_err(|e| {
                        e.with_prefix(&format!("crossbar {label} body_width [role: body_width]"))
                    })?
                    .convert(val)
                    .map_err(|e| {
                        e.with_prefix(&format!("crossbar {label} body_width [role: body_width]"))
                    })?
            } else {
                val
            };
            if dodged && w > subslot + 1e-9 {
                return Err(Error::Data(
                    format!(
                        "crossbar {label}: data body_width {w} exceeds dodged slot width {subslot} [role: body_width]"
                    )
                    .into(),
                ));
            }
            Ok(WidthSpec::Data(w))
        }
        WidthUnit::Duration => {
            if !is_temporal_axis(x) {
                return Err(Error::Data(
                    format!(
                        "crossbar {label}: duration body_width requires a temporal position axis [role: body_width]"
                    )
                    .into(),
                ));
            }
            // Temporal axes in FrameContext use days for Date, seconds for Instant/Duration.
            let w = match x {
                AxisValues::Date(_) => val / 86_400.0,
                _ => val,
            };
            if dodged && w > subslot + 1e-9 {
                return Err(Error::Data(
                    format!(
                        "crossbar {label}: duration body_width exceeds dodged slot width [role: body_width]"
                    )
                    .into(),
                ));
            }
            Ok(WidthSpec::Data(w))
        }
        WidthUnit::Px => Ok(WidthSpec::Px(val)),
    }
}

struct CrossbarRow {
    index: usize,
    pos: f64,
    lower: f64,
    middle: f64,
    upper: f64,
    notch: Option<(f64, f64)>,
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "crossbar preparation integrates bindings, dodge slots, notches, edits, and clipping"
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
    let (x, lower, middle, upper, notch_lower, notch_upper) = if spec.has_inline_data() {
        spec.validate_inline_lengths()?;
        (
            spec.x.as_ref().expect("inline x"),
            spec.lower.as_ref().expect("inline lower"),
            spec.middle.as_ref().expect("inline middle"),
            spec.upper.as_ref().expect("inline upper"),
            spec.notch_lower.as_ref(),
            spec.notch_upper.as_ref(),
        )
    } else {
        let l = layer.ok_or_else(|| {
            Error::Data(
                "crossbar template requires an owning Layer with bound x, lower, middle, upper"
                    .into(),
            )
        })?;
        let x =
            l.x.as_ref()
                .ok_or_else(|| Error::Data("crossbar missing required role `x`".into()))?;
        let lower = l
            .lower
            .as_ref()
            .ok_or_else(|| Error::Data("crossbar missing required role `lower`".into()))?;
        let middle = l
            .middle
            .as_ref()
            .ok_or_else(|| Error::Data("crossbar missing required role `middle`".into()))?;
        let upper = l
            .upper
            .as_ref()
            .ok_or_else(|| Error::Data("crossbar missing required role `upper`".into()))?;
        if l.notch_lower.is_some() != l.notch_upper.is_some() {
            let missing = if l.notch_lower.is_none() {
                "notch_lower"
            } else {
                "notch_upper"
            };
            return Err(Error::Data(
                format!(
                    "crossbar notches require both notch_lower and notch_upper (missing role `{missing}`)"
                )
                .into(),
            ));
        }
        (
            x,
            lower,
            middle,
            upper,
            l.notch_lower.as_ref(),
            l.notch_upper.as_ref(),
        )
    };

    let n = x.len();
    let mut rows = Vec::with_capacity(n);
    for i in 0..n {
        if row_mask.is_some_and(|m| !m.get(i).copied().unwrap_or(false)) {
            continue;
        }
        let label = entity_label(layer, i);
        let pos = axis_coord(x, i, frame, is_vertical);
        let lo = lower.get(i).flatten();
        let mid = middle.get(i).flatten();
        let hi = upper.get(i).flatten();
        if pos.is_none() && lo.is_none() && mid.is_none() && hi.is_none() {
            continue;
        }
        let Some(pos) = pos else {
            continue;
        };
        let lo = lo.ok_or_else(|| {
            Error::Data(format!("crossbar {label}: missing value for role `lower`").into())
        })?;
        let mid = mid.ok_or_else(|| {
            Error::Data(format!("crossbar {label}: missing value for role `middle`").into())
        })?;
        let hi = hi.ok_or_else(|| {
            Error::Data(format!("crossbar {label}: missing value for role `upper`").into())
        })?;
        for (role, v) in [("lower", lo), ("middle", mid), ("upper", hi)] {
            if !v.is_finite() {
                return Err(Error::Data(
                    format!("crossbar {label}: non-finite value {v} for role `{role}`").into(),
                ));
            }
        }
        if lo > hi {
            return Err(Error::Data(
                format!(
                    "crossbar {label}: lower ({lo}) exceeds upper ({hi}) [roles: lower, upper]"
                )
                .into(),
            ));
        }
        if mid < lo || mid > hi {
            return Err(Error::Data(
                format!(
                    "crossbar {label}: middle ({mid}) is outside [lower={lo}, upper={hi}] [roles: middle, lower, upper]"
                )
                .into(),
            ));
        }
        let notch = if spec.notches_enabled {
            match (notch_lower, notch_upper) {
                (Some(nlo_col), Some(nhi_col)) => {
                    let nlo = nlo_col.get(i).flatten();
                    let nhi = nhi_col.get(i).flatten();
                    match (nlo, nhi) {
                        (None, None) => None,
                        (Some(_), None) => {
                            return Err(Error::Data(
                                format!(
                                    "crossbar {label}: notch_lower supplied without notch_upper [role: notch_upper]"
                                )
                                .into(),
                            ));
                        }
                        (None, Some(_)) => {
                            return Err(Error::Data(
                                format!(
                                    "crossbar {label}: notch_upper supplied without notch_lower [role: notch_lower]"
                                )
                                .into(),
                            ));
                        }
                        (Some(a), Some(b)) => {
                            if !a.is_finite() || !b.is_finite() {
                                return Err(Error::Data(
                                    format!(
                                        "crossbar {label}: non-finite notch bounds [roles: notch_lower, notch_upper]"
                                    )
                                    .into(),
                                ));
                            }
                            if a > b {
                                return Err(Error::Data(
                                    format!(
                                        "crossbar {label}: notch_lower ({a}) exceeds notch_upper ({b}) [roles: notch_lower, notch_upper]"
                                    )
                                    .into(),
                                ));
                            }
                            Some((a, b))
                        }
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        rows.push(CrossbarRow {
            index: i,
            pos,
            lower: lo,
            middle: mid,
            upper: hi,
            notch,
        });
    }

    if rows.is_empty() {
        return Ok(());
    }

    let positions: Vec<f64> = rows.iter().map(|r| r.pos).collect();
    let base_slot = compute_base_slot(x, &positions);

    let effective_position = spec
        .position
        .as_ref()
        .or_else(|| layer.and_then(|l| l.position.as_ref()));
    let dodge_step = effective_position.and_then(|p| {
        p.steps()
            .iter()
            .find(|s| matches!(s.kind(), PositionKind::Dodge | PositionKind::JitterDodge))
    });

    // Compute per-row dodge (offset, subslot).
    let mut dodge_info: Vec<(f64, f64)> = vec![(0.0, base_slot); rows.len()];
    let dodged = dodge_step.is_some();
    if let Some(step) = dodge_step {
        let group_col = layer
            .and_then(|l| l.group.as_ref().or(l.hue.as_ref()))
            .ok_or_else(|| {
                Error::Data("crossbar dodge requires a bound group or hue column".into())
            })?;
        let mut group_order: HashMap<String, usize> = HashMap::new();
        let mut row_groups: Vec<usize> = Vec::with_capacity(rows.len());
        for r in &rows {
            let key = group_col
                .get(r.index)
                .flatten()
                .ok_or_else(|| {
                    Error::Data(
                        format!(
                            "crossbar {}: missing group/hue key for dodge",
                            entity_label(layer, r.index)
                        )
                        .into(),
                    )
                })?
                .to_owned();
            let next_id = group_order.len();
            let gid = *group_order.entry(key).or_insert(next_id);
            row_groups.push(gid);
        }
        let total_groups = group_order.len().max(1);
        let dodge_slot_frac = match step.offsets()[usize::from(!is_vertical)].or(step.offsets()[0])
        {
            Some(crate::plots::PositionOffset::Slot(v)) => v,
            _ => 0.8,
        };
        let span = dodge_slot_frac * base_slot;
        if step.is_compact() {
            let mut per_anchor: HashMap<u64, Vec<usize>> = HashMap::new();
            for (ri, r) in rows.iter().enumerate() {
                let bits = if r.pos == 0.0 { 0.0_f64 } else { r.pos }.to_bits();
                let list = per_anchor.entry(bits).or_default();
                let g = row_groups[ri];
                if !list.contains(&g) {
                    list.push(g);
                }
            }
            for list in per_anchor.values_mut() {
                list.sort_unstable();
            }
            for (ri, r) in rows.iter().enumerate() {
                let bits = if r.pos == 0.0 { 0.0_f64 } else { r.pos }.to_bits();
                let present = &per_anchor[&bits];
                let count = present.len().max(1);
                let g_idx = present
                    .iter()
                    .position(|&g| g == row_groups[ri])
                    .unwrap_or(0);
                let subslot = span / (count as f64);
                let offset = ((g_idx as f64) - 0.5 * ((count - 1) as f64)) * subslot;
                dodge_info[ri] = (offset, subslot);
            }
        } else {
            let subslot = span / (total_groups as f64);
            for (ri, &g_idx) in row_groups.iter().enumerate() {
                let offset = ((g_idx as f64) - 0.5 * ((total_groups - 1) as f64)) * subslot;
                dodge_info[ri] = (offset, subslot);
            }
        }
    }

    let effective_width = spec
        .body_width
        .as_ref()
        .or_else(|| layer.and_then(|l| l.body_width.as_ref()));

    let colors = if !spec.has_inline_data() && matches!(el.fill, StyleOverride::Inherited) {
        PreparedRowColors::prepare(None, layer, layer_scales, row_mask, theme)?
    } else {
        PreparedRowColors::None
    };

    let eff_clip = el.clip.as_ref().or_else(|| layer.map(|l| &l.clip));
    let clip_to_panel = eff_clip.is_none_or(|c| matches!(c, DataClip::Panel));
    let px_left = frame.panel_left;
    let px_right = frame.panel_left + frame.panel_width;
    let px_top = frame.panel_top;
    let px_bottom = frame.panel_top + frame.panel_height;

    let default_box_stroke = Stroke::new(default_stroke_color, 1.5)?;
    let default_mid_stroke = Stroke::new(default_stroke_color, 2.0)?;

    for (ri, row) in rows.iter().enumerate() {
        let label = entity_label(layer, row.index);
        let (offset, subslot) = dodge_info[ri];
        let pos_c = row.pos + offset;
        let width_spec = resolve_row_width(effective_width, x, row.index, subslot, dodged, &label)?;

        let project_pt = |pos: f64, val: f64| -> Option<(f64, f64)> {
            if is_vertical {
                eff_tf.resolve_css((pos, val), frame)
            } else {
                eff_tf.resolve_css((val, pos), frame)
            }
        };

        // Compute screen-space center & half-width on the position axis.
        let Some((c_x, c_y)) = project_pt(pos_c, row.lower) else {
            continue;
        };
        let Some((u_x, u_y)) = project_pt(pos_c, row.upper) else {
            continue;
        };
        let half_w_px = match width_spec {
            WidthSpec::Data(w) => {
                let hw = 0.5 * w;
                let (Some((p0x, p0y)), Some((p1x, p1y))) = (
                    project_pt(pos_c - hw, row.lower),
                    project_pt(pos_c + hw, row.lower),
                ) else {
                    continue;
                };
                if is_vertical {
                    0.5 * (p1x - p0x).abs()
                } else {
                    0.5 * (p1y - p0y).abs()
                }
            }
            WidthSpec::Px(w_px) => {
                if dodged {
                    let sh = 0.5 * subslot;
                    if let (Some((s0x, s0y)), Some((s1x, s1y))) = (
                        project_pt(pos_c - sh, row.lower),
                        project_pt(pos_c + sh, row.lower),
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
                0.5 * w_px
            }
        };

        let row_color = colors.color_at(row.index).unwrap_or(default_fill_color);

        // Apply paint mappings if present on the element.
        let mut box_fill = match &el.fill {
            StyleOverride::Disabled => None,
            StyleOverride::Set(p) => Some(resolve_paint(p, eff_tf, frame, theme)?),
            StyleOverride::Inherited => {
                Some(crate::render::vector::CanonicalSvgPaint::Solid(row_color))
            }
        };
        let mut box_stroke =
            resolve_style_stroke(&el.stroke, Some(&default_box_stroke), eff_tf, frame, theme)?;
        if el.has_paint_mapping() {
            let (baseline, skips) = paint_mapping::ribbon_baseline(el, row_color, None);
            let fill_alpha = paint_mapping::element_fill_alpha(el);
            let stroke_alpha = paint_mapping::element_stroke_alpha(el);
            let mapped = paint_mapping::evaluate_paint_mappings(
                el,
                layer,
                layer_scales,
                row.index,
                &baseline,
                skips,
                fill_alpha,
                stroke_alpha,
            )?;
            if let Some(f) = mapped.fill {
                box_fill = Some(resolve_paint(&f, eff_tf, frame, theme)?);
            }
            if let Some(s) = mapped.stroke {
                let resolved = resolve_paint(&s, eff_tf, frame, theme)?;
                if let Some(st) = &mut box_stroke {
                    st.paint = resolved;
                }
            }
        }

        let mid_pt = project_pt(pos_c, row.middle);
        let notch_pts = row
            .notch
            .and_then(|(nlo, nhi)| Some((project_pt(pos_c, nlo)?, project_pt(pos_c, nhi)?)));

        let waist_half_w = if notch_pts.is_some() && mid_pt.is_some() {
            half_w_px * spec.notch_width_ratio
        } else {
            half_w_px
        };

        // Build BoxBody polygon in CSS coordinates.
        let box_path = if is_vertical {
            let xc = c_x;
            let y_lo = c_y;
            let y_hi = u_y;
            if let (Some(((_, y_nlo), (_, y_nhi))), Some((_, y_mid))) = (notch_pts, mid_pt) {
                Path2D::from_points(
                    [
                        (xc - half_w_px, y_lo),
                        (xc - half_w_px, y_nlo),
                        (xc - waist_half_w, y_mid),
                        (xc - half_w_px, y_nhi),
                        (xc - half_w_px, y_hi),
                        (xc + half_w_px, y_hi),
                        (xc + half_w_px, y_nhi),
                        (xc + waist_half_w, y_mid),
                        (xc + half_w_px, y_nlo),
                        (xc + half_w_px, y_lo),
                    ],
                    true,
                )?
            } else {
                Path2D::from_points(
                    [
                        (xc - half_w_px, y_lo),
                        (xc - half_w_px, y_hi),
                        (xc + half_w_px, y_hi),
                        (xc + half_w_px, y_lo),
                    ],
                    true,
                )?
            }
        } else {
            let yc = c_y;
            let x_lo = c_x;
            let x_hi = u_x;
            if let (Some(((x_nlo, _), (x_nhi, _))), Some((x_mid, _))) = (notch_pts, mid_pt) {
                Path2D::from_points(
                    [
                        (x_lo, yc - half_w_px),
                        (x_nlo, yc - half_w_px),
                        (x_mid, yc - waist_half_w),
                        (x_nhi, yc - half_w_px),
                        (x_hi, yc - half_w_px),
                        (x_hi, yc + half_w_px),
                        (x_nhi, yc + half_w_px),
                        (x_mid, yc + waist_half_w),
                        (x_nlo, yc + half_w_px),
                        (x_lo, yc + half_w_px),
                    ],
                    true,
                )?
            } else {
                Path2D::from_points(
                    [
                        (x_lo, yc - half_w_px),
                        (x_hi, yc - half_w_px),
                        (x_hi, yc + half_w_px),
                        (x_lo, yc + half_w_px),
                    ],
                    true,
                )?
            }
        };

        let box_visible = !clip_to_panel
            || box_path.bounds().is_some_and(|(bx0, by0, bx1, by1)| {
                bx1 >= px_left - 1e-6
                    && bx0 <= px_right + 1e-6
                    && by1 >= px_top - 1e-6
                    && by0 <= px_bottom + 1e-6
            });

        let data_pos = if is_vertical {
            (row.pos, row.middle)
        } else {
            (row.middle, row.pos)
        };
        let base_meta = authored_row_meta(layer, row.index)
            .unwrap_or_else(|| crate::elements::drawn_store::ScatterPointMeta::row(row.index, None))
            .with_data_pos(Some(data_pos));

        if el.visible != Some(false) && box_visible {
            shapes.push(PreparedShape {
                path_css: ShapePath::Plain(box_path),
                base_fill: box_fill,
                base_stroke: box_stroke,
                fill_rule: el.fill_rule.unwrap_or(FillRule::NonZero),
                member: Some(base_meta.clone().with_role(ElementRole::BoxBody)),
            });
        } else if el.visible == Some(false) {
            if let Some(rec) = member_recorder.as_deref_mut() {
                rec.hidden_members
                    .push(crate::elements::drawn_store::HiddenMember::Selection(
                        ElementSelection::RowSlot(row.index),
                    ));
            }
        }

        // Emit MiddleLine ONLY if middle projects inside the visible window (never fabricate at window edge).
        if spec.middle_visible != Some(false) && el.visible != Some(false) {
            if let Some((mx, my)) = mid_pt {
                let mid_in_window = if !clip_to_panel {
                    true
                } else if is_vertical {
                    my >= px_top - 1e-6
                        && my <= px_bottom + 1e-6
                        && (mx + waist_half_w) >= px_left - 1e-6
                        && (mx - waist_half_w) <= px_right + 1e-6
                } else {
                    mx >= px_left - 1e-6
                        && mx <= px_right + 1e-6
                        && (my + waist_half_w) >= px_top - 1e-6
                        && (my - waist_half_w) <= px_bottom + 1e-6
                };
                if mid_in_window {
                    let mid_path = if is_vertical {
                        Path2D::from_points(
                            [(mx - waist_half_w, my), (mx + waist_half_w, my)],
                            false,
                        )?
                    } else {
                        Path2D::from_points(
                            [(mx, my - waist_half_w), (mx, my + waist_half_w)],
                            false,
                        )?
                    };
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
