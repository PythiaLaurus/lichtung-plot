//! Assigned axis-parallel cells, shared by source fit and frozen axis geometry.

use super::projection::{axis_quanta, projection_key, ratio_position};
use super::{AxisSide, DisplayTick, Projection, TickSource};
use crate::layout::fit::{FitKind, FitScope, PlanError};
use crate::layout::kernel::nearest_spatial_quanta;
use crate::layout::ResolvedTextPlan;
use crate::render::backend::{PlannedTextPlacement, Point2D};
use crate::render::coordinates::{canonical_text, CoordinatePrecision};
use crate::Error;

// Split the existing 4px label separation across the two neighboring cells.
pub(crate) const LABEL_CLEARANCE: f64 = 2.0;

/// Producer tracks tile the full span in source order. Each pair is
/// low-to-high, even for rows ordered from the top of the panel down.
fn track_span(cells: &[(f64, f64)]) -> Option<(f64, f64)> {
    let (first, last) = (cells.first()?, cells.last()?);
    Some((first.0.min(last.0), first.1.max(last.1)))
}

impl super::Axis {
    pub(super) fn reproject_cells(
        &self,
        panel: crate::layout::PixelRect,
        side: AxisSide,
    ) -> Option<impl Iterator<Item = (f64, f64)> + '_> {
        let cells = self.assigned_cells.as_deref()?;
        let (start, end) = track_span(cells)?;
        let (origin, length) = match side {
            AxisSide::Bottom => (panel.x0, panel.width()),
            AxisSide::Left => (panel.y0, panel.height()),
        };
        let project = move |edge| origin + (edge - start) / (end - start) * length;
        Some(cells.iter().map(move |&(a, b)| (project(a), project(b))))
    }
}

/// Invert the assigned-cell fit for a frozen ruler. Sparse labels may
/// extend to the midpoint between selected neighbors, just as in assign().
pub(super) fn assigned_label_span(
    selection: &crate::coordinates::CategoryLabelSelection,
    cells: &[(f64, f64)],
    mut extent: impl FnMut(usize) -> Result<f64, Error>,
) -> Result<f64, Error> {
    let Some((start, end)) = track_span(cells) else {
        return Ok(0.);
    };
    let mut span = 0.0_f64;
    let mut previous: Option<(f64, f64)> = None;
    for index in selection.indices(cells.len()) {
        let (a, b) = cells[index];
        let need = extent(index)? * (end - start);
        if selection.is_all() {
            span = span.max(need / (b - a));
        } else {
            let center = f64::midpoint(a, b);
            span = span.max(need / (2. * (center - start).min(end - center)));
            if let Some((other, other_need)) = previous {
                span = span.max(need.max(other_need) / (center - other).abs());
            }
            previous = Some((center, need));
        }
    }
    crate::layout::kernel::required_length(span)
}

/// Uniform-category hard span from selected neighbors; full scientific count stays intact.
pub(crate) fn category_label_span(
    selection: &crate::coordinates::CategoryLabelSelection,
    count: usize,
    mut extent: impl FnMut(usize) -> Result<f64, Error>,
) -> Result<f64, Error> {
    let count_pixels = f64::from(u32::try_from(count).map_err(|_| {
        Error::Render("category label span count exceeds spatial representation".into())
    })?);
    let indices = crate::data::source::collect_source(selection.indices(count).map(Ok))?;
    let mut span = 0.0_f64;
    for (ordinal, &index) in indices.iter().enumerate() {
        let index_pixels = f64::from(u32::try_from(index).expect("index below checked count"));
        let left = if ordinal == 0 {
            index_pixels + 0.5
        } else {
            (index - indices[ordinal - 1]) as f64 / 2.0
        };
        let right = if ordinal + 1 == indices.len() {
            count_pixels - index_pixels - 0.5
        } else {
            (indices[ordinal + 1] - index) as f64 / 2.0
        };
        span = span.max(extent(index)? * count_pixels / (2.0 * left.min(right)));
    }
    crate::layout::kernel::required_length(span)
}

#[derive(Debug, Clone, Copy)]
pub(super) struct LabelCell {
    pub(super) center: f64,
    pub(super) start: f64,
    pub(super) end: f64,
    /// Preferred bounds for endpoints. Neighbor limits remain hard.
    pub(super) inward: Option<(f64, f64)>,
}

pub(super) fn allows_overlap(appearance: crate::text::TextAppearance<'_>) -> bool {
    appearance.layout.is_some_and(|request| {
        request.get_overlap() == Some(crate::text::TextOverlap::Allow)
            || request
                .get_visibility()
                .is_some_and(crate::text::TextVisibility::reduces)
    })
}

/// Relative cell assignment retained for individual and uniform size trials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TickConstraint {
    side: AxisSide,
    start: i64,
    end: i64,
    inward: Option<(i64, i64)>,
}

impl TickConstraint {
    pub(crate) fn fits(self, plan: &ResolvedTextPlan) -> Result<bool, Error> {
        let cell = LabelCell {
            center: 0.,
            start: self.start as f64 / 1024.,
            end: self.end as f64 / 1024.,
            inward: self
                .inward
                .map(|(start, end)| (start as f64 / 1024., end as f64 / 1024.)),
        };
        Ok(cell.placement(plan, self.side, 0.)?.is_some())
    }
}

impl LabelCell {
    pub(super) fn constraint(self, side: AxisSide) -> Result<TickConstraint, Error> {
        let center = nearest_spatial_quanta(self.center)?;
        let relative = |edge| {
            nearest_spatial_quanta(edge)?
                .checked_sub(center)
                .ok_or_else(|| Error::Render("tick cell overflow".into()))
        };
        Ok(TickConstraint {
            side,
            start: relative(self.start)?,
            end: relative(self.end)?,
            inward: match self.inward {
                Some((start, end)) => Some((relative(start)?, relative(end)?)),
                None => None,
            },
        })
    }

    pub(super) fn capacity(self) -> f64 {
        self.end - self.start
    }

    pub(super) fn local(
        plan: &ResolvedTextPlan,
        side: AxisSide,
    ) -> Result<PlannedTextPlacement, Error> {
        let requested = plan
            .request
            .as_ref()
            .map(crate::text::TextLayout::instructions);
        let anchor = requested
            .and_then(|request| request.anchor)
            .unwrap_or_else(|| match side {
                AxisSide::Bottom => crate::text::TextAnchor::center(),
                AxisSide::Left => crate::text::TextAnchor::center_right(),
            });
        crate::layout::text::placement::at(
            plan,
            Point2D::new(0.0, 0.0),
            anchor,
            0.0,
            false,
            requested.and_then(|request| request.offset),
        )
    }

    /// Source selection and frozen labels use the same canonical anchor and ink.
    pub(super) fn placement(
        self,
        plan: &ResolvedTextPlan,
        side: AxisSide,
        perpendicular: f64,
    ) -> Result<Option<PlannedTextPlacement>, Error> {
        let requested = plan
            .request
            .as_ref()
            .map(crate::text::TextLayout::instructions);
        let mut placement = Self::local(plan, side)?;
        let allow = requested.is_some_and(|request| {
            request.overlap == Some(crate::text::TextOverlap::Allow)
                || request
                    .visibility
                    .as_ref()
                    .is_some_and(crate::text::TextVisibility::reduces)
                || request
                    .overflow
                    .as_ref()
                    .is_some_and(|overflow| overflow.failure != crate::text::TextFailure::Error)
        });
        let bounds = crate::layout::text::placement::footprint(placement, plan)?;
        let (lower, upper) = match side {
            AxisSide::Bottom => (bounds.x0, bounds.x1),
            AxisSide::Left => (bounds.y0, bounds.y1),
        };
        let lower = crate::layout::kernel::ceil_spatial_quanta(-lower)?
            .checked_neg()
            .ok_or_else(|| Error::Render("axis label lower bound overflow".into()))?;
        let upper = crate::layout::kernel::ceil_spatial_quanta(upper)?;
        let minimum = i128::from(nearest_spatial_quanta(self.start)?) - i128::from(lower);
        let maximum = i128::from(nearest_spatial_quanta(self.end)?) - i128::from(upper);
        if !allow && minimum > maximum {
            return Ok(None);
        }
        let mut center = i128::from(nearest_spatial_quanta(self.center)?);
        if let Some((start, end)) = self.inward.filter(|_| !allow) {
            // Prefer inward placement. If the panel and the hard neighbor
            // cannot both contain a temporal endpoint, keep it on its tick.
            // Pinning to the moving midpoint would grow the overhang on
            // every feedback round as the assigned spine shrinks.
            let left =
                i128::from(nearest_spatial_quanta(start + LABEL_CLEARANCE)?) - i128::from(lower);
            let right =
                i128::from(nearest_spatial_quanta(end - LABEL_CLEARANCE)?) - i128::from(upper);
            let inward = (left.max(minimum), right.min(maximum));
            center = if inward.0 <= inward.1 {
                center.clamp(inward.0, inward.1)
            } else {
                center.clamp(minimum, maximum)
            };
        }
        if !allow && (center < minimum || center > maximum) {
            return Ok(None);
        }
        let center = i64::try_from(center)
            .map_err(|_| Error::Render("axis label anchor overflow".into()))?
            as f64
            / 1024.0;
        placement.position = match side {
            AxisSide::Bottom => Point2D::new(
                placement.position.x + center,
                placement.position.y + perpendicular,
            ),
            AxisSide::Left => Point2D::new(
                placement.position.x + perpendicular,
                placement.position.y + center,
            ),
        };
        placement.position = canonical_text(
            placement.position,
            placement.rotation,
            CoordinatePrecision::CssQuantum,
        )?
        .position
        .value();
        Ok(Some(placement))
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "label eligibility is independent of full tick geometry and assigned tracks"
)]
#[expect(
    clippy::too_many_lines,
    reason = "axis cell assignment keeps exact projection, neighbor bounds and clearance in one pass"
)]
pub(super) fn assign(
    ticks: &[DisplayTick],
    source: TickSource,
    labels_visible: bool,
    selected: Option<&[usize]>,
    assigned: Option<&[(f64, f64)]>,
    selection: &crate::coordinates::CategoryLabelSelection,
    projection: &Projection,
    side: AxisSide,
    scope: &FitScope,
    endpoint_overhang: bool,
    mut record_scaled: Option<&mut Vec<f64>>,
) -> Result<Vec<LabelCell>, PlanError> {
    let categorical = source == TickSource::SUPPLIED;
    let mapping = projection.axis_mapping(side);
    let panel = projection.panel_box();
    let (origin, end, range) = match side {
        AxisSide::Bottom => (panel.x0, panel.x1, projection.x_range()),
        AxisSide::Left => (panel.y0, panel.y1, projection.y_range()),
    };
    let (origin, span) = axis_quanta(origin, end)?;
    let mut cells = Vec::new();
    crate::layout::fit::reserve(&mut cells, ticks.len(), "axis label cells")?;
    if let Some(buf) = record_scaled.as_deref_mut() {
        crate::layout::fit::reserve(buf, ticks.len(), "borrowed axis major scaled")?;
    }
    for (index, tick) in ticks.iter().enumerate() {
        if source == TickSource::EXACT {
            let (center, scaled) =
                projected_center(projection, side, tick.position, tick.scaled, index)?;
            if let Some(buf) = record_scaled.as_deref_mut() {
                buf.push(scaled.unwrap_or(f64::NAN));
            }
            cells.push(LabelCell {
                center,
                start: origin as f64 / 1024.,
                end: (i128::from(origin) + i128::from(span)) as f64 / 1024.,
                inward: None,
            });
            continue;
        }
        let key = tick_key(
            tick,
            categorical,
            range,
            mapping,
            record_scaled.as_deref_mut(),
        )?
        .ok_or_else(|| {
            scope.failure(
                FitKind::Tick,
                "axis position is outside its finite display domain",
            )
        })?;
        let (center, start, end) = if let Some(bounds) = assigned {
            assigned_bounds(bounds, cells.len(), categorical)?
        } else if categorical {
            let count = ticks.len() as u128;
            let index =
                (u128::from(key) * count / u128::from(u64::MAX)).min(count.saturating_sub(1));
            let rounded = |numerator: u128, denominator: u128| -> Result<f64, Error> {
                let value = ratio_position(origin, span, numerator, denominator)
                    .ok_or_else(|| Error::Render("category cell overflow".into()))?;
                Ok(value as f64 / 1024.0)
            };
            (
                rounded(2 * index + 1, 2 * count)?,
                rounded(index, count)?,
                rounded(index + 1, count)?,
            )
        } else {
            let center = ratio_position(origin, span, u128::from(key), u128::from(u64::MAX))
                .ok_or_else(|| Error::Render("axis center overflow".into()))?;
            (
                center as f64 / 1024.0,
                origin as f64 / 1024.0,
                (i128::from(origin) + i128::from(span)) as f64 / 1024.0,
            )
        };
        cells.push(LabelCell {
            center,
            start,
            end,
            inward: None,
        });
    }
    if assigned.is_some_and(|bounds| bounds.len() != ticks.len()) {
        return Err(
            Error::Render("assigned categorical cell count differs from ticks".into()).into(),
        );
    }
    let sparse = categorical && !selection.is_all();
    if !categorical || sparse {
        if sparse {
            for cell in &mut cells {
                cell.start = origin as f64 / 1024.0;
                cell.end = (i128::from(origin) + i128::from(span)) as f64 / 1024.0;
            }
        }
        neighbor_boundaries(
            &mut cells,
            ticks,
            source,
            selection,
            labels_visible,
            selected,
            endpoint_overhang,
            scope,
        )?;
    }
    if labels_visible {
        apply_clearance(&mut cells, ticks, categorical, selection, selected, scope)?;
    }
    Ok(cells)
}

fn tick_key(
    tick: &DisplayTick,
    categorical: bool,
    range: (f64, f64),
    mapping: super::projection::AxisMapping<'_>,
    record_scaled: Option<&mut Vec<f64>>,
) -> Result<Option<u64>, Error> {
    if categorical {
        return Ok(projection_key(tick.position, range, mapping.reversed));
    }
    if let Some(scaled) = tick.scaled {
        if let Some(buf) = record_scaled {
            buf.push(scaled);
        }
        return Ok(mapping.scaled_key(scaled));
    }
    if let Some(buf) = record_scaled {
        let scaled = mapping.scale.forward(tick.position)?;
        buf.push(scaled);
        return Ok(mapping.scaled_key(scaled));
    }
    mapping.key(tick.position)
}

fn projected_center(
    projection: &Projection,
    side: AxisSide,
    position: f64,
    scaled: Option<f64>,
    index: usize,
) -> Result<(f64, Option<f64>), Error> {
    let name = match side {
        AxisSide::Bottom => "x",
        AxisSide::Left => "y",
    };
    let (center, recorded) = if let Some(scaled) = scaled {
        let panel = projection.panel_box();
        let (start, end) = match side {
            AxisSide::Bottom => (panel.x0, panel.x1),
            AxisSide::Left => (panel.y0, panel.y1),
        };
        (
            projection
                .axis_mapping(side)
                .project_scaled(scaled, start, end, None),
            Some(scaled),
        )
    } else {
        let ((px, py), (sx, sy)) = match side {
            AxisSide::Bottom => projection.project_with_scaled(position, projection.y_range().0),
            AxisSide::Left => projection.project_with_scaled(projection.x_range().0, position),
        };
        match side {
            AxisSide::Bottom => (px, sx),
            AxisSide::Left => (py, sy),
        }
    };
    if center.is_finite() {
        Ok((center, recorded))
    } else {
        Err(Error::Data(
            format!("{name}-axis exact tick {index} cannot be projected").into(),
        ))
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "shares exact and generated major tick center projection with cells::assign"
)]
pub(super) fn project_major_center(
    position: f64,
    tick_scaled: Option<f64>,
    index: usize,
    source: TickSource,
    projection: &Projection,
    side: AxisSide,
    origin: i64,
    span: i64,
    override_scaled: Option<f64>,
    scope: &FitScope,
) -> Result<f64, PlanError> {
    let scaled = override_scaled.or(tick_scaled);
    if matches!(source, TickSource::EXACT | TickSource::SUPPLIED) {
        return projected_center(projection, side, position, scaled, index)
            .map(|(center, _)| center)
            .map_err(Into::into);
    }
    let mapping = projection.axis_mapping(side);
    let key = if let Some(scaled) = scaled {
        mapping.scaled_key(scaled)
    } else {
        mapping.key(position)?
    }
    .ok_or_else(|| {
        scope.failure(
            FitKind::Tick,
            "axis position is outside its finite display domain",
        )
    })?;
    let center = ratio_position(origin, span, u128::from(key), u128::from(u64::MAX))
        .ok_or_else(|| Error::Render("axis center overflow".into()))?;
    Ok(center as f64 / 1024.0)
}

#[expect(
    clippy::too_many_arguments,
    reason = "neighbor bounds carry the tick source, selection, visibility and endpoint overhang policy"
)]
fn neighbor_boundaries(
    cells: &mut [LabelCell],
    ticks: &[DisplayTick],
    source: TickSource,
    selection: &crate::coordinates::CategoryLabelSelection,
    labels_visible: bool,
    selected: Option<&[usize]>,
    endpoint_overhang: bool,
    scope: &FitScope,
) -> Result<(), PlanError> {
    let categorical = source == TickSource::SUPPLIED;
    let mut order = crate::data::source::collect_source((0..ticks.len()).map(Ok))?;
    order.retain(|&index| {
        if let Some(selected) = selected {
            return selected.binary_search(&index).is_ok();
        }
        if categorical {
            selection.includes(index, ticks.len())
        } else {
            !ticks[index].suppressed()
        }
    });
    crate::data::source::sort_source_by(&mut order, |a, b| {
        cells[*a]
            .center
            .total_cmp(&cells[*b].center)
            .then_with(|| a.cmp(b))
    })?;
    let midpoint = |a, b| -> Result<f64, Error> {
        let (start, span) = axis_quanta(a, b)?;
        Ok(ratio_position(start, span, 1, 2)
            .ok_or_else(|| Error::Render("axis cell midpoint overflow".into()))? as f64
            / 1024.0)
    };
    let mut ordinal = 0;
    let mut previous = None;
    while ordinal < order.len() {
        let first = order[ordinal];
        let center = cells[first].center;
        let end = ordinal
            + order[ordinal..]
                .partition_point(|&index| cells[index].center.to_bits() == center.to_bits());
        let start_bound = if let Some(previous) = previous {
            midpoint(previous, center)?
        } else {
            cells[first].start
        };
        let end_bound = if end < order.len() {
            midpoint(center, cells[order[end]].center)?
        } else {
            cells[first].end
        };
        for &index in &order[ordinal..end] {
            if labels_visible && ticks[index].label != ticks[first].label {
                return Err(scope
                    .failure(
                        FitKind::Tick,
                        "coincident painted axis labels overlap incompatibly",
                    )
                    .into());
            }
            let cell = &mut cells[index];
            let panel = (cell.start, cell.end);
            cell.start = start_bound;
            cell.end = end_bound;
            // A generated temporal endpoint can use the other half of
            // its neighbor interval outside the panel. The frozen axis
            // reports the actual overhang to the parent, not this allowance.
            if source.is_temporal() || endpoint_overhang {
                if ordinal == 0 && end < order.len() {
                    cell.start = cell.start.min(center - (end_bound - center));
                } else if ordinal > 0 && end == order.len() {
                    cell.end = cell.end.max(center + (center - start_bound));
                }
            }
            if !categorical && (ordinal == 0 || end == order.len()) {
                // An automatic endpoint stays on its tick whenever its cell
                // permits. Clamping to the panel would couple its overhang
                // to the next midpoint and hence to the selected density.
                cell.inward = Some(
                    if source == TickSource::temporal(true) || endpoint_overhang {
                        (cell.start, cell.end)
                    } else {
                        panel
                    },
                );
            }
        }
        previous = Some(center);
        ordinal = end;
    }
    Ok(())
}

fn apply_clearance(
    cells: &mut [LabelCell],
    ticks: &[DisplayTick],
    categorical: bool,
    selection: &crate::coordinates::CategoryLabelSelection,
    selected: Option<&[usize]>,
    scope: &FitScope,
) -> Result<(), PlanError> {
    for (index, (cell, tick)) in cells.iter_mut().zip(ticks).enumerate() {
        if selected.is_some_and(|indices| indices.binary_search(&index).is_err()) {
            continue;
        }
        if (categorical && selection.includes(index, ticks.len()))
            || (!categorical && !tick.suppressed())
        {
            cell.start += LABEL_CLEARANCE;
            cell.end -= LABEL_CLEARANCE;
            if cell.capacity() <= 0.0 {
                return Err(scope
                    .failure(
                        FitKind::Tick,
                        "axis label has no assigned cell after clearance",
                    )
                    .into());
            }
        }
    }
    Ok(())
}

fn assigned_bounds(
    cells: &[(f64, f64)],
    index: usize,
    categorical: bool,
) -> Result<(f64, f64, f64), Error> {
    let (start, end) = cells.get(index).copied().ok_or_else(|| {
        Error::Render("assigned categorical cell count differs from ticks".into())
    })?;
    if !categorical || !start.is_finite() || !end.is_finite() || start >= end {
        return Err(Error::Render(
            "invalid assigned categorical cell bounds".into(),
        ));
    }
    Ok((f64::midpoint(start, end), start, end))
}
