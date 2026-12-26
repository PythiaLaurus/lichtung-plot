//! Source-ordered greedy tangent packing in exact spatial quanta.

use std::collections::BTreeMap;

use crate::layout::Projection;
use crate::Error;

#[derive(Debug, Clone, Copy)]
pub(super) struct Point {
    pub(super) category: usize,
    pub(super) row_index: usize,
    pub(super) x: i64,
    pub(super) offset: i64,
}

pub(super) struct Swarm {
    pub(super) points: Vec<Point>,
    pub(super) hard_pitch: i64,
}

/// One point's start/fixed coordinates and collision radius in spatial quanta.
/// The packing result adds only an offset along the movement axis, preserving
/// the fixed coordinate exactly.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PackInput {
    pub(crate) start: i64,
    pub(crate) fixed: i64,
    pub(crate) radius: i64,
    pub(crate) key: usize,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Placement {
    pub(crate) start: i64,
    pub(crate) fixed: i64,
    pub(crate) radius: i64,
    pub(crate) offset: i64,
    pub(crate) key: usize,
}

fn squared(value: i128) -> Result<u128, Error> {
    let value = value.unsigned_abs();
    value
        .checked_mul(value)
        .ok_or_else(|| Error::Render("Beeswarm squared distance overflow".into()))
}

fn ceil_sqrt(value: u128) -> Result<i64, Error> {
    let root = value.isqrt();
    let root = if root
        .checked_mul(root)
        .ok_or_else(|| Error::Render("Beeswarm square-root comparison overflow".into()))?
        == value
    {
        root
    } else {
        root.checked_add(1)
            .ok_or_else(|| Error::Render("Beeswarm tangent radius overflow".into()))?
    };
    i64::try_from(root).map_err(|_| Error::Render("Beeswarm tangent exceeds spatial range".into()))
}

/// Positive axial separation needed for two glyphs whose fixed coordinates
/// differ by `df`, or `None` when their fixed-axis separation already clears
/// both radii. This is the shared tangent-distance owner for both packers and
/// boundary translation intervals.
pub(crate) fn tangent_distance(sum: i64, df: i128) -> Result<Option<i64>, Error> {
    let sum_i = i128::from(sum);
    if df.unsigned_abs() >= sum as u128 {
        return Ok(None);
    }
    let radicand = squared(sum_i)?
        .checked_sub(squared(df)?)
        .ok_or_else(|| Error::Render("Beeswarm tangent radicand underflow".into()))?;
    ceil_sqrt(radicand).map(Some)
}

/// Strict circular overlap in quantized screen coordinates. Tangency is not
/// an overlap, matching every placement candidate filter.
pub(crate) fn strict_overlap(
    fixed_a: i64,
    along_a: i64,
    radius_a: i64,
    fixed_b: i64,
    along_b: i64,
    radius_b: i64,
) -> Result<bool, Error> {
    let sum = radius_a
        .checked_add(radius_b)
        .ok_or_else(|| Error::Render("Beeswarm collision radius overflow".into()))?;
    let df = i128::from(fixed_a) - i128::from(fixed_b);
    if df.unsigned_abs() >= sum as u128 {
        return Ok(false);
    }
    let da = i128::from(along_a) - i128::from(along_b);
    let distance = squared(df)?
        .checked_add(squared(da)?)
        .ok_or_else(|| Error::Render("Beeswarm collision distance overflow".into()))?;
    Ok(distance < squared(i128::from(sum))?)
}

pub(super) fn radius(style: &crate::render::backend::PointStyle) -> Result<i64, Error> {
    let Some(ink) = crate::render::geometry::point_ink_bounds(style)? else {
        return Ok(1);
    };
    let x = crate::layout::kernel::ceil_spatial_quanta(ink.left.abs().max(ink.right.abs()))?;
    let y = crate::layout::kernel::ceil_spatial_quanta(ink.bottom.abs().max(ink.top.abs()))?;
    ceil_sqrt(
        squared(i128::from(x))?
            .checked_add(squared(i128::from(y))?)
            .ok_or_else(|| Error::Render("Beeswarm complete glyph radius overflow".into()))?,
    )
}

/// Convert a conservative CSS-pixel glyph radius into exact positive spatial
/// quanta. Callers that already have canonical ink bounds use the style helper.
pub(crate) fn radius_quanta(radius_css: f64) -> Result<i64, Error> {
    if !radius_css.is_finite() || radius_css <= 0.0 {
        return Err(Error::Render(
            "swarm collision radius must be finite and positive".into(),
        ));
    }
    Ok(crate::layout::kernel::ceil_spatial_quanta(radius_css)?.max(1))
}

fn component_root(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

fn push_index<K: Ord>(
    map: &mut BTreeMap<K, Vec<usize>>,
    key: K,
    index: usize,
) -> Result<(), Error> {
    let entries = map.entry(key).or_default();
    crate::data::source::push_source(entries, index)
}

/// Connected components of strict overlaps at the input centers. Singletons
/// are initially isolated observations; larger components are collision
/// groups that must move together.
pub(crate) fn collision_groups(inputs: &[PackInput]) -> Result<Vec<Vec<usize>>, Error> {
    // A stack of identical points is a single component. Preserve the
    // linear path used by the tangent packer for this common case.
    let mut common_start = true;
    let mut common_fixed = true;
    for input in inputs {
        crate::operation::check()?;
        common_start &= input.start == inputs[0].start;
        common_fixed &= input.fixed == inputs[0].fixed;
    }
    if !inputs.is_empty() && common_start && common_fixed {
        let members = crate::data::source::collect_source((0..inputs.len()).map(Ok))?;
        return crate::data::source::collect_source(std::iter::once(Ok(members)));
    }
    // Search the other coordinate when every point shares one anchor.
    let coordinate = |input: &PackInput| {
        if common_start {
            input.fixed
        } else {
            input.start
        }
    };
    let mut parent = Vec::new();
    crate::data::source::reserve_source(&mut parent, inputs.len())?;
    for index in 0..inputs.len() {
        crate::operation::check()?;
        crate::data::source::push_source(&mut parent, index)?;
    }
    let mut by_along: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    let mut max_radius = 0_i64;
    for (index, input) in inputs.iter().enumerate() {
        crate::operation::checkpoint()?;
        let window = input
            .radius
            .checked_add(max_radius)
            .ok_or_else(|| Error::Render("Beeswarm collision window overflow".into()))?;
        let lo = coordinate(input).saturating_sub(window);
        let hi = coordinate(input).saturating_add(window);
        for (_, entries) in by_along.range(lo..=hi) {
            for &other in entries {
                crate::operation::check()?;
                let other_input = &inputs[other];
                if strict_overlap(
                    input.fixed,
                    input.start,
                    input.radius,
                    other_input.fixed,
                    other_input.start,
                    other_input.radius,
                )? {
                    let a = component_root(&mut parent, index);
                    let b = component_root(&mut parent, other);
                    if a != b {
                        parent[a] = b;
                    }
                }
            }
        }
        push_index(&mut by_along, coordinate(input), index)?;
        max_radius = max_radius.max(input.radius);
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in 0..inputs.len() {
        crate::operation::check()?;
        let root = component_root(&mut parent, index);
        push_index(&mut groups, root, index)?;
    }
    crate::data::source::collect_source(groups.into_values().map(Ok))
}

/// Pack one collision group in source order. Only points within the fixed-axis
/// collision window are inspected or tested; the fixed coordinate is never
/// changed.
fn placement_fits(
    input: &PackInput,
    along: i64,
    placed: &[Placement],
    by_along: &BTreeMap<i64, Vec<usize>>,
    max_radius: i64,
) -> Result<bool, Error> {
    let along_window = input
        .radius
        .checked_add(max_radius)
        .ok_or_else(|| Error::Render("Beeswarm radius sum overflow".into()))?;
    let along_lo = along.saturating_sub(along_window);
    let along_hi = along.saturating_add(along_window);
    let mut checked = 0_usize;
    for (point_along, entries) in by_along.range(along_lo..=along_hi) {
        for (entry_index, &index) in entries.iter().enumerate() {
            checked += 1;
            if checked.is_multiple_of(1024) {
                crate::operation::checkpoint()?;
            }
            if entry_index.is_multiple_of(1024) {
                crate::operation::check()?;
            }
            let point = &placed[index];
            if strict_overlap(
                input.fixed,
                along,
                input.radius,
                point.fixed,
                *point_along,
                point.radius,
            )? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Pack observations in source order without moving anything. Beeswarm uses
/// this exact owner directly.
pub(crate) fn pack_positions(inputs: &[PackInput]) -> Result<Vec<Placement>, Error> {
    pack_positions_core(inputs, None)
}

/// Pack Scatter swarm observations in source order while keeping initially
/// isolated observations fixed at their original centers. Collision groups
/// arrange around those frozen anchors.
pub(crate) fn pack_swarm_positions(
    inputs: &[PackInput],
    groups: &[Vec<usize>],
) -> Result<Vec<Placement>, Error> {
    pack_positions_core(inputs, Some(groups))
}

fn pack_positions_core(
    inputs: &[PackInput],
    groups: Option<&[Vec<usize>]>,
) -> Result<Vec<Placement>, Error> {
    if inputs.is_empty() {
        return Ok(Vec::new());
    }
    if inputs.iter().all(|input| {
        input.radius == inputs[0].radius
            && input.fixed == inputs[0].fixed
            && input.start == inputs[0].start
    }) {
        let first = inputs[0];
        if first.radius <= 0 {
            return Err(Error::Render(
                "Beeswarm conservative glyph radius must be positive".into(),
            ));
        }
        let mut placed = Vec::new();
        crate::data::source::reserve_source(&mut placed, inputs.len())?;
        let diameter = first
            .radius
            .checked_mul(2)
            .ok_or_else(|| Error::Render("Beeswarm radius sum overflow".into()))?;
        for (index, input) in inputs.iter().enumerate() {
            crate::operation::checkpoint()?;
            let offset = if index == 0 {
                0
            } else {
                let step = i64::try_from(index.div_ceil(2))
                    .map_err(|_| Error::Render("Beeswarm tangent offset overflow".into()))?;
                let magnitude = diameter
                    .checked_mul(step)
                    .ok_or_else(|| Error::Render("Beeswarm tangent offset overflow".into()))?;
                if index % 2 == 1 {
                    -magnitude
                } else {
                    magnitude
                }
            };
            crate::data::source::push_source(
                &mut placed,
                Placement {
                    start: input.start,
                    fixed: input.fixed,
                    radius: input.radius,
                    offset,
                    key: input.key,
                },
            )?;
        }
        return Ok(placed);
    }
    for input in inputs {
        crate::operation::check()?;
        if input.radius <= 0 {
            return Err(Error::Render(
                "Beeswarm conservative glyph radius must be positive".into(),
            ));
        }
    }
    let frozen = if let Some(groups) = groups {
        let mut frozen = Vec::new();
        crate::data::source::reserve_source(&mut frozen, inputs.len())?;
        for _ in 0..inputs.len() {
            crate::operation::check()?;
            crate::data::source::push_source(&mut frozen, false)?;
        }
        for group in groups {
            if group.len() == 1 {
                frozen[group[0]] = true;
            }
        }
        Some(frozen)
    } else {
        None
    };
    let dummy = Placement {
        start: 0,
        fixed: 0,
        radius: 1,
        offset: 0,
        key: 0,
    };
    let mut placements = Vec::new();
    crate::data::source::reserve_source(&mut placements, inputs.len())?;
    for _ in 0..inputs.len() {
        crate::operation::check()?;
        crate::data::source::push_source(&mut placements, dummy)?;
    }
    let mut by_fixed: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    let mut by_along: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    let mut max_radius = 0_i64;
    if let Some(frozen) = &frozen {
        for (index, input) in inputs.iter().enumerate() {
            crate::operation::check()?;
            if !frozen[index] {
                continue;
            }
            placements[index] = Placement {
                start: input.start,
                fixed: input.fixed,
                radius: input.radius,
                offset: 0,
                key: input.key,
            };
            push_index(&mut by_fixed, input.fixed, index)?;
            push_index(&mut by_along, input.start, index)?;
            max_radius = max_radius.max(input.radius);
        }
    }
    for (index, input) in inputs.iter().enumerate() {
        crate::operation::checkpoint()?;
        if frozen.as_ref().is_some_and(|frozen| frozen[index]) {
            continue;
        }
        let offset = if placement_fits(input, input.start, &placements, &by_along, max_radius)? {
            0
        } else {
            let window = input
                .radius
                .checked_add(max_radius)
                .ok_or_else(|| Error::Render("Beeswarm radius sum overflow".into()))?;
            let fixed_lo = input.fixed.saturating_sub(window);
            let fixed_hi = input.fixed.saturating_add(window);
            let mut neighbors = Vec::new();
            for (_, entries) in by_fixed.range(fixed_lo..=fixed_hi) {
                crate::operation::checkpoint()?;
                crate::data::source::reserve_source(&mut neighbors, entries.len())?;
                for &entry in entries {
                    crate::data::source::push_source(&mut neighbors, entry)?;
                }
            }
            crate::data::source::sort_source_by(&mut neighbors, Ord::cmp)?;
            let capacity = neighbors
                .len()
                .checked_mul(2)
                .ok_or_else(|| Error::Render("Beeswarm candidate count overflow".into()))?;
            let mut candidates = Vec::new();
            crate::data::source::reserve_source(&mut candidates, capacity)?;
            for &neighbor in &neighbors {
                crate::operation::check()?;
                let point = &placements[neighbor];
                let sum = input
                    .radius
                    .checked_add(point.radius)
                    .ok_or_else(|| Error::Render("Beeswarm radius sum overflow".into()))?;
                let df = i128::from(input.fixed) - i128::from(point.fixed);
                let Some(distance) = tangent_distance(sum, df)? else {
                    continue;
                };
                for direction in [-1_i64, 1] {
                    let delta = distance
                        .checked_mul(direction)
                        .ok_or_else(|| Error::Render("Beeswarm tangent sign overflow".into()))?;
                    let along = point
                        .start
                        .checked_add(point.offset)
                        .and_then(|value| value.checked_add(delta))
                        .ok_or_else(|| Error::Render("Beeswarm tangent offset overflow".into()))?;
                    let offset = along
                        .checked_sub(input.start)
                        .ok_or_else(|| Error::Render("Beeswarm tangent offset overflow".into()))?;
                    if offset != 0 {
                        crate::data::source::push_source(&mut candidates, (offset, point.key))?;
                    }
                }
            }
            crate::data::source::sort_source_by(&mut candidates, |a, b| {
                a.0.unsigned_abs()
                    .cmp(&b.0.unsigned_abs())
                    .then_with(|| a.0.cmp(&b.0))
                    .then_with(|| a.1.cmp(&b.1))
            })?;
            let mut last = None;
            let mut selected = None;
            for (candidate_offset, _) in candidates {
                if last == Some(candidate_offset) {
                    continue;
                }
                last = Some(candidate_offset);
                let along = input
                    .start
                    .checked_add(candidate_offset)
                    .ok_or_else(|| Error::Render("Beeswarm tangent offset overflow".into()))?;
                if placement_fits(input, along, &placements, &by_along, max_radius)? {
                    selected = Some(candidate_offset);
                    break;
                }
            }
            selected.ok_or_else(|| {
                Error::Render(
                    "Beeswarm admitted tangent candidates have no collision-free placement".into(),
                )
            })?
        };
        let along = input
            .start
            .checked_add(offset)
            .ok_or_else(|| Error::Render("Beeswarm tangent offset overflow".into()))?;
        placements[index] = Placement {
            start: input.start,
            fixed: input.fixed,
            radius: input.radius,
            offset,
            key: input.key,
        };
        push_index(&mut by_fixed, input.fixed, index)?;
        push_index(&mut by_along, along, index)?;
        max_radius = max_radius.max(input.radius);
    }
    Ok(placements)
}

pub(super) fn pack(
    rows: impl ExactSizeIterator<Item = (usize, f64, usize)>,
    projection: &Projection,
    radius: i64,
) -> Result<Swarm, Error> {
    if radius <= 0 {
        return Err(Error::Render(
            "Beeswarm conservative glyph radius must be positive".into(),
        ));
    }
    let mut input = Vec::new();
    crate::data::source::reserve_source(&mut input, rows.len())?;
    let mut previous_category = None;
    for (row_index, (category, value, source_row)) in rows.enumerate() {
        crate::operation::checkpoint()?;
        if previous_category.is_some_and(|previous| previous > category) {
            return Err(Error::Render(
                "Beeswarm category source order is not canonical".into(),
            ));
        }
        previous_category = Some(category);
        #[expect(clippy::cast_precision_loss, reason = "bounded category slot")]
        if projection.in_open_break(value, category as f64 + 0.5)? {
            continue;
        }
        let x = projection.try_project_axis(crate::layout::AxisSide::Bottom, value)?;
        input.push((
            category,
            source_row,
            crate::layout::kernel::nearest_spatial_quanta(x)?,
            row_index,
        ));
    }
    let mut points = Vec::new();
    crate::data::source::reserve_source(&mut points, input.len())?;
    let mut hard_pitch = 1_i64;
    let mut first = 0;
    while first < input.len() {
        let category = input[first].0;
        let mut end = first + 1;
        while end < input.len() && input[end].0 == category {
            end += 1;
        }
        let mut group = Vec::new();
        crate::data::source::reserve_source(&mut group, end - first)?;
        for &(_, source_row, x, _) in &input[first..end] {
            group.push(PackInput {
                start: 0,
                fixed: x,
                radius,
                key: source_row,
            });
        }
        let placed = pack_positions(&group)?;
        for (placement, &(_, _, x, row_index)) in placed.iter().zip(&input[first..end]) {
            let occupied = i128::from(placement.offset)
                .unsigned_abs()
                .checked_add(radius as u128)
                .and_then(|extent| extent.checked_mul(2))
                .ok_or_else(|| Error::Render("Beeswarm occupied category span overflow".into()))?;
            hard_pitch = hard_pitch.max(i64::try_from(occupied).map_err(|_| {
                Error::Render("Beeswarm category span exceeds spatial range".into())
            })?);
            points.push(Point {
                category,
                row_index,
                x,
                offset: placement.offset,
            });
        }
        first = end;
    }
    Ok(Swarm { points, hard_pitch })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coincident_points_clear_the_stroked_square_corners() {
        let mut style = crate::render::backend::PointStyle::new((0, 0, 0), 3)
            .with_shape(crate::style::PointShape::Square);
        style.outline.as_mut().unwrap().width_ratio =
            crate::theme::RelativeSpacing::ratio(4, 1).unwrap();
        let ink = crate::render::geometry::point_ink_bounds(&style)
            .unwrap()
            .unwrap();
        let projection = Projection::new((-1., 1.), (0., 1.), (0., 200., 0., 100.));
        let rows = [(0, 0., 0), (0, 0., 1)];
        let swarm = pack(rows.into_iter(), &projection, radius(&style).unwrap()).unwrap();
        let spacing = (swarm.points[1].offset - swarm.points[0].offset).abs();
        let diagonal = (ink.right - ink.left).hypot(ink.top - ink.bottom);
        assert!(spacing >= crate::layout::kernel::ceil_spatial_quanta(diagonal).unwrap());
    }
}
