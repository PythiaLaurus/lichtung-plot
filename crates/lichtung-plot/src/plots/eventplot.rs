//! Standalone eventplot (event raster / spike-train tick) family implementation.

#![expect(
    clippy::cast_precision_loss,
    reason = "validated lane and observation counts are converted to bounded plotting coordinates"
)]

use std::collections::HashMap;

use super::ticks::{self, axis_spec, base_line_style, TickMarks};
use crate::builder::PlotDescription;
use crate::coordinates::Orientation;
use crate::data::category::CategoryKey;
use crate::data::{AxisValues, PlotData};
use crate::elements::ElementRole;
use crate::input::events::{validate_line_lengths, validate_line_offsets, EventLayout};
use crate::input::PlotInput;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::render::backend::Point2D;
use crate::spec::PlotMeasureContext;
use crate::units::Unit;
use crate::Error;

/// Default fraction of a categorical lane slot occupied by an event tick when
/// neither `line_lengths` nor an explicit `.length(...)` style is authored.
const DEFAULT_CATEGORICAL_SLOT_FRACTION: f64 = 0.8;

#[derive(Debug)]
struct PreparedLane {
    center: f64,
    /// Explicit data-space `[lo, hi]` span in lane-axis display units when `line_lengths` is authored.
    span: Option<(f64, f64)>,
}

#[derive(Debug)]
pub(crate) struct PreparedEventplot {
    pub(crate) ticks: TickMarks,
    row_lanes: Vec<usize>,
    lanes: Vec<PreparedLane>,
    orientation: Orientation,
    has_line_offsets: bool,
    pub(crate) ranges: [Option<(f64, f64)>; 2],
}

pub(crate) fn time_axis_index(orientation: Orientation) -> usize {
    match orientation {
        Orientation::Horizontal => 0,
        Orientation::Vertical => 1,
    }
}

pub(crate) fn validate_event_length(
    length: Option<&crate::theme::RelativeSpacing>,
) -> Result<(), Error> {
    if let Some(spacing) = length {
        let fraction = spacing.as_f64();
        if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
            return Err(Error::Data(
                format!("eventplot length must be within [0, 1], got {fraction}").into(),
            ));
        }
    }
    Ok(())
}

fn validate_scale_domain(
    scale: &crate::coordinates::AxisScale,
    value: f64,
    role: &str,
) -> Result<(), Error> {
    scale
        .forward(value)
        .map_err(|err| Error::Data(format!("eventplot {role}: {err}").into()))?;
    Ok(())
}

fn convert_delta_unit(
    value: f64,
    from: Option<&Unit>,
    to: Option<&Unit>,
    lane: usize,
) -> Result<f64, Error> {
    let Some(from) = from else {
        return Ok(value);
    };
    let Some(to) = to else {
        return Err(Error::Data(
            format!(
                "eventplot line_lengths lane {lane} declares unit {} but line_offsets has no matching unit",
                from.expression()
            )
            .into(),
        ));
    };
    if from.same_representation(to) {
        return Ok(value);
    }
    let from_delta = from.difference()?;
    let to_delta = to.difference()?;
    from_delta.converter_to(&to_delta)?.convert(value)
}

fn resolve_ns_span(
    axis: &crate::coordinates::time::PreparedTemporalAxis,
    center_ns: i128,
    len_ns: Option<i128>,
) -> Result<(f64, Option<(f64, f64)>), Error> {
    let center = axis.to_display(center_ns)?;
    let span = if let Some(ns) = len_ns {
        let half = ns / 2;
        let rem = ns % 2;
        let lo_ns = center_ns.checked_sub(half).ok_or_else(|| {
            Error::Data("eventplot temporal lane endpoint overflows nanoseconds".into())
        })?;
        let hi_ns = center_ns.checked_add(half).ok_or_else(|| {
            Error::Data("eventplot temporal lane endpoint overflows nanoseconds".into())
        })?;
        let (lo, hi) = if rem == 0 {
            (axis.to_display(lo_ns)?, axis.to_display(hi_ns)?)
        } else {
            let lo_m1 = lo_ns.checked_sub(1).ok_or_else(|| {
                Error::Data("eventplot temporal lane endpoint overflows nanoseconds".into())
            })?;
            let hi_p1 = hi_ns.checked_add(1).ok_or_else(|| {
                Error::Data("eventplot temporal lane endpoint overflows nanoseconds".into())
            })?;
            (
                0.5 * (axis.to_display(lo_ns)? + axis.to_display(lo_m1)?),
                0.5 * (axis.to_display(hi_ns)? + axis.to_display(hi_p1)?),
            )
        };
        Some((lo.min(hi), lo.max(hi)))
    } else {
        None
    };
    Ok((center, span))
}

fn resolve_temporal_center_and_span(
    axis: &crate::coordinates::time::PreparedTemporalAxis,
    offsets: &AxisValues,
    lengths: Option<&AxisValues>,
    lane: usize,
) -> Result<(f64, Option<(f64, f64)>), Error> {
    let len_ns: Option<i128> = match lengths {
        None => None,
        Some(AxisValues::Duration(durations)) => {
            let d = durations.get(lane).flatten().ok_or_else(|| {
                Error::Data(format!("eventplot line_lengths contains null at lane {lane}").into())
            })?;
            let ns = d.nanoseconds();
            if ns < 0 {
                return Err(Error::Data(
                    format!("eventplot line_lengths must be nonnegative at lane {lane}").into(),
                ));
            }
            Some(ns)
        }
        Some(_) => {
            return Err(Error::Data(
                "eventplot temporal line_offsets requires duration line_lengths".into(),
            ));
        }
    };
    match offsets {
        AxisValues::Instant(instants) => {
            let ts = instants.get(lane).flatten().ok_or_else(|| {
                Error::Data(format!("eventplot line_offsets contains null at lane {lane}").into())
            })?;
            resolve_ns_span(axis, ts.unix_ns(), len_ns)
        }
        AxisValues::Duration(durations) => {
            let dur = durations.get(lane).flatten().ok_or_else(|| {
                Error::Data(format!("eventplot line_offsets contains null at lane {lane}").into())
            })?;
            resolve_ns_span(axis, dur.nanoseconds(), len_ns)
        }
        AxisValues::Date(dates) => {
            let date = dates.get(lane).flatten().ok_or_else(|| {
                Error::Data(format!("eventplot line_offsets contains null at lane {lane}").into())
            })?;
            let center_days = i128::from(date.days_since_epoch());
            let center = axis.to_display(center_days)?;
            let span = if let Some(ns) = len_ns {
                const DAY_NS: f64 = 86_400_000_000_000.0;
                let half_days = (ns as f64) / (2.0 * DAY_NS);
                let lo = center - half_days;
                let hi = center + half_days;
                Some((lo.min(hi), lo.max(hi)))
            } else {
                None
            };
            Ok((center, span))
        }
        _ => Err(Error::Data(
            "eventplot temporal lane axis requires temporal line_offsets".into(),
        )),
    }
}

struct ResolvedLanes {
    lane_count: usize,
    lane_labels: Option<Vec<String>>,
    row_lane_indices: Vec<usize>,
}

/// Resolve global lane order and per-panel-row lane indices without copying the full lane column.
///
/// For flat multi-lane inputs, scans the parent `CategoryValues` in global first-seen order so
/// faceted panels with reversed first-seen order or missing lanes still bind `line_offsets` and
/// `line_lengths` to the exact global lane indices.
fn resolve_lanes(layout: &EventLayout, data: PlotData<'_, '_>) -> Result<ResolvedLanes, Error> {
    let count = data.height();
    let mut row_lane_indices = Vec::new();
    crate::data::source::reserve_source(&mut row_lane_indices, count)?;

    match layout {
        EventLayout::Rows { lanes: None } => {
            row_lane_indices.resize(count, 0);
            Ok(ResolvedLanes {
                lane_count: 1,
                lane_labels: None,
                row_lane_indices,
            })
        }
        EventLayout::Rows { lanes: Some(lanes) } => {
            let mut levels: Vec<String> = Vec::new();
            let mut index_by_level: HashMap<&str, usize> = HashMap::new();
            for slot in 0..lanes.len() {
                crate::operation::check()?;
                let label = lanes.get(slot).flatten().ok_or_else(|| {
                    Error::Data(format!("eventplot lane contains null at row {slot}").into())
                })?;
                if !index_by_level.contains_key(label) {
                    let idx = levels.len();
                    index_by_level.insert(label, idx);
                    levels.push(crate::data::source::copy_source_string(label)?);
                }
            }
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let label = crate::data::strict_category_at(
                    lanes,
                    parent_slot,
                    data.source_row(row),
                    "eventplot lane",
                )?;
                let idx = *index_by_level.get(label).ok_or_else(|| {
                    Error::Render("eventplot lane missing from global lane index".into())
                })?;
                row_lane_indices.push(idx);
            }
            let lane_count = levels.len();
            Ok(ResolvedLanes {
                lane_count,
                lane_labels: Some(levels),
                row_lane_indices,
            })
        }
        EventLayout::Sets { sets, lane_keys } => {
            let mut levels = Vec::new();
            crate::data::source::reserve_source(&mut levels, sets.len())?;
            let mut nonempty_starts = Vec::new();
            let mut offset = 0usize;
            for (lane_idx, set) in sets.iter().enumerate() {
                crate::operation::check()?;
                let token = lane_keys.get(lane_idx).flatten().ok_or_else(|| {
                    Error::Render("eventplot_sets missing internal lane key".into())
                })?;
                levels.push(crate::data::source::copy_source_string(token)?);
                if !set.times.is_empty() {
                    nonempty_starts.push((offset, lane_idx));
                    offset += set.times.len();
                }
            }
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let idx = nonempty_starts
                    .partition_point(|&(start, _)| start <= parent_slot)
                    .checked_sub(1)
                    .map(|pos| nonempty_starts[pos].1)
                    .ok_or_else(|| Error::Render("eventplot set slot out of range".into()))?;
                row_lane_indices.push(idx);
            }
            Ok(ResolvedLanes {
                lane_count: sets.len(),
                lane_labels: Some(levels),
                row_lane_indices,
            })
        }
    }
}

fn resolve_numeric_lane_extents(
    chart: &PlotDescription,
    lane_count: usize,
    lane_side: usize,
    off_num: &crate::NumericValues,
    lengths: Option<&AxisValues>,
) -> Result<Vec<PreparedLane>, Error> {
    if let Some(AxisValues::Duration(_)) = lengths {
        return Err(Error::Data(
            "eventplot numeric line_offsets cannot use duration line_lengths".into(),
        ));
    }
    let lane_scale = &axis_spec(chart, lane_side).scale;
    let lane_units = &axis_spec(chart, lane_side).units;
    let lane_relation = chart.axis_equivalency(lane_side);
    let offset_unit = off_num
        .get_unit()
        .or(lane_units.as_deref().and_then(|u| u.source.as_ref()));
    let target_unit = axis_spec(chart, lane_side).effective_unit();
    let converter = match (offset_unit, target_unit) {
        (Some(from), Some(to)) if !from.same_representation(to) => {
            Some(from.converter_in(to, lane_relation)?)
        }
        _ => None,
    };
    let len_num = match lengths {
        Some(AxisValues::Numeric(n)) => Some(n),
        None => None,
        Some(_) => unreachable!("validated numeric length"),
    };
    let mut prepared = Vec::new();
    crate::data::source::reserve_source(&mut prepared, lane_count)?;
    for lane in 0..lane_count {
        crate::operation::check()?;
        let center_raw = off_num.get(lane).flatten().expect("validated line_offsets");
        let (center, span) = if let Some(len_num) = len_num {
            let len_raw = len_num.get(lane).flatten().expect("validated line_lengths");
            let len_in_offset = convert_delta_unit(len_raw, len_num.get_unit(), offset_unit, lane)?;
            let lo_raw = center_raw - 0.5 * len_in_offset;
            let hi_raw = center_raw + 0.5 * len_in_offset;
            let (center, lo, hi) = if let Some(ref conv) = converter {
                (
                    conv.convert(center_raw)?,
                    conv.convert(lo_raw)?,
                    conv.convert(hi_raw)?,
                )
            } else {
                (center_raw, lo_raw, hi_raw)
            };
            let (lo, hi) = (lo.min(hi), lo.max(hi));
            if len_raw > 0.0 && !(lo < center && center < hi) {
                return Err(Error::Data(format!("eventplot line_lengths at lane {lane} cannot represent both endpoints around the center").into()));
            }
            validate_scale_domain(lane_scale, lo, "line_lengths lower endpoint")?;
            validate_scale_domain(lane_scale, hi, "line_lengths upper endpoint")?;
            (center, Some((lo, hi)))
        } else {
            let center = if let Some(ref conv) = converter {
                conv.convert(center_raw)?
            } else {
                center_raw
            };
            validate_scale_domain(lane_scale, center, "line_offsets")?;
            (center, None)
        };
        prepared.push(PreparedLane { center, span });
    }
    Ok(prepared)
}

fn resolve_lane_extents(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    lane_count: usize,
    lane_side: usize,
    line_offsets: Option<&AxisValues>,
    line_lengths: Option<&AxisValues>,
) -> Result<Vec<PreparedLane>, Error> {
    if let Some(offsets) = line_offsets {
        validate_line_offsets(offsets, lane_count)?;
    }
    if let Some(lengths) = line_lengths {
        validate_line_lengths(lengths, lane_count)?;
    }

    let lane_scale = &axis_spec(chart, lane_side).scale;
    match (line_offsets, line_lengths) {
        (Some(AxisValues::Numeric(off_num)), lengths) => {
            resolve_numeric_lane_extents(chart, lane_count, lane_side, off_num, lengths)
        }
        (
            Some(
                offsets @ (AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_)),
            ),
            lengths,
        ) => {
            let lane_temporal = data.resolved_temporal_axis(lane_side)?;
            let axis = lane_temporal.as_ref().ok_or_else(|| {
                Error::Render(
                    "eventplot temporal line_offsets requires prepared temporal lane axis".into(),
                )
            })?;
            let mut prepared = Vec::new();
            crate::data::source::reserve_source(&mut prepared, lane_count)?;
            for lane in 0..lane_count {
                crate::operation::check()?;
                let (center, span) =
                    resolve_temporal_center_and_span(axis, offsets, lengths, lane)?;
                validate_scale_domain(lane_scale, center, "line_offsets")?;
                if let Some((lo, hi)) = span {
                    validate_scale_domain(lane_scale, lo, "line_lengths lower endpoint")?;
                    validate_scale_domain(lane_scale, hi, "line_lengths upper endpoint")?;
                }
                prepared.push(PreparedLane { center, span });
            }
            Ok(prepared)
        }
        (Some(AxisValues::Category(_) | AxisValues::Keys(_)), _) => {
            unreachable!("validated non-categorical offsets")
        }
        (None, Some(lengths)) => {
            let AxisValues::Numeric(len_num) = lengths else {
                return Err(Error::Data(
                    "eventplot duration line_lengths requires temporal line_offsets".into(),
                ));
            };
            if len_num.get_unit().is_some() {
                return Err(Error::Data(
                    "eventplot physical-unit line_lengths requires matching line_offsets".into(),
                ));
            }
            let mut prepared = Vec::new();
            crate::data::source::reserve_source(&mut prepared, lane_count)?;
            for lane in 0..lane_count {
                crate::operation::check()?;
                let center = lane as f64 + 0.5;
                let len = len_num.get(lane).flatten().expect("validated line_lengths");
                let lo = center - 0.5 * len;
                let hi = center + 0.5 * len;
                validate_scale_domain(lane_scale, lo, "line_lengths lower endpoint")?;
                validate_scale_domain(lane_scale, hi, "line_lengths upper endpoint")?;
                prepared.push(PreparedLane {
                    center,
                    span: Some((lo, hi)),
                });
            }
            Ok(prepared)
        }
        (None, None) => {
            let mut prepared = Vec::new();
            crate::data::source::reserve_source(&mut prepared, lane_count)?;
            for lane in 0..lane_count {
                prepared.push(PreparedLane {
                    center: lane as f64 + 0.5,
                    span: None,
                });
            }
            Ok(prepared)
        }
    }
}

fn lane_range(lanes: &[PreparedLane], supplied: bool) -> Option<(f64, f64)> {
    let slots = (!supplied).then_some((0.0, lanes.len().max(1) as f64));
    slots
        .into_iter()
        .chain(
            lanes
                .iter()
                .map(|lane| lane.span.unwrap_or((lane.center, lane.center))),
        )
        .reduce(|(lo, hi), (a, b)| (lo.min(a), hi.max(b)))
}

type PreparedEventplotResult = (
    PreparedEventplot,
    [Option<Vec<String>>; 2],
    Vec<CategoryKey>,
);

impl PreparedEventplot {
    pub(crate) fn new(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        facet_conditions: Option<&[String]>,
    ) -> Result<PreparedEventplotResult, Error> {
        data.validate_row_source()?;
        let PlotInput::Eventplot {
            times,
            layout,
            line_offsets,
            line_lengths,
            orientation,
        } = chart.input_ref()
        else {
            return Err(Error::Render("eventplot: mismatched plot input".into()));
        };
        let orientation = *orientation;
        validate_event_length(chart.event_length_spec())?;

        let time_side = time_axis_index(orientation);
        let lane_side = 1 - time_side;
        if data.height() == 0 && matches!(layout, EventLayout::Rows { .. }) {
            return Err(Error::Data("eventplot: no events".into()));
        }

        let ResolvedLanes {
            lane_count,
            mut lane_labels,
            row_lane_indices,
        } = resolve_lanes(layout, data)?;
        if line_offsets.is_some() {
            lane_labels = None;
        }
        let prepared_lanes = resolve_lane_extents(
            chart,
            data,
            lane_count,
            lane_side,
            line_offsets.as_ref(),
            line_lengths.as_ref(),
        )?;
        let ticks = ticks::prepare(
            chart,
            data,
            times,
            time_side,
            facet_conditions,
            "eventplot time",
        )?;
        let mut ranges = [None, None];
        ranges[time_side] = ticks.range;
        ranges[lane_side] = lane_range(&prepared_lanes, line_offsets.is_some());
        let mut categories = [None, None];
        categories[time_side] = ticks.categories;
        categories[lane_side] = lane_labels;
        Ok((
            Self {
                ticks: ticks.marks,
                row_lanes: row_lane_indices,
                lanes: prepared_lanes,
                orientation,
                has_line_offsets: line_offsets.is_some(),
                ranges,
            },
            categories,
            ticks.hues,
        ))
    }
}

pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Eventplot(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Eventplot intrinsic requires root-prepared marks".into()))?;
    let stroke_w = crate::render::geometry::line_ink_width(&base_line_style(theme, None))?;
    let reg = registered.expect("prepared Eventplot occurrence");
    let raw_windows = reg.raw_windows();
    let time_side = time_axis_index(prepared.orientation);
    let lane_side = 1 - time_side;

    let lane_min = if let Some(cats) = reg.axes.groups(lane_side) {
        let n = cats.raw.len().max(1) as f64;
        stroke_w.max(1.0 / 1024.0) * n
    } else if raw_windows[lane_side].is_none() {
        stroke_w
    } else {
        0.0
    };
    let time_min = if let Some(cats) = reg.axes.groups(time_side) {
        let n = cats.raw.len().max(1) as f64;
        stroke_w.max(1.0 / 1024.0) * n
    } else if raw_windows[time_side].is_none() {
        stroke_w
    } else {
        0.0
    };

    if time_side == 0 {
        Ok((time_min, lane_min))
    } else {
        Ok((lane_min, time_min))
    }
}

fn oriented_point(orientation: Orientation, time: f64, perp: f64) -> (f64, f64) {
    match orientation {
        Orientation::Horizontal => (time, perp),
        Orientation::Vertical => (perp, time),
    }
}

fn ordered_range((a, b): (f64, f64)) -> (f64, f64) {
    (a.min(b), a.max(b))
}

fn append_screen_event_segment(
    segments: &mut Vec<[Point2D; 2]>,
    projection: &crate::layout::Projection,
    orientation: Orientation,
    time: f64,
    center: f64,
    fraction: f64,
) -> Result<(), Error> {
    let panel = projection.panel_box();
    let panel_span = match orientation {
        Orientation::Horizontal => panel.height(),
        Orientation::Vertical => panel.width(),
    };
    let len_px = fraction * panel_span;
    if len_px <= 0.0 || !len_px.is_finite() {
        return Ok(());
    }
    let (x_data, y_data) = oriented_point(orientation, time, center);
    let (x_px, y_px) = projection.try_project(x_data, y_data)?;
    let half_px = 0.5 * len_px;
    let (along, center) = match orientation {
        Orientation::Horizontal => (x_px, y_px),
        Orientation::Vertical => (y_px, x_px),
    };
    ticks::append_screen_tick(
        segments,
        projection,
        time_axis_index(orientation),
        along,
        center - half_px,
        center + half_px,
    )
}

fn append_event_segments(
    segments: &mut Vec<[Point2D; 2]>,
    projection: &crate::layout::Projection,
    prepared: &PreparedEventplot,
    time: f64,
    lane: &PreparedLane,
    style_length_fraction: Option<f64>,
    theme_rug_fraction: f64,
) -> Result<(), Error> {
    let orientation = prepared.orientation;
    let (time_range, lane_range, time_breaks, lane_breaks) = match orientation {
        Orientation::Horizontal => (
            ordered_range(projection.x_range()),
            ordered_range(projection.y_range()),
            projection.x_breaks(),
            projection.y_breaks(),
        ),
        Orientation::Vertical => (
            ordered_range(projection.y_range()),
            ordered_range(projection.x_range()),
            projection.y_breaks(),
            projection.x_breaks(),
        ),
    };

    if time < time_range.0
        || time > time_range.1
        || time_breaks.iter().any(|gap| gap.contains_open(time))
    {
        return Ok(());
    }

    let data_span = if let Some(span) = lane.span {
        Some(span)
    } else if !prepared.has_line_offsets {
        let frac = style_length_fraction.unwrap_or(DEFAULT_CATEGORICAL_SLOT_FRACTION);
        if frac <= 0.0 {
            return Ok(());
        }
        let half = 0.5 * frac;
        Some((lane.center - half, lane.center + half))
    } else {
        None
    };

    if let Some((raw_lo, raw_hi)) = data_span {
        let lo = raw_lo.max(lane_range.0);
        let hi = raw_hi.min(lane_range.1);
        if lo > hi {
            return Ok(());
        }
        if (hi - lo).abs() == 0.0 {
            if lane_breaks.iter().any(|gap| gap.contains_open(lo)) {
                return Ok(());
            }
            let (x, y) = oriented_point(orientation, time, lo);
            let (px, py) = projection.try_project(x, y)?;
            segments.push([Point2D::new(px, py), Point2D::new(px, py)]);
            return Ok(());
        }
        let start = oriented_point(orientation, time, lo);
        let end = oriented_point(orientation, time, hi);
        let x_breaks = projection.x_breaks();
        let y_breaks = projection.y_breaks();
        if x_breaks.is_empty() && y_breaks.is_empty() {
            let (x0, y0) = projection.try_project(start.0, start.1)?;
            let (x1, y1) = projection.try_project(end.0, end.1)?;
            segments.push([Point2D::new(x0, y0), Point2D::new(x1, y1)]);
        } else {
            for piece in
                crate::coordinates::scale::split_segment_by_breaks(start, end, x_breaks, y_breaks)?
            {
                let [(ax, ay), (bx, by)] = piece.points;
                let (x0, y0) = projection.try_project(ax, ay)?;
                let (x1, y1) = projection.try_project(bx, by)?;
                crate::data::source::reserve_source(segments, 1)?;
                segments.push([Point2D::new(x0, y0), Point2D::new(x1, y1)]);
            }
        }
        return Ok(());
    }

    if lane.center < lane_range.0
        || lane.center > lane_range.1
        || lane_breaks.iter().any(|gap| gap.contains_open(lane.center))
    {
        return Ok(());
    }
    let frac = style_length_fraction.unwrap_or(theme_rug_fraction);
    append_screen_event_segment(segments, projection, orientation, time, lane.center, frac)
}

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let reg = context.registered;
    let crate::orchestrator::registration::FamilyRef::Eventplot(prepared) = reg.family.as_ref()
    else {
        return Err(
            Error::Render("Eventplot measurement requires root-prepared marks".into()).into(),
        );
    };
    let style_length_fraction = chart
        .event_length_spec()
        .map(crate::theme::RelativeSpacing::as_f64);
    validate_event_length(chart.event_length_spec())?;
    let theme_rug_fraction = request
        .marks
        .get_extents()
        .get_sampled_rug_height()
        .as_f64();
    let mut expand = [true; 2];
    expand[1 - time_axis_index(prepared.orientation)] = prepared.has_line_offsets;
    ticks::TickLayout {
        marks: &prepared.ticks,
        role: ElementRole::Event,
        ranges: prepared.ranges,
        expand,
    }
    .measure(chart, context, request, layout, |segments, index, time| {
        let lane = &prepared.lanes[prepared.row_lanes[index]];
        append_event_segments(
            segments,
            &layout.projection,
            prepared,
            time,
            lane,
            style_length_fraction,
            theme_rug_fraction,
        )
    })
}
