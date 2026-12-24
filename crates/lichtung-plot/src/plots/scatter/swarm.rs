//! Final-projection collision placement for Scatter swarm steps.

use super::super::beeswarm::packing::{self, PackInput, Placement};
use crate::layout::fit::{FitKind, FitScope, PlanError};
use crate::layout::{PanelPath, PixelRect};
use crate::style::{PathEffect, PointShape, Stroke, StyleOverride};
use crate::Error;

pub(super) fn quanta_to_px(value: i64) -> f64 {
    value as f64 / 1024.0
}

fn px_to_quanta(value: f64) -> Result<i64, Error> {
    crate::layout::kernel::nearest_spatial_quanta(value)
}

/// Conservative radial extent of a built-in marker, including the built-in
/// stroke of stroke-only shapes and any effective outer stroke.
pub(super) fn builtin_marker_outer_radius(
    shape: &PointShape,
    radius: f64,
    stroke_width: f64,
) -> Option<f64> {
    if !radius.is_finite() || radius <= 0.0 || !stroke_width.is_finite() || stroke_width < 0.0 {
        return None;
    }
    let stroke_width = if shape.is_stroke_only() {
        stroke_width.max(PointShape::builtin_stroke_width(radius))
    } else {
        stroke_width
    };
    let half = 0.5 * stroke_width;
    Some(match shape {
        PointShape::Circle | PointShape::Plus | PointShape::Cross | PointShape::Asterisk => {
            radius + half
        }
        PointShape::Square => {
            (PointShape::FILLED_SQUARE_HALF_SIDE_SCALE * radius + half) * std::f64::consts::SQRT_2
        }
        PointShape::Diamond => {
            PointShape::FILLED_DIAMOND_AXIAL_SCALE * radius + half * std::f64::consts::SQRT_2
        }
        PointShape::TriangleUp | PointShape::TriangleDown => {
            PointShape::FILLED_TRIANGLE_CIRCUMRADIUS_SCALE * radius + stroke_width
        }
        PointShape::HollowCircle => PointShape::hollow_circle_centerline_radius(radius) + half,
        PointShape::HollowSquare => {
            (PointShape::hollow_square_half_side(radius) + half) * std::f64::consts::SQRT_2
        }
        PointShape::HollowDiamond => {
            PointShape::hollow_diamond_axial(radius)
                + stroke_width * std::f64::consts::FRAC_1_SQRT_2
        }
        PointShape::HollowTriangleUp => {
            PointShape::hollow_triangle_up_circumradius(radius) + stroke_width
        }
        PointShape::Path(_) => return None,
    })
}

/// Resolve the actual visible outer stroke width and miter limit.
pub(super) fn outline_ink_stroke(
    outline_override: &StyleOverride<Stroke>,
    default_outline: Option<(crate::Color, f64)>,
) -> (f64, f64) {
    match outline_override {
        StyleOverride::Disabled => (0.0, 1.0),
        StyleOverride::Set(stroke) => {
            if stroke.is_invisible() {
                (0.0, 1.0)
            } else {
                (stroke.get_width(), stroke.get_miter_limit().max(1.0))
            }
        }
        StyleOverride::Inherited => default_outline
            .filter(|(color, width)| color.get_alpha() > 0.0 && *width > 0.0)
            .map_or((0.0, 1.0), |(_, width)| (width, 4.0)),
    }
}

/// Conservative radial extent of one effective point glyph. Stroke-only
/// built-ins always cover their built-in stroke, custom paths use their real
/// transformed bounds, and visible path effects include their offsets and
/// stroke miter reach.
pub(super) fn glyph_radius(
    shape: &PointShape,
    radius: f64,
    stroke_width: f64,
    stroke_miter_limit: f64,
    effects: &[PathEffect],
    area_scaled: bool,
    rotation: Option<f64>,
) -> Result<i64, Error> {
    if !radius.is_finite()
        || radius <= 0.0
        || !stroke_width.is_finite()
        || stroke_width < 0.0
        || !stroke_miter_limit.is_finite()
        || stroke_miter_limit < 1.0
    {
        return Err(Error::Render(
            "swarm glyph radius and stroke must be finite and non-negative".into(),
        ));
    }
    let base_outer = if let Some(outer) = builtin_marker_outer_radius(shape, radius, stroke_width) {
        outer
    } else {
        let path = crate::orchestrator::elements_draw::build_marker_path_css(
            shape,
            0.0,
            0.0,
            radius,
            area_scaled,
            rotation,
        )?;
        let (min_x, min_y, max_x, max_y) = path.bounds().ok_or_else(|| {
            Error::Render("custom point marker shape has no measurable ink bounds".into())
        })?;
        let extent_x = min_x.abs().max(max_x.abs());
        let extent_y = min_y.abs().max(max_y.abs());
        extent_x.hypot(extent_y) + 0.5 * stroke_width * stroke_miter_limit.max(1.0)
    };
    let mut effect_extra = 0.0_f64;
    for effect in effects {
        let (offset, reach) = match effect {
            PathEffect::Normal => continue,
            PathEffect::Shadow { color, offset } => {
                if color.get_alpha() <= 0.0 {
                    continue;
                }
                (*offset, 0.0)
            }
            PathEffect::Stroke { stroke, offset } => {
                if stroke.is_invisible() {
                    continue;
                }
                (
                    *offset,
                    0.5 * stroke.get_width() * stroke.get_miter_limit().max(1.0),
                )
            }
            PathEffect::Paint {
                fill,
                stroke,
                offset,
            } => {
                let fill_visible = fill
                    .as_ref()
                    .is_some_and(|paint| !paint.is_fully_transparent());
                let stroke = stroke.as_ref().filter(|stroke| !stroke.is_invisible());
                if !fill_visible && stroke.is_none() {
                    continue;
                }
                (
                    *offset,
                    stroke.map_or(0.0, |stroke| {
                        0.5 * stroke.get_width() * stroke.get_miter_limit().max(1.0)
                    }),
                )
            }
        };
        effect_extra = effect_extra.max(offset.0.hypot(offset.1) + reach);
    }
    packing::radius_quanta(base_outer + effect_extra)
}

pub(super) fn collision_radius(
    shape: &PointShape,
    radius: f64,
    outline_override: &StyleOverride<Stroke>,
    default_outline: Option<(crate::Color, f64)>,
    effects: &[PathEffect],
    area_scaled: bool,
    rotation: Option<f64>,
) -> Result<i64, Error> {
    let (stroke_width, miter_limit) = outline_ink_stroke(outline_override, default_outline);
    glyph_radius(
        shape,
        radius,
        stroke_width,
        miter_limit,
        effects,
        area_scaled,
        rotation,
    )
}

fn along_of(input: &PackInput, placement: &Placement) -> i128 {
    i128::from(input.start) + i128::from(placement.offset)
}

fn filled<T: Copy>(len: usize, value: T) -> Result<Vec<T>, Error> {
    let mut values = Vec::new();
    crate::data::source::reserve_source(&mut values, len)?;
    for _ in 0..len {
        crate::operation::check()?;
        crate::data::source::push_source(&mut values, value)?;
    }
    Ok(values)
}

fn component_extent(
    inputs: &[PackInput],
    placements: &[Placement],
    component: &[usize],
) -> (i128, i128) {
    let mut min_extent = i128::MAX;
    let mut max_extent = i128::MIN;
    for &index in component {
        let along = along_of(&inputs[index], &placements[index]);
        let radius = i128::from(inputs[index].radius);
        min_extent = min_extent.min(along - radius);
        max_extent = max_extent.max(along + radius);
    }
    (min_extent, max_extent)
}

fn fit_failure(
    scope: &FitScope,
    panel_path: &PanelPath,
    axis: &str,
    required: f64,
    available: f64,
) -> PlanError {
    scope
        .failure(
            FitKind::SpecializedGeometry,
            format!(
                "Scatter swarm along {axis} requires {required:.2} CSS px in panel {panel_path:?}, but the panel provides {available:.2} CSS px; increase the plot size or select another position"
            ),
        )
        .into()
}

#[expect(
    clippy::too_many_lines,
    reason = "computes forbidden boundary shift intervals for one collision component"
)]
fn boundary_shift(
    inputs: &[PackInput],
    placements: &[Placement],
    component: &[usize],
    panel_lo: i128,
    panel_hi: i128,
    overflow_left: bool,
) -> Result<Option<i64>, Error> {
    let (min_extent, max_extent) = component_extent(inputs, placements, component);
    let delta_min = panel_lo
        .checked_sub(min_extent)
        .ok_or_else(|| Error::Render("swarm boundary shift overflow".into()))?;
    let delta_max = panel_hi
        .checked_sub(max_extent)
        .ok_or_else(|| Error::Render("swarm boundary shift overflow".into()))?;
    if delta_min > delta_max {
        return Ok(None);
    }
    let mut member = filled(inputs.len(), false)?;
    for &index in component {
        member[index] = true;
    }
    let mut forbidden: Vec<(i128, i128)> = Vec::new();
    for &index in component {
        crate::operation::check()?;
        let along_i = along_of(&inputs[index], &placements[index]);
        let fixed_i = i128::from(inputs[index].fixed);
        for (other_index, (other_input, other_placement)) in
            inputs.iter().zip(placements).enumerate()
        {
            crate::operation::check()?;
            if member[other_index] {
                continue;
            }
            let sum = inputs[index]
                .radius
                .checked_add(other_input.radius)
                .ok_or_else(|| Error::Render("swarm collision radius overflow".into()))?;
            let df = fixed_i - i128::from(other_input.fixed);
            let Some(distance) = packing::tangent_distance(sum, df)? else {
                continue;
            };
            let max_abs = i128::from(distance) - 1;
            let center = along_of(other_input, other_placement)
                .checked_sub(along_i)
                .ok_or_else(|| Error::Render("swarm boundary shift overflow".into()))?;
            let start = center
                .checked_sub(max_abs)
                .ok_or_else(|| Error::Render("swarm boundary shift overflow".into()))?
                .max(delta_min);
            let end = center
                .checked_add(max_abs)
                .ok_or_else(|| Error::Render("swarm boundary shift overflow".into()))?
                .min(delta_max);
            if start <= end {
                crate::data::source::push_source(&mut forbidden, (start, end))?;
            }
        }
    }
    if forbidden.is_empty() {
        let delta = if overflow_left { delta_min } else { delta_max };
        return i64::try_from(delta)
            .map(Some)
            .map_err(|_| Error::Render("swarm boundary shift overflow".into()));
    }
    crate::data::source::sort_source_by(&mut forbidden, Ord::cmp)?;
    let mut merged: Vec<(i128, i128)> = Vec::new();
    for (start, end) in forbidden {
        crate::operation::check()?;
        if let Some(last) = merged.last_mut() {
            if start <= last.1.saturating_add(1) {
                last.1 = last.1.max(end);
                continue;
            }
        }
        crate::data::source::push_source(&mut merged, (start, end))?;
    }
    if overflow_left {
        let mut cursor = delta_min;
        for (start, end) in &merged {
            if *end < cursor {
                continue;
            }
            if *start > cursor {
                break;
            }
            cursor = end
                .checked_add(1)
                .ok_or_else(|| Error::Render("swarm boundary shift overflow".into()))?;
            if cursor > delta_max {
                break;
            }
        }
        if cursor <= delta_max {
            return i64::try_from(cursor)
                .map(Some)
                .map_err(|_| Error::Render("swarm boundary shift overflow".into()));
        }
    } else {
        let mut cursor = delta_max;
        for (start, end) in merged.iter().rev() {
            if *start > cursor {
                continue;
            }
            if *end < cursor {
                break;
            }
            cursor = start
                .checked_sub(1)
                .ok_or_else(|| Error::Render("swarm boundary shift overflow".into()))?;
            if cursor < delta_min {
                break;
            }
        }
        if cursor >= delta_min {
            return i64::try_from(cursor)
                .map(Some)
                .map_err(|_| Error::Render("swarm boundary shift overflow".into()));
        }
    }
    Ok(None)
}

/// Pack one projected step. During sizing return the required extent even
/// when the provisional panel is too small to place a whole component.
pub(super) fn place(
    marks: &mut [super::projected::Mark<'_>],
    panel: PixelRect,
    panel_path: &PanelPath,
    scope: Option<&FitScope>,
    physical: usize,
    axis: &str,
) -> Result<f64, PlanError> {
    let (panel_min, panel_max) = if physical == 0 {
        (panel.x0, panel.x1)
    } else {
        (panel.y0, panel.y1)
    };
    let panel_lo = i128::from(crate::layout::kernel::ceil_spatial_quanta(panel_min)?);
    let panel_hi = -i128::from(crate::layout::kernel::ceil_spatial_quanta(-panel_max)?);
    let mut participating =
        crate::data::source::collect_source(marks.iter().enumerate().filter_map(|(i, m)| {
            let [x, y] = m.current;
            (x >= panel.x0 && x <= panel.x1 && y >= panel.y0 && y <= panel.y1).then_some(Ok(i))
        }))?;
    if participating.len() < 2 {
        return Ok(0.);
    }
    let order = |i: usize| (marks[i].point.alpha.source_row, marks[i].point.row);
    crate::data::source::sort_source_by(&mut participating, |&a, &b| order(a).cmp(&order(b)))?;
    let inputs = crate::data::source::collect_source(participating.iter().map(|&i| {
        let m = &marks[i];
        Ok(PackInput {
            start: px_to_quanta(m.current[physical])?,
            fixed: px_to_quanta(m.current[1 - physical])?,
            radius: m.radius,
            key: m.point.alpha.source_row,
        })
    }))?;
    let groups = packing::collision_groups(&inputs)?;
    let mut placed = packing::pack_swarm_positions(&inputs, &groups)?;
    let mut required = 0_i128;
    for group in groups {
        crate::operation::check()?;
        if group.len() < 2 {
            continue;
        }
        let (min, max) = component_extent(&inputs, &placed, &group);
        let span = max - min;
        required = required.max(span);
        if min >= panel_lo && max <= panel_hi {
            continue;
        }
        let Some(delta) =
            boundary_shift(&inputs, &placed, &group, panel_lo, panel_hi, min < panel_lo)?
        else {
            if let Some(scope) = scope {
                return Err(fit_failure(
                    scope,
                    panel_path,
                    axis,
                    span as f64 / 1024.,
                    panel_max - panel_min,
                ));
            }
            continue;
        };
        for index in group {
            placed[index].offset = placed[index]
                .offset
                .checked_add(delta)
                .ok_or_else(|| Error::Render("swarm boundary shift overflow".into()))?;
        }
    }
    for (i, placement) in participating.into_iter().zip(placed) {
        crate::operation::check()?;
        if placement.offset != 0 {
            let m = &mut marks[i];
            let at = placement
                .start
                .checked_add(placement.offset)
                .ok_or_else(|| Error::Render("swarm final position overflow".into()))?;
            m.delta[physical] += quanta_to_px(at) - m.current[physical];
        }
    }
    Ok(required as f64 / 1024.)
}
