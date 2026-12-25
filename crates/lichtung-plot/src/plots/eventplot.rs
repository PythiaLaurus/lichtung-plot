//! Standalone eventplot (event raster / spike-train tick) family implementation.

#![expect(
    clippy::cast_precision_loss,
    reason = "validated lane and observation counts are converted to bounded plotting coordinates"
)]

use std::collections::HashMap;
use std::ops::Range;

use crate::alpha::{
    marks::{line_style, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::builder::PlotDescription;
use crate::coordinates::Orientation;
use crate::data::category::CategoryKey;
use crate::data::{AxisValues, PlotData, SourceMembers};
use crate::decorations::legend::source::LineRole;
use crate::decorations::legend::GuideSourceKey;
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::elements::ElementRole;
use crate::input::events::{
    validate_line_lengths, validate_line_offsets, EventLayout, EventSources,
};
use crate::input::PlotInput;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::render::backend::{with_clip, Backend, LineStyle, Point2D};
use crate::spec::PlotMeasureContext;
use crate::theme::CategoryColors;
use crate::units::Unit;
use crate::{Color, Error};

/// Default fraction of a categorical lane slot occupied by an event tick when
/// neither `line_lengths` nor an explicit `.length(...)` style is authored.
const DEFAULT_CATEGORICAL_SLOT_FRACTION: f64 = 0.8;

#[derive(Debug)]
struct EventRecord {
    row: usize,
    time: f64,
    lane_index: usize,
    hue: Option<usize>,
    line_alpha: ObservationAlpha,
}

#[derive(Debug)]
struct PreparedLane {
    center: f64,
    /// Explicit data-space `[lo, hi]` span in lane-axis display units when `line_lengths` is authored.
    span: Option<(f64, f64)>,
}

#[derive(Debug)]
pub(crate) struct PreparedEventplot {
    records: Vec<EventRecord>,
    lanes: Vec<PreparedLane>,
    hue_levels: Vec<String>,
    orientation: Orientation,
    categorical_lanes: bool,
    has_line_offsets: bool,
    pub(crate) ranges: [(f64, f64); 2],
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

fn axis_spec(chart: &PlotDescription, side: usize) -> &crate::layout::AuthoredAxisSpec {
    if side == 0 {
        chart.x_axis_spec()
    } else {
        chart.y_axis_spec()
    }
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
    let target_unit = lane_units
        .as_deref()
        .and_then(|u| u.target.as_ref())
        .and_then(|t| match t {
            crate::units::UnitTarget::Fixed(u) => Some(u),
            crate::units::UnitTarget::Automatic(_) => None,
        });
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

fn resolve_event_times(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    times: &AxisValues,
    time_side: usize,
    time_col: &str,
) -> Result<(Vec<f64>, Option<Vec<String>>), Error> {
    let count = data.height();
    let mut resolved = Vec::new();
    crate::data::source::reserve_source(&mut resolved, count)?;

    if matches!(times, AxisValues::Category(_) | AxisValues::Keys(_)) {
        let mut levels: Vec<String> = Vec::new();
        let mut index_by_level: HashMap<String, usize> = HashMap::new();
        for row in 0..count {
            crate::operation::check()?;
            let parent_slot = data.row_index(row);
            let label = match times {
                AxisValues::Category(cat) => crate::data::strict_category_at(
                    cat,
                    parent_slot,
                    data.source_row(row),
                    "eventplot time",
                )?
                .to_owned(),
                AxisValues::Keys(keys) => {
                    let key = keys.get(parent_slot).flatten().ok_or_else(|| {
                        Error::Data(
                            format!(
                                "eventplot time contains null at source row {}",
                                data.source_row(row)
                            )
                            .into(),
                        )
                    })?;
                    crate::labels::format_raw_key_identity(key)
                }
                _ => unreachable!("checked categorical"),
            };
            let idx = if let Some(&existing) = index_by_level.get(&label) {
                existing
            } else {
                let idx = levels.len();
                let copied = crate::data::source::copy_source_string(&label)?;
                index_by_level.insert(copied.clone(), idx);
                levels.push(copied);
                idx
            };
            resolved.push(idx as f64 + 0.5);
        }
        return Ok((resolved, Some(levels)));
    }

    if count > 0 {
        let raw_values = crate::data::strict_finite_f64(data, time_col, "eventplot time")?;
        let time_scale = &axis_spec(chart, time_side).scale;
        for (row, &val) in raw_values.iter().enumerate() {
            crate::operation::check()?;
            if !val.is_finite() {
                return Err(Error::Data(
                    format!(
                        "eventplot time contains non-finite value at source row {}",
                        data.source_row(row)
                    )
                    .into(),
                ));
            }
            validate_scale_domain(time_scale, val, "time")?;
            resolved.push(val);
        }
    }
    Ok((resolved, None))
}

struct ResolvedRecords {
    records: Vec<EventRecord>,
    hue_levels: Vec<String>,
    hues_out: Vec<CategoryKey>,
}

fn resolve_event_hues_and_records(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    resolved_times: &[f64],
    row_lane_indices: &[usize],
) -> Result<ResolvedRecords, Error> {
    let count = data.height();
    if let Some(group) = chart.legend_group_values() {
        if group.len() != chart.row_count() {
            return Err(Error::Data(
                format!(
                    "eventplot: group has {} rows for {} observations",
                    group.len(),
                    chart.row_count()
                )
                .into(),
            ));
        }
        for row in 0..count {
            crate::operation::check()?;
            crate::data::strict_category_at(
                group,
                data.row_index(row),
                data.source_row(row),
                "eventplot group",
            )?;
        }
        crate::data::group_key::StatisticalGroups::new(
            chart.legend_group_values(),
            chart.legend_hue_values(),
        )
        .validate_alias(
            chart.payload.overlay_row_mask.as_deref(),
            chart.source_row_map(),
        )?;
    }

    let line_alpha_spec =
        chart.prepare_alpha(AlphaTarget::Line, AlphaUnitKind::Observation, &[])?;

    let mut hue_levels: Vec<String> = Vec::new();
    let mut hue_index_by_level: HashMap<String, usize> = HashMap::new();
    let mut hues_out = Vec::new();
    let mut row_hues: Option<Vec<usize>> = None;

    if let Some(hue_col) = chart.hue_col() {
        let hues = crate::data::strict_strings(data, hue_col, "eventplot")?;
        let mut indices = Vec::new();
        crate::data::source::reserve_source(&mut indices, count)?;
        for label in hues {
            let idx = if let Some(&existing) = hue_index_by_level.get(&label) {
                existing
            } else {
                let idx = hue_levels.len();
                let copied = crate::data::source::copy_source_string(&label)?;
                hue_index_by_level.insert(copied.clone(), idx);
                crate::data::source::reserve_source(&mut hue_levels, 1)?;
                hue_levels.push(copied);
                idx
            };
            indices.push(idx);
        }
        if let Some(source) = chart.legend_hue_values() {
            crate::data::source::reserve_source(&mut hues_out, hue_levels.len())?;
            let field = source.raw_field();
            for label in &hue_levels {
                hues_out.push(CategoryKey::from_raw(
                    field.clone(),
                    source.raw_category(label)?,
                ));
            }
        }
        row_hues = Some(indices);
    }

    let mut records = Vec::new();
    crate::data::source::reserve_source(&mut records, count)?;
    for row in 0..count {
        crate::operation::check()?;
        let line_alpha = ObservationAlpha::resolve(data, &line_alpha_spec, row)?;
        records.push(EventRecord {
            row: line_alpha.slot,
            time: resolved_times[row],
            lane_index: row_lane_indices[row],
            hue: row_hues.as_ref().map(|h| h[row]),
            line_alpha,
        });
    }

    chart.validate_categorical_colors(hue_levels.iter().map(String::as_str))?;
    Ok(ResolvedRecords {
        records,
        hue_levels,
        hues_out,
    })
}

struct ResolvedRanges {
    ranges: [(f64, f64); 2],
    cat_pair: [Option<Vec<String>>; 2],
}

fn compute_eventplot_ranges(
    time_side: usize,
    lane_count: usize,
    has_line_offsets: bool,
    time_categories: Option<Vec<String>>,
    lane_labels: Option<Vec<String>>,
    resolved_times: &[f64],
    prepared_lanes: &[PreparedLane],
) -> Result<ResolvedRanges, Error> {
    let time_range = if let Some(ref levels) = time_categories {
        if levels.is_empty() {
            (0.0, 1.0)
        } else {
            (0.0, levels.len() as f64)
        }
    } else if resolved_times.is_empty() {
        (0.0, 1.0)
    } else {
        crate::data::min_max(resolved_times.iter().copied(), "eventplot time")?
    };

    let lane_range = if has_line_offsets {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for lane in prepared_lanes {
            if let Some((a, b)) = lane.span {
                lo = lo.min(a);
                hi = hi.max(b);
            } else {
                lo = lo.min(lane.center);
                hi = hi.max(lane.center);
            }
        }
        if !lo.is_finite() || !hi.is_finite() {
            (0.0, 1.0)
        } else {
            (lo, hi)
        }
    } else {
        let mut lo = 0.0_f64;
        let mut hi = (lane_count.max(1)) as f64;
        for lane in prepared_lanes {
            if let Some((a, b)) = lane.span {
                lo = lo.min(a);
                hi = hi.max(b);
            }
        }
        (lo, hi)
    };

    if time_side == 0 {
        Ok(ResolvedRanges {
            ranges: [time_range, lane_range],
            cat_pair: [time_categories, lane_labels],
        })
    } else {
        Ok(ResolvedRanges {
            ranges: [lane_range, time_range],
            cat_pair: [lane_labels, time_categories],
        })
    }
}

type PreparedEventplotResult = (
    PreparedEventplot,
    [(f64, f64); 2],
    [Option<Vec<String>>; 2],
    Vec<CategoryKey>,
);

impl PreparedEventplot {
    pub(crate) fn new(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        _facet_conditions: Option<&[String]>,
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
        let time_col = if time_side == 0 {
            chart.x_col()
        } else {
            chart.y_col()
        }
        .ok_or_else(|| Error::Data("eventplot: time column not set".into()))?;

        if data.height() == 0 && matches!(layout, EventLayout::Rows { .. }) {
            return Err(Error::Data("eventplot: no events".into()));
        }

        let ResolvedLanes {
            lane_count,
            mut lane_labels,
            row_lane_indices,
        } = resolve_lanes(layout, data)?;
        let categorical_lanes = line_offsets.is_none() && lane_labels.is_some();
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
        let (resolved_times, time_categories) =
            resolve_event_times(chart, data, times, time_side, time_col)?;
        let ResolvedRecords {
            records,
            hue_levels,
            hues_out,
        } = resolve_event_hues_and_records(chart, data, &resolved_times, &row_lane_indices)?;
        let ResolvedRanges { ranges, cat_pair } = compute_eventplot_ranges(
            time_side,
            lane_count,
            line_offsets.is_some(),
            time_categories,
            lane_labels,
            &resolved_times,
            &prepared_lanes,
        )?;

        Ok((
            Self {
                records,
                lanes: prepared_lanes,
                hue_levels,
                orientation,
                categorical_lanes,
                has_line_offsets: line_offsets.is_some(),
                ranges,
            },
            ranges,
            cat_pair,
            hues_out,
        ))
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.records.len() as u128
    }

    pub(crate) fn color_keys(&self) -> impl Iterator<Item = &str> {
        self.hue_levels.iter().map(String::as_str)
    }

    pub(crate) fn alpha_guide(
        &self,
        _chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<(), Error> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let stroke_style = event_base_line_style(theme, None);
        for record in &self.records {
            guide.line(
                AlphaGlyphRole::Line,
                AlphaUnitKind::Observation,
                AlphaUnit::observation(record.line_alpha),
                record.line_alpha.value,
                stroke_style.clone(),
                false,
            )?;
        }
        Ok(())
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<std::sync::Arc<CategoryColors>, Error> {
        let keys = if let Some(global) = binding.parent.as_deref() {
            crate::data::source::collect_source(
                global.values().map(crate::data::source::copy_source_string),
            )?
        } else {
            crate::data::source::collect_source(
                self.hue_levels
                    .iter()
                    .map(|label| crate::data::source::copy_source_string(label)),
            )?
        };
        binding.resolve(keys.iter().map(String::as_str), theme, resources)
    }

    pub(crate) fn group_order(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
    ) -> Result<Vec<usize>, Error> {
        if let Some(global) = binding.parent.as_deref() {
            let mut order = Vec::new();
            crate::data::source::reserve_source(&mut order, self.hue_levels.len())?;
            for key in global.values() {
                if let Some(idx) = self.hue_levels.iter().position(|label| label == key) {
                    order.push(idx);
                }
            }
            for idx in 0..self.hue_levels.len() {
                if !order.contains(&idx) {
                    order.push(idx);
                }
            }
            Ok(order)
        } else {
            Ok((0..self.hue_levels.len()).collect())
        }
    }

    pub(crate) fn guide_entries_in_order(
        &self,
        chart: &PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
        order: &[usize],
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let colors = self.resolved_colors(binding, theme, operation)?;
        let mut entries = Vec::new();
        if chart.hue_col().is_some() {
            crate::data::source::reserve_source(&mut entries, order.len())?;
            for &idx in order {
                let Some(label) = self.hue_levels.get(idx).map(String::as_str) else {
                    continue;
                };
                let color = colors.color(label)?;
                let identity = chart.point_legend_identity(label)?;
                let entry = GuideSourceKey::hue_only(identity)?.with_line(
                    event_base_line_style(theme, Some(color)),
                    LineRole::SeriesLine,
                );
                entries.push(entry);
            }
        }
        Ok(entries)
    }
}

pub(crate) fn event_base_line_style(
    theme: &crate::theme::ResolvedTheme,
    color: Option<(u8, u8, u8)>,
) -> LineStyle {
    let mut style = theme
        .marks
        .get_strokes()
        .get_curves()
        .get_histogram_rug()
        .backend_style();
    if let Some((r, g, b)) = color {
        style.color = Color::rgb(r, g, b);
    }
    style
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
    let stroke_w = crate::render::geometry::line_ink_width(&event_base_line_style(theme, None))?;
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

#[derive(Debug)]
struct DrawnEventItem {
    row_slot: usize,
    row_id: Option<usize>,
    group_key: Option<crate::data::GroupKey>,
    source_members: Option<std::sync::Arc<SourceMembers>>,
    segments: Range<usize>,
    style: LineStyle,
}

#[derive(Debug)]
pub(crate) struct EventplotPayload {
    clip: crate::layout::PixelRect,
    segments: Vec<[Point2D; 2]>,
    items: Vec<DrawnEventItem>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl EventplotPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        with_clip(backend, self.clip, |backend| {
            for item in &self.items {
                let mut tag = PrimaryMarkTag::role(ElementRole::Event)
                    .with_row(item.row_slot, item.row_id)
                    .with_group(item.group_key.clone());
                if let Some(members) = &item.source_members {
                    tag = tag.with_source_members(std::sync::Arc::clone(members));
                }
                with_mark_tag(backend, &tag, |b| {
                    self.segments[item.segments.clone()]
                        .iter()
                        .try_for_each(|piece| b.draw_line(piece, &item.style))
                })?;
            }
            Ok(())
        })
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
) -> Result<Range<usize>, Error> {
    let first = segments.len();
    let panel = projection.panel_box();
    let panel_span = match orientation {
        Orientation::Horizontal => panel.height(),
        Orientation::Vertical => panel.width(),
    };
    let len_px = fraction * panel_span;
    if len_px <= 0.0 || !len_px.is_finite() {
        return Ok(first..first);
    }
    let (x_data, y_data) = oriented_point(orientation, time, center);
    let (x_px, y_px) = projection.try_project(x_data, y_data)?;
    let half_px = 0.5 * len_px;
    let piece = match orientation {
        Orientation::Horizontal => {
            let y0 = (y_px - half_px).clamp(panel.y0, panel.y1);
            let y1 = (y_px + half_px).clamp(panel.y0, panel.y1);
            [Point2D::new(x_px, y0), Point2D::new(x_px, y1)]
        }
        Orientation::Vertical => {
            let x0 = (x_px - half_px).clamp(panel.x0, panel.x1);
            let x1 = (x_px + half_px).clamp(panel.x0, panel.x1);
            [Point2D::new(x0, y_px), Point2D::new(x1, y_px)]
        }
    };
    segments.push(piece);
    Ok(first..segments.len())
}

fn append_event_segments(
    segments: &mut Vec<[Point2D; 2]>,
    projection: &crate::layout::Projection,
    prepared: &PreparedEventplot,
    time: f64,
    lane: &PreparedLane,
    style_length_fraction: Option<f64>,
    theme_rug_fraction: f64,
) -> Result<Range<usize>, Error> {
    let first = segments.len();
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
        return Ok(first..first);
    }

    let data_span = if let Some(span) = lane.span {
        Some(span)
    } else if prepared.categorical_lanes || !prepared.has_line_offsets {
        let frac = style_length_fraction.unwrap_or(DEFAULT_CATEGORICAL_SLOT_FRACTION);
        if frac <= 0.0 {
            return Ok(first..first);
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
            return Ok(first..first);
        }
        if (hi - lo).abs() == 0.0 {
            if lane_breaks.iter().any(|gap| gap.contains_open(lo)) {
                return Ok(first..first);
            }
            let (x, y) = oriented_point(orientation, time, lo);
            let (px, py) = projection.try_project(x, y)?;
            segments.push([Point2D::new(px, py), Point2D::new(px, py)]);
            return Ok(first..segments.len());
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
                segments.push([Point2D::new(x0, y0), Point2D::new(x1, y1)]);
            }
        }
        return Ok(first..segments.len());
    }

    if lane.center < lane_range.0
        || lane.center > lane_range.1
        || lane_breaks.iter().any(|gap| gap.contains_open(lane.center))
    {
        return Ok(first..first);
    }
    let frac = style_length_fraction.unwrap_or(theme_rug_fraction);
    append_screen_event_segment(segments, projection, orientation, time, lane.center, frac)
}

fn event_domain_expansions(
    prepared: &PreparedEventplot,
    context: &PlotMeasureContext<'_, '_>,
    layout: &crate::layout::Layout,
    full: &crate::render::geometry::GeometrySnapshot,
) -> Result<[Option<crate::layout::interior::DomainExpansion>; 2], crate::layout::fit::PlanError> {
    let reg = context.registered;
    let time_side = time_axis_index(prepared.orientation);
    let lane_side = 1 - time_side;
    if let Some(ink) = full
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let mut expand = [false, false];
        expand[time_side] =
            reg.raw_windows()[time_side].is_none() && reg.axes.groups(time_side).is_none();
        expand[lane_side] = prepared.has_line_offsets
            && reg.raw_windows()[lane_side].is_none()
            && reg.axes.groups(lane_side).is_none();
        Ok(crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.ranges,
            &layout.projection,
            ink,
            expand,
            context.fit_scope(),
        )?)
    } else {
        Ok([None, None])
    }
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
    let theme = request;
    let colors = prepared.resolved_colors(
        reg.categorical.as_ref().ok_or_else(|| {
            Error::Render("Eventplot requires prepared categorical colors".into())
        })?,
        theme,
        context.operation,
    )?;

    let style_length_fraction = chart
        .event_length_spec()
        .map(crate::theme::RelativeSpacing::as_f64);
    validate_event_length(chart.event_length_spec())?;
    let theme_rug_fraction = theme.marks.get_extents().get_sampled_rug_height().as_f64();

    let visible = chart.primary_present_spec() && chart.primary_visible_spec();
    let clip = layout.projection.panel_box();
    let projection = &layout.projection;

    let mut items = Vec::new();
    let mut segments = Vec::new();
    let total = usize::try_from(prepared.primary_mark_count())
        .map_err(|_| Error::Render("Eventplot mark count exceeds storage".into()))?;
    crate::data::source::reserve_source(&mut items, total)?;
    crate::data::source::reserve_source(&mut segments, total)?;

    let sources = EventSources::for_picking(context)?;

    if visible {
        let mut hue_styles = Vec::new();
        crate::data::source::reserve_source(&mut hue_styles, prepared.hue_levels.len())?;
        for label in &prepared.hue_levels {
            let rgb = colors.color(label)?;
            hue_styles.push(event_base_line_style(theme, Some(rgb)));
        }
        let default_line = event_base_line_style(theme, None);
        for record in &prepared.records {
            crate::operation::check()?;
            let lane = &prepared.lanes[record.lane_index];
            let pieces = append_event_segments(
                &mut segments,
                projection,
                prepared,
                record.time,
                lane,
                style_length_fraction,
                theme_rug_fraction,
            )?;
            if !pieces.is_empty() {
                let base_line = record
                    .hue
                    .and_then(|idx| hue_styles.get(idx))
                    .unwrap_or(&default_line);
                let source_members = sources
                    .as_ref()
                    .map(|src| src.member(record.row))
                    .transpose()?;
                items.push(DrawnEventItem {
                    row_slot: record.row,
                    row_id: chart.source_row_map().and_then(|sr| sr.get(record.row)),
                    group_key: crate::elements::ops::primary_row_group_key(chart, record.row),
                    source_members,
                    segments: pieces,
                    style: line_style(record.line_alpha.value, base_line.clone()),
                });
            }
        }
    }

    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let mut full = crate::render::geometry::GeometrySnapshot::new();
    for item in &items {
        for piece in &segments[item.segments.clone()] {
            geometry.line(piece, &item.style, Some(clip))?;
            full.line(piece, &item.style, None)?;
        }
    }

    let domain_expansions = event_domain_expansions(prepared, context, layout, &full)?;

    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Eventplot(EventplotPayload {
                clip,
                segments,
                items,
                domain_expansions,
            }),
            geometry,
        })?,
    ))
}
