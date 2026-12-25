//! Standalone timeline (interval spans and per-entity horizontal bars) family implementation.

#![expect(
    clippy::cast_precision_loss,
    reason = "validated lane and sub-row counts are converted to bounded plotting coordinates"
)]

use std::cmp::Ordering;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::alpha::{
    marks::{fill_style, line_style, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::builder::PlotDescription;
use crate::coordinates::scale::split_segment_by_breaks;
use crate::coordinates::time::PreparedTemporalAxis;
use crate::coordinates::{
    AxisScale, DataCoordinate, DataPosition, FloatingAxis, NumericCoordinate,
};
use crate::data::category::CategoryKey;
use crate::data::source::{copy_source_string, reserve_source};
use crate::data::{AxisValues, PlotData};
use crate::decorations::legend::source::{FillRole, LineRole};
use crate::decorations::legend::GuideSourceKey;
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::elements::ElementRole;
use crate::input::timeline::{
    validate_lane_placement, validate_span_input, TimelineLaneExtent, TimelineSpanInput,
};
use crate::input::PlotInput;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::plots::bar_data::bar_uses_auxiliary_hatch;
use crate::plots::ticks::base_line_style;
use crate::render::backend::{with_clip, Backend, FillStyle, LineStyle, Point2D};
use crate::spec::{PlotMeasureContext, TimelineOverlap};
use crate::theme::{AccentColors, CategoryColors};
use crate::units::Unit;
use crate::{Color, Error, Result};

/// Usable vertical fraction inside each categorical lane slot (`[lane + 0.1, lane + 0.9]`).
const CATEGORICAL_LANE_FILL: f64 = 0.8;
/// Vertical fill fraction inside each packed sub-row when `K_L > 1` so adjacent rows stay distinct.
const PACKED_SUBROW_FILL: f64 = 0.85;
/// Exact nanoseconds in one standard day (86,400 s).
const DAY_NS: i128 = 86_400_000_000_000;

/// Exact raw-space comparison key used for deterministic per-lane packing without projection drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PackCoord {
    Numeric(u64),
    Exact(i128),
    /// Date axis with exact whole days and exact sub-day nanoseconds `[0, DAY_NS)`.
    DateSubDay(i128, i128),
}

impl PackCoord {
    fn from_f64(value: f64) -> Self {
        let normalized = if value == 0.0 { 0.0 } else { value };
        let bits = normalized.to_bits();
        let ordered = if bits & (1_u64 << 63) != 0 {
            !bits
        } else {
            bits ^ (1_u64 << 63)
        };
        Self::Numeric(ordered)
    }

    fn date_with_ns(days: i128, ns: i128) -> Result<Self> {
        let extra_days = ns.div_euclid(DAY_NS);
        let rem_ns = ns.rem_euclid(DAY_NS);
        let total_days = days
            .checked_add(extra_days)
            .ok_or_else(|| Error::Data("timeline date endpoint overflows exact days".into()))?;
        Ok(Self::DateSubDay(total_days, rem_ns))
    }
}

impl Ord for PackCoord {
    fn cmp(&self, other: &Self) -> Ordering {
        match (*self, *other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(&b),
            (Self::Exact(a), Self::Exact(b)) => a.cmp(&b),
            (Self::DateSubDay(da, na), Self::DateSubDay(db, nb)) => da.cmp(&db).then(na.cmp(&nb)),
            _ => unreachable!("all spans in one timeline share the same time representation"),
        }
    }
}

impl PartialOrd for PackCoord {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone)]
struct PreparedSpan {
    /// Original 0-based observation slot in the full plot.
    slot: usize,
    /// Display-space horizontal span `[x_lo, x_hi]` (`x_lo <= x_hi`).
    x0: f64,
    x1: f64,
    /// True only when the original raw span had zero duration (`start == end` / `duration == 0`).
    is_zero: bool,
    /// Display-space vertical extent `[y0, y1]` (`y0 < y1`).
    y0: f64,
    y1: f64,
    hue: Option<usize>,
    fill_alpha: ObservationAlpha,
    line_alpha: ObservationAlpha,
    data_position: Option<DataPosition>,
}

#[derive(Debug)]
pub(crate) struct PreparedTimeline {
    spans: Vec<PreparedSpan>,
    hue_levels: Vec<String>,
    has_lane_extent: bool,
    has_categorical_lanes: bool,
    pub(crate) ranges: [Option<(f64, f64)>; 2],
}

fn axis_spec(chart: &PlotDescription, side: usize) -> &crate::layout::AuthoredAxisSpec {
    if side == 0 {
        chart.x_axis_spec()
    } else {
        chart.y_axis_spec()
    }
}

fn ordered_range((a, b): (f64, f64)) -> (f64, f64) {
    (a.min(b), a.max(b))
}

fn validate_scale_domain(scale: &AxisScale, value: f64, role: &str, row: usize) -> Result<()> {
    scale
        .forward(value)
        .map_err(|err| Error::Data(format!("timeline {role} at source row {row}: {err}").into()))?;
    Ok(())
}

fn convert_delta_unit(
    value: f64,
    from: Option<&Unit>,
    to: Option<&Unit>,
    role: &str,
    row: usize,
) -> Result<f64> {
    let Some(from) = from else {
        return Ok(value);
    };
    let Some(to) = to else {
        return Err(Error::Data(
            format!(
                "timeline {role} at source row {row} declares unit {} without a matching base unit",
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

fn convert_point_unit(
    value: f64,
    from: Option<&Unit>,
    to: Option<&Unit>,
    relation: Option<crate::units::Equivalency>,
    role: &str,
    row: usize,
) -> Result<f64> {
    let Some(from) = from else {
        return Ok(value);
    };
    let Some(to) = to else {
        return Err(Error::Data(
            format!(
                "timeline {role} at source row {row} declares unit {} without a matching target unit",
                from.expression()
            )
            .into(),
        ));
    };
    if from.same_representation(to) {
        return Ok(value);
    }
    from.converter_in(to, relation)?.convert(value)
}

struct ResolvedInterval {
    lo: f64,
    hi: f64,
    is_zero: bool,
    pack_start: PackCoord,
    pack_end: PackCoord,
    anchor: Option<DataCoordinate>,
}

fn exact_f64_eq(a: f64, b: f64) -> bool {
    a.partial_cmp(&b) == Some(Ordering::Equal)
}

/// Resolve one horizontal `[start, end]` or `[start, start + duration]` interval in raw units
/// before projecting to the X axis display unit / temporal frame.
#[expect(
    clippy::too_many_lines,
    reason = "numeric and exact temporal interval resolution share one audited pass"
)]
fn resolve_time_interval(
    chart: &PlotDescription,
    temporal: Option<&PreparedTemporalAxis>,
    start: &AxisValues,
    span: &TimelineSpanInput,
    slot: usize,
    source_row: usize,
) -> Result<ResolvedInterval> {
    let spec = axis_spec(chart, 0);
    let scale = &spec.scale;
    let relation = chart.axis_equivalency(0);
    let axis_source_unit = spec.units.as_deref().and_then(|u| u.source.as_ref());
    let target_unit = spec.effective_unit();

    match (start, span) {
        (AxisValues::Numeric(start_num), TimelineSpanInput::End(AxisValues::Numeric(end_num))) => {
            let s_raw = start_num.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline start contains null at source row {source_row}").into(),
                )
            })?;
            let e_raw = end_num.get(slot).flatten().ok_or_else(|| {
                Error::Data(format!("timeline end contains null at source row {source_row}").into())
            })?;
            if !s_raw.is_finite() || !e_raw.is_finite() {
                return Err(Error::Data(
                    format!("timeline start/end must be finite at source row {source_row}").into(),
                ));
            }
            let s_unit = start_num.get_unit().or(axis_source_unit);
            let e_unit = end_num.get_unit().or(axis_source_unit);
            if let (None, Some(eu)) = (s_unit, e_unit) {
                return Err(Error::Data(
                    format!(
                        "timeline end at source row {source_row} declares unit {} but start has no unit",
                        eu.expression()
                    )
                    .into(),
                ));
            }
            let e_in_start =
                convert_point_unit(e_raw, e_unit, s_unit, relation, "end", source_row)?;
            if !e_in_start.is_finite() {
                return Err(Error::Data(
                    format!("timeline end overflows at source row {source_row}").into(),
                ));
            }
            if e_in_start < s_raw {
                return Err(Error::Data(
                    format!(
                        "timeline interval is reversed at source row {source_row} (start {s_raw} > end {e_in_start})"
                    )
                    .into(),
                ));
            }
            let is_zero = exact_f64_eq(e_in_start, s_raw);
            let s_disp =
                convert_point_unit(s_raw, s_unit, target_unit, relation, "start", source_row)?;
            let e_disp =
                convert_point_unit(e_raw, e_unit, target_unit, relation, "end", source_row)?;
            if !s_disp.is_finite() || !e_disp.is_finite() {
                return Err(Error::Data(
                    format!("timeline endpoint overflows display unit at source row {source_row}")
                        .into(),
                ));
            }
            if !is_zero && exact_f64_eq(s_disp, e_disp) {
                return Err(Error::Data(
                    format!("timeline interval collapses to zero width at source row {source_row}")
                        .into(),
                ));
            }
            validate_scale_domain(scale, s_disp, "start", source_row)?;
            validate_scale_domain(scale, e_disp, "end", source_row)?;
            let anchor =
                DataCoordinate::numeric(NumericCoordinate(s_disp, target_unit.or(s_unit).cloned()))
                    .ok();
            Ok(ResolvedInterval {
                lo: s_disp.min(e_disp),
                hi: s_disp.max(e_disp),
                is_zero,
                pack_start: PackCoord::from_f64(s_raw),
                pack_end: PackCoord::from_f64(e_in_start),
                anchor,
            })
        }
        (
            AxisValues::Numeric(start_num),
            TimelineSpanInput::Duration(AxisValues::Numeric(dur_num)),
        ) => {
            let s_raw = start_num.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline start contains null at source row {source_row}").into(),
                )
            })?;
            let d_raw = dur_num.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline duration contains null at source row {source_row}").into(),
                )
            })?;
            if !s_raw.is_finite() || !d_raw.is_finite() {
                return Err(Error::Data(
                    format!("timeline start/duration must be finite at source row {source_row}")
                        .into(),
                ));
            }
            if d_raw < 0.0 {
                return Err(Error::Data(
                    format!(
                        "timeline duration must be nonnegative at source row {source_row}, got {d_raw}"
                    )
                    .into(),
                ));
            }
            let s_unit = start_num.get_unit().or(axis_source_unit);
            let d_unit = dur_num.get_unit();
            let d_in_start = convert_delta_unit(d_raw, d_unit, s_unit, "duration", source_row)?;
            if !d_in_start.is_finite() || d_in_start < 0.0 {
                return Err(Error::Data(
                    format!("timeline duration invalid after unit conversion at source row {source_row}")
                        .into(),
                ));
            }
            let is_zero = d_raw == 0.0;
            let e_raw = s_raw + d_in_start;
            if !e_raw.is_finite() {
                return Err(Error::Data(
                    format!("timeline start + duration overflows at source row {source_row}")
                        .into(),
                ));
            }
            if !is_zero && e_raw <= s_raw {
                return Err(Error::Data(
                    format!(
                        "timeline positive duration collapses into start at source row {source_row}"
                    )
                    .into(),
                ));
            }
            let s_disp =
                convert_point_unit(s_raw, s_unit, target_unit, relation, "start", source_row)?;
            let e_disp =
                convert_point_unit(e_raw, s_unit, target_unit, relation, "end", source_row)?;
            if !s_disp.is_finite() || !e_disp.is_finite() {
                return Err(Error::Data(
                    format!("timeline endpoint overflows display unit at source row {source_row}")
                        .into(),
                ));
            }
            if !is_zero && exact_f64_eq(s_disp, e_disp) {
                return Err(Error::Data(
                    format!("timeline interval collapses to zero width at source row {source_row}")
                        .into(),
                ));
            }
            validate_scale_domain(scale, s_disp, "start", source_row)?;
            validate_scale_domain(scale, e_disp, "end", source_row)?;
            let anchor =
                DataCoordinate::numeric(NumericCoordinate(s_disp, target_unit.or(s_unit).cloned()))
                    .ok();
            Ok(ResolvedInterval {
                lo: s_disp.min(e_disp),
                hi: s_disp.max(e_disp),
                is_zero,
                pack_start: PackCoord::from_f64(s_raw),
                pack_end: PackCoord::from_f64(e_raw),
                anchor,
            })
        }
        (AxisValues::Instant(starts), TimelineSpanInput::End(AxisValues::Instant(ends))) => {
            let axis = temporal.ok_or_else(|| {
                Error::Render("timeline temporal start requires prepared temporal x-axis".into())
            })?;
            let s = starts.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline start contains null at source row {source_row}").into(),
                )
            })?;
            let e = ends.get(slot).flatten().ok_or_else(|| {
                Error::Data(format!("timeline end contains null at source row {source_row}").into())
            })?;
            let s_ns = s.unix_ns();
            let e_ns = e.unix_ns();
            if e_ns < s_ns {
                return Err(Error::Data(
                    format!("timeline interval is reversed at source row {source_row}").into(),
                ));
            }
            let is_zero = e_ns == s_ns;
            let s_disp = axis.to_display(s_ns)?;
            let e_disp = axis.to_display(e_ns)?;
            if !is_zero && exact_f64_eq(s_disp, e_disp) {
                return Err(Error::Data(
                    format!("timeline interval collapses to zero width at source row {source_row}")
                        .into(),
                ));
            }
            validate_scale_domain(scale, s_disp, "start", source_row)?;
            validate_scale_domain(scale, e_disp, "end", source_row)?;
            Ok(ResolvedInterval {
                lo: s_disp.min(e_disp),
                hi: s_disp.max(e_disp),
                is_zero,
                pack_start: PackCoord::Exact(s_ns),
                pack_end: PackCoord::Exact(e_ns),
                anchor: Some(DataCoordinate::instant(s.clone())),
            })
        }
        (AxisValues::Instant(starts), TimelineSpanInput::Duration(AxisValues::Duration(durs))) => {
            let axis = temporal.ok_or_else(|| {
                Error::Render("timeline temporal start requires prepared temporal x-axis".into())
            })?;
            let s = starts.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline start contains null at source row {source_row}").into(),
                )
            })?;
            let d = durs.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline duration contains null at source row {source_row}").into(),
                )
            })?;
            let s_ns = s.unix_ns();
            let d_ns = d.nanoseconds();
            if d_ns < 0 {
                return Err(Error::Data(
                    format!("timeline duration must be nonnegative at source row {source_row}")
                        .into(),
                ));
            }
            let e_ns = s_ns.checked_add(d_ns).ok_or_else(|| {
                Error::Data(
                    format!("timeline instant + duration overflows at source row {source_row}")
                        .into(),
                )
            })?;
            let _ = crate::data::Timestamp::from_unix_ns(e_ns).map_err(|err| {
                Error::Data(
                    format!("timeline instant endpoint at source row {source_row}: {err}").into(),
                )
            })?;
            let is_zero = d_ns == 0;
            let s_disp = axis.to_display(s_ns)?;
            let e_disp = axis.to_display(e_ns)?;
            if !is_zero && exact_f64_eq(s_disp, e_disp) {
                return Err(Error::Data(
                    format!("timeline interval collapses to zero width at source row {source_row}")
                        .into(),
                ));
            }
            validate_scale_domain(scale, s_disp, "start", source_row)?;
            validate_scale_domain(scale, e_disp, "end", source_row)?;
            Ok(ResolvedInterval {
                lo: s_disp.min(e_disp),
                hi: s_disp.max(e_disp),
                is_zero,
                pack_start: PackCoord::Exact(s_ns),
                pack_end: PackCoord::Exact(e_ns),
                anchor: Some(DataCoordinate::instant(s.clone())),
            })
        }
        (AxisValues::Duration(starts), TimelineSpanInput::End(AxisValues::Duration(ends))) => {
            let axis = temporal.ok_or_else(|| {
                Error::Render("timeline temporal start requires prepared temporal x-axis".into())
            })?;
            let s = starts.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline start contains null at source row {source_row}").into(),
                )
            })?;
            let e = ends.get(slot).flatten().ok_or_else(|| {
                Error::Data(format!("timeline end contains null at source row {source_row}").into())
            })?;
            let s_ns = s.nanoseconds();
            let e_ns = e.nanoseconds();
            if e_ns < s_ns {
                return Err(Error::Data(
                    format!("timeline interval is reversed at source row {source_row}").into(),
                ));
            }
            let is_zero = e_ns == s_ns;
            let s_disp = axis.to_display(s_ns)?;
            let e_disp = axis.to_display(e_ns)?;
            if !is_zero && exact_f64_eq(s_disp, e_disp) {
                return Err(Error::Data(
                    format!("timeline interval collapses to zero width at source row {source_row}")
                        .into(),
                ));
            }
            validate_scale_domain(scale, s_disp, "start", source_row)?;
            validate_scale_domain(scale, e_disp, "end", source_row)?;
            Ok(ResolvedInterval {
                lo: s_disp.min(e_disp),
                hi: s_disp.max(e_disp),
                is_zero,
                pack_start: PackCoord::Exact(s_ns),
                pack_end: PackCoord::Exact(e_ns),
                anchor: Some(DataCoordinate::duration(s)),
            })
        }
        (AxisValues::Duration(starts), TimelineSpanInput::Duration(AxisValues::Duration(durs))) => {
            let axis = temporal.ok_or_else(|| {
                Error::Render("timeline temporal start requires prepared temporal x-axis".into())
            })?;
            let s = starts.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline start contains null at source row {source_row}").into(),
                )
            })?;
            let d = durs.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline duration contains null at source row {source_row}").into(),
                )
            })?;
            let s_ns = s.nanoseconds();
            let d_ns = d.nanoseconds();
            if d_ns < 0 {
                return Err(Error::Data(
                    format!("timeline duration must be nonnegative at source row {source_row}")
                        .into(),
                ));
            }
            let e_ns = s_ns.checked_add(d_ns).ok_or_else(|| {
                Error::Data(
                    format!("timeline duration endpoint overflows at source row {source_row}")
                        .into(),
                )
            })?;
            let is_zero = d_ns == 0;
            let s_disp = axis.to_display(s_ns)?;
            let e_disp = axis.to_display(e_ns)?;
            if !is_zero && exact_f64_eq(s_disp, e_disp) {
                return Err(Error::Data(
                    format!("timeline interval collapses to zero width at source row {source_row}")
                        .into(),
                ));
            }
            validate_scale_domain(scale, s_disp, "start", source_row)?;
            validate_scale_domain(scale, e_disp, "end", source_row)?;
            Ok(ResolvedInterval {
                lo: s_disp.min(e_disp),
                hi: s_disp.max(e_disp),
                is_zero,
                pack_start: PackCoord::Exact(s_ns),
                pack_end: PackCoord::Exact(e_ns),
                anchor: Some(DataCoordinate::duration(s)),
            })
        }
        (AxisValues::Date(starts), TimelineSpanInput::End(AxisValues::Date(ends))) => {
            let axis = temporal.ok_or_else(|| {
                Error::Render("timeline temporal start requires prepared temporal x-axis".into())
            })?;
            let s = starts.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline start contains null at source row {source_row}").into(),
                )
            })?;
            let e = ends.get(slot).flatten().ok_or_else(|| {
                Error::Data(format!("timeline end contains null at source row {source_row}").into())
            })?;
            let s_days = i128::from(s.days_since_epoch());
            let e_days = i128::from(e.days_since_epoch());
            if e_days < s_days {
                return Err(Error::Data(
                    format!("timeline interval is reversed at source row {source_row}").into(),
                ));
            }
            let is_zero = e_days == s_days;
            let s_disp = axis.to_display(s_days)?;
            let e_disp = axis.to_display(e_days)?;
            if !is_zero && exact_f64_eq(s_disp, e_disp) {
                return Err(Error::Data(
                    format!("timeline interval collapses to zero width at source row {source_row}")
                        .into(),
                ));
            }
            validate_scale_domain(scale, s_disp, "start", source_row)?;
            validate_scale_domain(scale, e_disp, "end", source_row)?;
            Ok(ResolvedInterval {
                lo: s_disp.min(e_disp),
                hi: s_disp.max(e_disp),
                is_zero,
                pack_start: PackCoord::DateSubDay(s_days, 0),
                pack_end: PackCoord::DateSubDay(e_days, 0),
                anchor: Some(DataCoordinate::date(s)),
            })
        }
        (AxisValues::Date(starts), TimelineSpanInput::Duration(AxisValues::Duration(durs))) => {
            let axis = temporal.ok_or_else(|| {
                Error::Render("timeline temporal start requires prepared temporal x-axis".into())
            })?;
            let s = starts.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline start contains null at source row {source_row}").into(),
                )
            })?;
            let d = durs.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline duration contains null at source row {source_row}").into(),
                )
            })?;
            let s_days = i128::from(s.days_since_epoch());
            let d_ns = d.nanoseconds();
            if d_ns < 0 {
                return Err(Error::Data(
                    format!("timeline duration must be nonnegative at source row {source_row}")
                        .into(),
                ));
            }
            let is_zero = d_ns == 0;
            let s_disp = axis.to_display(s_days)?;
            let e_disp = if d_ns % DAY_NS == 0 {
                let end_days = s_days.checked_add(d_ns / DAY_NS).ok_or_else(|| {
                    Error::Data(
                        format!("timeline date + duration overflows at source row {source_row}")
                            .into(),
                    )
                })?;
                let day_i64 = i64::try_from(end_days).map_err(|_| {
                    Error::Data(
                        format!("timeline date endpoint exceeds calendar range at source row {source_row}")
                            .into(),
                    )
                })?;
                let _ = crate::data::Date::from_days_since_epoch(day_i64).map_err(|err| {
                    Error::Data(
                        format!("timeline date endpoint at source row {source_row}: {err}").into(),
                    )
                })?;
                axis.to_display(end_days)?
            } else {
                use num_bigint::{BigInt, BigUint};
                let whole_days = d_ns / DAY_NS;
                let end_floor = s_days.checked_add(whole_days).ok_or_else(|| {
                    Error::Data(
                        format!("timeline date + duration overflows at source row {source_row}")
                            .into(),
                    )
                })?;
                let _ = i64::try_from(end_floor)
                    .ok()
                    .and_then(|d| crate::data::Date::from_days_since_epoch(d).ok())
                    .ok_or_else(|| {
                        Error::Data(
                            format!("timeline date endpoint exceeds calendar range at source row {source_row}")
                                .into(),
                        )
                    })?;
                let offset = crate::numeric::binary::signed_ratio(
                    BigInt::from(d_ns),
                    BigUint::from(DAY_NS.unsigned_abs()) * BigUint::from(axis.divisor),
                )?;
                let end = s_disp + offset;
                if !end.is_finite() {
                    return Err(Error::Data(
                        format!("timeline date endpoint overflows at source row {source_row}")
                            .into(),
                    ));
                }
                end
            };
            if !is_zero && exact_f64_eq(s_disp, e_disp) {
                return Err(Error::Data(
                    format!("timeline interval collapses to zero width at source row {source_row}")
                        .into(),
                ));
            }
            validate_scale_domain(scale, s_disp, "start", source_row)?;
            validate_scale_domain(scale, e_disp, "end", source_row)?;
            Ok(ResolvedInterval {
                lo: s_disp.min(e_disp),
                hi: s_disp.max(e_disp),
                is_zero,
                pack_start: PackCoord::DateSubDay(s_days, 0),
                pack_end: PackCoord::date_with_ns(s_days, d_ns)?,
                anchor: Some(DataCoordinate::date(s)),
            })
        }
        _ => Err(Error::Data(
            "timeline start and end/duration kinds are incompatible".into(),
        )),
    }
}

/// Resolve one per-entity vertical `[lane_lower, lane_lower + lane_height]` extent in raw Y units
/// before projecting to the Y axis display unit / temporal frame.
#[expect(
    clippy::too_many_lines,
    reason = "numeric and exact temporal vertical extent resolution share one audited pass"
)]
fn resolve_lane_extent_row(
    chart: &PlotDescription,
    temporal: Option<&PreparedTemporalAxis>,
    extent: &TimelineLaneExtent,
    slot: usize,
    source_row: usize,
) -> Result<(f64, f64, Option<DataCoordinate>)> {
    let spec = axis_spec(chart, 1);
    let scale = &spec.scale;
    let relation = chart.axis_equivalency(1);
    let axis_source_unit = spec.units.as_deref().and_then(|u| u.source.as_ref());
    let target_unit = spec.effective_unit();

    match (&extent.lower, &extent.height) {
        (AxisValues::Numeric(lower_num), AxisValues::Numeric(height_num)) => {
            let lo_raw = lower_num.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline lane_lower contains null at source row {source_row}").into(),
                )
            })?;
            let ht_raw = height_num.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline lane_height contains null at source row {source_row}").into(),
                )
            })?;
            if !lo_raw.is_finite() || !ht_raw.is_finite() {
                return Err(Error::Data(
                    format!(
                        "timeline lane_lower/lane_height must be finite at source row {source_row}"
                    )
                    .into(),
                ));
            }
            if ht_raw <= 0.0 {
                return Err(Error::Data(
                    format!(
                        "timeline lane_height must be positive at source row {source_row}, got {ht_raw}"
                    )
                    .into(),
                ));
            }
            let lo_unit = lower_num.get_unit().or(axis_source_unit);
            let ht_unit = height_num.get_unit();
            let ht_in_lower =
                convert_delta_unit(ht_raw, ht_unit, lo_unit, "lane_height", source_row)?;
            if !ht_in_lower.is_finite() || ht_in_lower <= 0.0 {
                return Err(Error::Data(
                    format!(
                        "timeline lane_height invalid after unit conversion at source row {source_row}"
                    )
                    .into(),
                ));
            }
            let upper_raw = lo_raw + ht_in_lower;
            if !upper_raw.is_finite() {
                return Err(Error::Data(
                    format!(
                        "timeline lane_lower + lane_height overflows at source row {source_row}"
                    )
                    .into(),
                ));
            }
            if upper_raw <= lo_raw {
                return Err(Error::Data(
                    format!(
                        "timeline positive lane_height collapses into lane_lower at source row {source_row}"
                    )
                    .into(),
                ));
            }
            let lo_disp = convert_point_unit(
                lo_raw,
                lo_unit,
                target_unit,
                relation,
                "lane_lower",
                source_row,
            )?;
            let hi_disp = convert_point_unit(
                upper_raw,
                lo_unit,
                target_unit,
                relation,
                "lane_upper",
                source_row,
            )?;
            if !lo_disp.is_finite() || !hi_disp.is_finite() {
                return Err(Error::Data(
                    format!(
                        "timeline lane endpoint overflows display unit at source row {source_row}"
                    )
                    .into(),
                ));
            }
            if exact_f64_eq(lo_disp, hi_disp) {
                return Err(Error::Data(
                    format!(
                        "timeline lane_extent collapses to zero height at source row {source_row}"
                    )
                    .into(),
                ));
            }
            validate_scale_domain(scale, lo_disp, "lane_lower", source_row)?;
            validate_scale_domain(scale, hi_disp, "lane_upper", source_row)?;
            let anchor = DataCoordinate::numeric(NumericCoordinate(
                lo_disp,
                target_unit.or(lo_unit).cloned(),
            ))
            .ok();
            Ok((lo_disp.min(hi_disp), lo_disp.max(hi_disp), anchor))
        }
        (AxisValues::Instant(lowers), AxisValues::Duration(heights)) => {
            let axis = temporal.ok_or_else(|| {
                Error::Render(
                    "timeline temporal lane_lower requires prepared temporal y-axis".into(),
                )
            })?;
            let lo = lowers.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline lane_lower contains null at source row {source_row}").into(),
                )
            })?;
            let ht = heights.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline lane_height contains null at source row {source_row}").into(),
                )
            })?;
            let ht_ns = ht.nanoseconds();
            if ht_ns <= 0 {
                return Err(Error::Data(
                    format!("timeline lane_height must be positive at source row {source_row}")
                        .into(),
                ));
            }
            let lo_ns = lo.unix_ns();
            let upper_ns = lo_ns.checked_add(ht_ns).ok_or_else(|| {
                Error::Data(
                    format!(
                        "timeline lane_lower + lane_height overflows at source row {source_row}"
                    )
                    .into(),
                )
            })?;
            let _ = crate::data::Timestamp::from_unix_ns(upper_ns).map_err(|err| {
                Error::Data(
                    format!("timeline lane upper instant at source row {source_row}: {err}").into(),
                )
            })?;
            let lo_disp = axis.to_display(lo_ns)?;
            let hi_disp = axis.to_display(upper_ns)?;
            if exact_f64_eq(lo_disp, hi_disp) {
                return Err(Error::Data(
                    format!(
                        "timeline lane_extent collapses to zero height at source row {source_row}"
                    )
                    .into(),
                ));
            }
            validate_scale_domain(scale, lo_disp, "lane_lower", source_row)?;
            validate_scale_domain(scale, hi_disp, "lane_upper", source_row)?;
            Ok((
                lo_disp.min(hi_disp),
                lo_disp.max(hi_disp),
                Some(DataCoordinate::instant(lo.clone())),
            ))
        }
        (AxisValues::Duration(lowers), AxisValues::Duration(heights)) => {
            let axis = temporal.ok_or_else(|| {
                Error::Render(
                    "timeline temporal lane_lower requires prepared temporal y-axis".into(),
                )
            })?;
            let lo = lowers.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline lane_lower contains null at source row {source_row}").into(),
                )
            })?;
            let ht = heights.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline lane_height contains null at source row {source_row}").into(),
                )
            })?;
            let ht_ns = ht.nanoseconds();
            if ht_ns <= 0 {
                return Err(Error::Data(
                    format!("timeline lane_height must be positive at source row {source_row}")
                        .into(),
                ));
            }
            let lo_ns = lo.nanoseconds();
            let upper_ns = lo_ns.checked_add(ht_ns).ok_or_else(|| {
                Error::Data(
                    format!(
                        "timeline lane_lower + lane_height overflows at source row {source_row}"
                    )
                    .into(),
                )
            })?;
            let lo_disp = axis.to_display(lo_ns)?;
            let hi_disp = axis.to_display(upper_ns)?;
            if exact_f64_eq(lo_disp, hi_disp) {
                return Err(Error::Data(
                    format!(
                        "timeline lane_extent collapses to zero height at source row {source_row}"
                    )
                    .into(),
                ));
            }
            validate_scale_domain(scale, lo_disp, "lane_lower", source_row)?;
            validate_scale_domain(scale, hi_disp, "lane_upper", source_row)?;
            Ok((
                lo_disp.min(hi_disp),
                lo_disp.max(hi_disp),
                Some(DataCoordinate::duration(lo)),
            ))
        }
        (AxisValues::Date(lowers), AxisValues::Duration(heights)) => {
            let axis = temporal.ok_or_else(|| {
                Error::Render(
                    "timeline temporal lane_lower requires prepared temporal y-axis".into(),
                )
            })?;
            let lo = lowers.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline lane_lower contains null at source row {source_row}").into(),
                )
            })?;
            let ht = heights.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("timeline lane_height contains null at source row {source_row}").into(),
                )
            })?;
            let ht_ns = ht.nanoseconds();
            if ht_ns <= 0 {
                return Err(Error::Data(
                    format!("timeline lane_height must be positive at source row {source_row}")
                        .into(),
                ));
            }
            let lo_days = i128::from(lo.days_since_epoch());
            let lo_disp = axis.to_display(lo_days)?;
            let hi_disp = if ht_ns % DAY_NS == 0 {
                let end_days = lo_days.checked_add(ht_ns / DAY_NS).ok_or_else(|| {
                    Error::Data(
                        format!(
                            "timeline lane_lower + lane_height overflows at source row {source_row}"
                        )
                        .into(),
                    )
                })?;
                let day_i64 = i64::try_from(end_days).map_err(|_| {
                    Error::Data(
                        format!(
                            "timeline lane upper date exceeds calendar range at source row {source_row}"
                        )
                        .into(),
                    )
                })?;
                let _ = crate::data::Date::from_days_since_epoch(day_i64).map_err(|err| {
                    Error::Data(
                        format!("timeline lane upper date at source row {source_row}: {err}")
                            .into(),
                    )
                })?;
                axis.to_display(end_days)?
            } else {
                use num_bigint::{BigInt, BigUint};
                let whole_days = ht_ns / DAY_NS;
                let end_floor = lo_days.checked_add(whole_days).ok_or_else(|| {
                    Error::Data(
                        format!(
                            "timeline lane_lower + lane_height overflows at source row {source_row}"
                        )
                        .into(),
                    )
                })?;
                let _ = i64::try_from(end_floor)
                    .ok()
                    .and_then(|d| crate::data::Date::from_days_since_epoch(d).ok())
                    .ok_or_else(|| {
                        Error::Data(
                            format!(
                                "timeline lane upper date exceeds calendar range at source row {source_row}"
                            )
                            .into(),
                        )
                    })?;
                let offset = crate::numeric::binary::signed_ratio(
                    BigInt::from(ht_ns),
                    BigUint::from(DAY_NS.unsigned_abs()) * BigUint::from(axis.divisor),
                )?;
                let end = lo_disp + offset;
                if !end.is_finite() {
                    return Err(Error::Data(
                        format!("timeline lane upper date overflows at source row {source_row}")
                            .into(),
                    ));
                }
                end
            };
            if exact_f64_eq(lo_disp, hi_disp) {
                return Err(Error::Data(
                    format!(
                        "timeline lane_extent collapses to zero height at source row {source_row}"
                    )
                    .into(),
                ));
            }
            validate_scale_domain(scale, lo_disp, "lane_lower", source_row)?;
            validate_scale_domain(scale, hi_disp, "lane_upper", source_row)?;
            Ok((
                lo_disp.min(hi_disp),
                lo_disp.max(hi_disp),
                Some(DataCoordinate::date(lo)),
            ))
        }
        _ => Err(Error::Data(
            "timeline lane_lower and lane_height kinds are incompatible".into(),
        )),
    }
}

/// Deterministic, per-lane isolated packing in `O(m log m)`.
///
/// Each lane packs ONLY its own spans, sorted stably by `(start, end, order_index)`.
/// Touching positive spans (`e1 == s2`) share a sub-row; overlapping spans or any
/// zero-duration event touching another endpoint gets a distinct sub-row.
/// Returns `(sub_row, total_sub_rows_in_lane)` per span index in `spans`.
fn pack_lane_isolated(
    indices: &[usize],
    pack_bounds: &[(PackCoord, PackCoord, bool)],
) -> Result<(Vec<(usize, usize)>, usize)> {
    let mut ordered: Vec<(PackCoord, PackCoord, bool, usize)> = Vec::new();
    reserve_source(&mut ordered, indices.len())?;
    for &idx in indices {
        crate::operation::check()?;
        let (s, e, is_zero) = pack_bounds[idx];
        ordered.push((s, e, is_zero, idx));
    }
    ordered.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.3.cmp(&b.3)));

    // Min-heap keyed by `(last_end, last_was_zero, sub_row)` so earliest-ending non-conflicting
    // sub-row is reused deterministically. Note `false < true`, so non-zero endings are tried
    // before zero-duration endings at the exact same coordinate.
    let mut active: BinaryHeap<Reverse<(PackCoord, bool, usize)>> = BinaryHeap::new();
    let mut sub_row_count: usize = 0;
    let mut assignments: Vec<(usize, usize)> = Vec::new();
    reserve_source(&mut assignments, ordered.len())?;

    for (start, end, is_zero, idx) in ordered {
        crate::operation::check()?;
        let reuse = active
            .peek()
            .and_then(|&Reverse((last_end, last_zero, row))| {
                let can_share = match start.cmp(&last_end) {
                    Ordering::Greater => true,
                    Ordering::Equal => !is_zero && !last_zero,
                    Ordering::Less => false,
                };
                can_share.then_some(row)
            });
        let sub_row = if let Some(row) = reuse {
            active.pop();
            row
        } else {
            let row = sub_row_count;
            sub_row_count += 1;
            row
        };
        active.push(Reverse((end, is_zero, sub_row)));
        assignments.push((idx, sub_row));
    }

    Ok((assignments, sub_row_count.max(1)))
}

fn lane_subrow_y_extent(lane_index: usize, sub_row: usize, sub_row_count: usize) -> (f64, f64) {
    let pad = 0.5 * (1.0 - CATEGORICAL_LANE_FILL);
    let band_lo = lane_index as f64 + pad;
    if sub_row_count <= 1 {
        return (band_lo, band_lo + CATEGORICAL_LANE_FILL);
    }
    let sub_slot = CATEGORICAL_LANE_FILL / (sub_row_count as f64);
    let sub_center = band_lo + (sub_row as f64 + 0.5) * sub_slot;
    let half_h = 0.5 * sub_slot * PACKED_SUBROW_FILL;
    (sub_center - half_h, sub_center + half_h)
}

#[derive(Default)]
struct OrderedLevels {
    indices: HashMap<String, usize>,
    labels: Vec<String>,
}

impl OrderedLevels {
    fn index(&mut self, name: &str) -> Result<usize> {
        if let Some(&idx) = self.indices.get(name) {
            return Ok(idx);
        }
        let idx = self.labels.len();
        reserve_source(&mut self.labels, 1)?;
        self.indices.insert(copy_source_string(name)?, idx);
        self.labels.push(copy_source_string(name)?);
        Ok(idx)
    }
}

struct ResolvedCategoricalLanes {
    lane_count: usize,
    lane_labels: Option<Vec<String>>,
    row_lane_indices: Vec<usize>,
}

fn resolve_categorical_lanes(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    lanes: Option<&crate::CategoryValues>,
) -> Result<ResolvedCategoricalLanes> {
    let count = data.height();
    let mut row_lane_indices = Vec::new();
    reserve_source(&mut row_lane_indices, count)?;

    let Some(lanes) = lanes else {
        row_lane_indices.resize(count, 0);
        return Ok(ResolvedCategoricalLanes {
            lane_count: 1,
            lane_labels: None,
            row_lane_indices,
        });
    };

    let shared_y = chart.facet_scales_spec().shared()[1];
    let mut ordered = OrderedLevels::default();
    if shared_y {
        for slot in 0..lanes.len() {
            crate::operation::check()?;
            let label = lanes.get(slot).flatten().ok_or_else(|| {
                Error::Data(format!("timeline lane contains null at row {slot}").into())
            })?;
            ordered.index(label)?;
        }
    }

    for row in 0..count {
        crate::operation::check()?;
        let slot = data.row_index(row);
        let label =
            crate::data::strict_category_at(lanes, slot, data.source_row(row), "timeline lane")?;
        let idx = ordered.index(label)?;
        row_lane_indices.push(idx);
    }

    let lane_count = ordered.labels.len().max(1);
    Ok(ResolvedCategoricalLanes {
        lane_count,
        lane_labels: Some(ordered.labels),
        row_lane_indices,
    })
}

pub(crate) type PreparedTimelineResult =
    (PreparedTimeline, [Option<Vec<String>>; 2], Vec<CategoryKey>);

impl PreparedTimeline {
    #[expect(
        clippy::too_many_lines,
        reason = "validates timeline inputs, resolves raw intervals/extents, packs per lane, and collects hue/alpha metadata"
    )]
    pub(crate) fn new(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
    ) -> Result<PreparedTimelineResult> {
        data.validate_row_source()?;
        let PlotInput::Timeline {
            start,
            span,
            lanes,
            lane_extent,
            overlap,
        } = chart.input_ref()
        else {
            return Err(Error::Render("timeline: mismatched plot input".into()));
        };

        validate_span_input(start, span)?;
        validate_lane_placement(start.len(), lanes.as_ref(), lane_extent.as_ref(), *overlap)?;

        if start.is_empty() {
            return Err(Error::Data("timeline: no spans".into()));
        }

        let count = data.height();
        if let Some(group) = chart.legend_group_values() {
            if group.len() != chart.row_count() {
                return Err(Error::Data(
                    format!(
                        "timeline: group has {} rows for {} observations",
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
                    "group",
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

        let fill_alpha_spec =
            chart.prepare_alpha(AlphaTarget::Fill, AlphaUnitKind::Observation, &[])?;
        let line_alpha_spec =
            chart.prepare_alpha(AlphaTarget::Line, AlphaUnitKind::Observation, &[])?;

        let x_temporal = data.resolved_temporal_axis(0)?;
        let y_temporal = if lane_extent.is_some() {
            data.resolved_temporal_axis(1)?
        } else {
            None
        };

        let mut hue_levels = OrderedLevels::default();
        let hue_col = chart.legend_hue_values();

        // Resolve time intervals, alpha, and hue for every row in this panel.
        let mut intervals = Vec::new();
        let mut pack_bounds = Vec::new();
        let mut row_slots = Vec::new();
        let mut row_hues = Vec::new();
        let mut row_fill_alphas = Vec::new();
        let mut row_line_alphas = Vec::new();
        reserve_source(&mut intervals, count)?;
        reserve_source(&mut pack_bounds, count)?;
        reserve_source(&mut row_slots, count)?;
        reserve_source(&mut row_hues, count)?;
        reserve_source(&mut row_fill_alphas, count)?;
        reserve_source(&mut row_line_alphas, count)?;

        let mut x_range: Option<(f64, f64)> = None;
        for row in 0..count {
            crate::operation::check()?;
            let slot = data.row_index(row);
            let source_row = data.source_row(row);
            let interval =
                resolve_time_interval(chart, x_temporal.as_ref(), start, span, slot, source_row)?;
            x_range = Some(match x_range {
                None => (interval.lo, interval.hi),
                Some((lo, hi)) => (lo.min(interval.lo), hi.max(interval.hi)),
            });
            pack_bounds.push((interval.pack_start, interval.pack_end, interval.is_zero));
            intervals.push(interval);

            let fill_alpha = ObservationAlpha::resolve(data, &fill_alpha_spec, row)?;
            let line_alpha = ObservationAlpha::resolve(data, &line_alpha_spec, row)?;
            let hue = hue_col
                .map(|column| {
                    let label = crate::data::strict_category_at(column, slot, source_row, "hue")?;
                    hue_levels.index(label)
                })
                .transpose()?;
            row_slots.push(slot);
            row_hues.push(hue);
            row_fill_alphas.push(fill_alpha);
            row_line_alphas.push(line_alpha);
        }

        let mut spans = Vec::new();
        reserve_source(&mut spans, count)?;
        let (y_range, y_categories, has_lane_extent, has_categorical_lanes) = if let Some(extent) =
            lane_extent.as_ref()
        {
            let mut y_bounds: Option<(f64, f64)> = None;
            for row in 0..count {
                crate::operation::check()?;
                let slot = row_slots[row];
                let source_row = data.source_row(row);
                let (y0, y1, y_anchor) =
                    resolve_lane_extent_row(chart, y_temporal.as_ref(), extent, slot, source_row)?;
                y_bounds = Some(match y_bounds {
                    None => (y0, y1),
                    Some((lo, hi)) => (lo.min(y0), hi.max(y1)),
                });
                let interval = &intervals[row];
                let data_position = match (&interval.anchor, y_anchor) {
                    (Some(x_coord), Some(y_coord)) => {
                        Some(DataPosition::new(x_coord.clone(), y_coord))
                    }
                    _ => None,
                };
                spans.push(PreparedSpan {
                    slot,
                    x0: interval.lo,
                    x1: interval.hi,
                    is_zero: interval.is_zero,
                    y0,
                    y1,
                    hue: row_hues[row],
                    fill_alpha: row_fill_alphas[row],
                    line_alpha: row_line_alphas[row],
                    data_position,
                });
            }
            (y_bounds, None, true, false)
        } else {
            let resolved = resolve_categorical_lanes(chart, data, lanes.as_ref())?;
            let mut row_subrows: Vec<(usize, usize)> = vec![(0, 1); count];
            if *overlap == TimelineOverlap::Pack && count > 0 {
                let mut by_lane: Vec<Vec<usize>> = vec![Vec::new(); resolved.lane_count];
                for (row, &lane_idx) in resolved.row_lane_indices.iter().enumerate() {
                    crate::operation::check()?;
                    by_lane[lane_idx].push(row);
                }
                for lane_rows in &by_lane {
                    if lane_rows.is_empty() {
                        continue;
                    }
                    let (assignments, sub_count) = pack_lane_isolated(lane_rows, &pack_bounds)?;
                    for (row, sub_row) in assignments {
                        row_subrows[row] = (sub_row, sub_count);
                    }
                }
            }
            for row in 0..count {
                crate::operation::check()?;
                let slot = row_slots[row];
                let lane_idx = resolved.row_lane_indices[row];
                let (sub_row, sub_count) = row_subrows[row];
                let (y0, y1) = lane_subrow_y_extent(lane_idx, sub_row, sub_count);
                let interval = &intervals[row];
                let y_anchor = lanes
                    .as_ref()
                    .and_then(|col| col.key_at(slot))
                    .map(DataCoordinate::key);
                let data_position = match (&interval.anchor, y_anchor) {
                    (Some(x_coord), Some(y_coord)) => {
                        Some(DataPosition::new(x_coord.clone(), y_coord))
                    }
                    _ => None,
                };
                spans.push(PreparedSpan {
                    slot,
                    x0: interval.lo,
                    x1: interval.hi,
                    is_zero: interval.is_zero,
                    y0,
                    y1,
                    hue: row_hues[row],
                    fill_alpha: row_fill_alphas[row],
                    line_alpha: row_line_alphas[row],
                    data_position,
                });
            }
            let y_bounds = Some((0.0, resolved.lane_count.max(1) as f64));
            (y_bounds, resolved.lane_labels, false, lanes.is_some())
        };

        let hue_labels = hue_levels.labels;
        let mut hues = Vec::new();
        if let Some(source) = hue_col {
            reserve_source(&mut hues, hue_labels.len())?;
            let field = source.raw_field();
            for label in &hue_labels {
                hues.push(CategoryKey::from_raw(
                    field.clone(),
                    source.raw_category(label)?,
                ));
            }
        }
        chart.validate_categorical_colors(hue_labels.iter().map(String::as_str))?;

        Ok((
            Self {
                spans,
                hue_levels: hue_labels,
                has_lane_extent,
                has_categorical_lanes,
                ranges: [x_range, y_range],
            },
            [None, y_categories],
            hues,
        ))
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.spans.len() as u128
    }

    pub(crate) fn color_keys(&self) -> impl Iterator<Item = &str> + Clone {
        self.hue_levels.iter().map(String::as_str)
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<std::sync::Arc<CategoryColors>> {
        if let Some(global) = binding.parent.as_deref() {
            binding.resolve(global.values(), theme, resources)
        } else {
            binding.resolve(self.color_keys(), theme, resources)
        }
    }

    pub(crate) fn group_order(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
    ) -> Result<Vec<usize>> {
        if let Some(global) = binding.parent.as_deref() {
            let mut order = Vec::new();
            reserve_source(&mut order, self.hue_levels.len())?;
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
    ) -> Result<Vec<GuideSourceKey>> {
        let colors = self.resolved_colors(binding, theme, operation)?;
        let mut entries = Vec::new();
        if chart.hue_col().is_some() {
            let has_only_zero = !self.spans.is_empty() && self.spans.iter().all(|s| s.is_zero);
            reserve_source(&mut entries, order.len())?;
            for &idx in order {
                let Some(label) = self.hue_levels.get(idx).map(String::as_str) else {
                    continue;
                };
                let rgb = colors.color(label)?;
                let identity = chart.point_legend_identity(label)?;
                let entry = if has_only_zero {
                    GuideSourceKey::hue_only(identity)?
                        .with_line(base_line_style(theme, Some(rgb)), LineRole::SeriesLine)
                } else {
                    let body = theme.marks.get_fills().get_bodies().get_bar_body();
                    GuideSourceKey::hue_only(identity)?.with_fill(body, rgb, FillRole::BarBody)
                };
                entries.push(entry);
            }
        }
        Ok(entries)
    }

    pub(crate) fn alpha_guide(
        &self,
        _chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let default_rgb = AccentColors::resolve(theme.marks.get_accents(), 1)?.color(0)?;
        let body = theme
            .marks
            .get_fills()
            .get_bodies()
            .get_bar_body()
            .backend_style(default_rgb);
        let stroke = base_line_style(theme, Some(default_rgb));
        for span in &self.spans {
            if span.is_zero {
                guide.line(
                    AlphaGlyphRole::Line,
                    AlphaUnitKind::Observation,
                    AlphaUnit::observation(span.line_alpha),
                    span.line_alpha.value,
                    stroke.clone(),
                    false,
                )?;
            } else {
                guide.fill(
                    AlphaGlyphRole::Fill,
                    AlphaUnitKind::Observation,
                    AlphaUnit::observation(span.fill_alpha),
                    span.fill_alpha.value,
                    body.clone(),
                    false,
                )?;
            }
        }
        Ok(())
    }
}

fn timeline_fill_style(
    chart: &PlotDescription,
    theme: &crate::theme::ResolvedTheme,
    colors: &CategoryColors,
    rgb: (u8, u8, u8),
    slot: Option<usize>,
) -> Result<FillStyle> {
    let body = theme.marks.get_fills().get_bodies().get_bar_body();
    let mut style = body.backend_style(rgb);
    if bar_uses_auxiliary_hatch(chart, theme, colors) {
        if let Some(slot) = slot {
            style.hatch = CategoryColors::auxiliary_area_hatch(slot, style.color)?;
        }
    }
    Ok(style)
}

pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64)> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Timeline(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Timeline intrinsic requires root-prepared marks".into()))?;
    let stroke_w = crate::render::geometry::line_ink_width(&base_line_style(theme, None))?;
    let reg = registered.expect("prepared Timeline occurrence");
    let raw_windows = reg.raw_windows();

    let x_min = if raw_windows[0].is_none() {
        stroke_w
    } else {
        0.0
    };
    let y_min = if let Some(cats) = reg.axes.groups(1) {
        let n = cats.raw.len().max(1) as f64;
        stroke_w.max(1.0 / 1024.0) * n
    } else if !prepared.has_lane_extent && raw_windows[1].is_none() {
        stroke_w.max(1.0 / 1024.0)
    } else if raw_windows[1].is_none() {
        stroke_w
    } else {
        0.0
    };
    Ok((x_min, y_min))
}

#[derive(Debug)]
enum DrawnSpanGeometry {
    Polygons {
        range: std::ops::Range<usize>,
        fill: FillStyle,
    },
    InstantLines {
        range: std::ops::Range<usize>,
        style: LineStyle,
    },
}

#[derive(Debug)]
struct DrawnSpan {
    row_slot: usize,
    row_id: Option<usize>,
    group_key: Option<crate::data::GroupKey>,
    data_position: Option<DataPosition>,
    geometry: DrawnSpanGeometry,
}

#[derive(Debug)]
pub(crate) struct TimelinePayload {
    clip: crate::layout::PixelRect,
    polygons: Vec<[Point2D; 4]>,
    segments: Vec<[Point2D; 2]>,
    items: Vec<DrawnSpan>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl TimelinePayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        with_clip(backend, self.clip, |backend| {
            for item in &self.items {
                let mut tag = PrimaryMarkTag::role(ElementRole::TimelineSpan)
                    .with_row(item.row_slot, item.row_id)
                    .with_group(item.group_key.clone());
                tag.data_pos.clone_from(&item.data_position);
                with_mark_tag(backend, &tag, |b| match &item.geometry {
                    DrawnSpanGeometry::Polygons { range, fill } => self.polygons[range.clone()]
                        .iter()
                        .try_for_each(|quad| b.draw_polygon(quad, fill)),
                    DrawnSpanGeometry::InstantLines { range, style } => self.segments
                        [range.clone()]
                    .iter()
                    .try_for_each(|seg| b.draw_line(seg, style)),
                })?;
            }
            Ok(())
        })
    }
}

fn append_span_polygons(
    polygons: &mut Vec<[Point2D; 4]>,
    projection: &crate::layout::Projection,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
) -> Result<()> {
    let x_win = ordered_range(projection.x_range());
    let y_win = ordered_range(projection.y_range());
    let vx0 = x0.max(x_win.0);
    let vx1 = x1.min(x_win.1);
    let vy0 = y0.max(y_win.0);
    let vy1 = y1.min(y_win.1);
    if vx0 >= vx1 || vy0 >= vy1 {
        return Ok(());
    }
    let x_pieces = FloatingAxis::sample_varying_segments((vx0, vx1), projection.x_breaks());
    let y_pieces = FloatingAxis::sample_varying_segments((vy0, vy1), projection.y_breaks());
    for &(rx0, rx1) in &x_pieces {
        if rx0 >= rx1 {
            continue;
        }
        for &(ry0, ry1) in &y_pieces {
            if ry0 >= ry1 {
                continue;
            }
            crate::operation::check()?;
            let (px0, py0) = projection.try_project(rx0, ry0)?;
            let (px1, py1) = projection.try_project(rx1, ry1)?;
            reserve_source(polygons, 1)?;
            polygons.push([
                Point2D::new(px0, py0),
                Point2D::new(px0, py1),
                Point2D::new(px1, py1),
                Point2D::new(px1, py0),
            ]);
        }
    }
    Ok(())
}

fn append_instant_segments(
    segments: &mut Vec<[Point2D; 2]>,
    projection: &crate::layout::Projection,
    x: f64,
    y0: f64,
    y1: f64,
) -> Result<()> {
    let x_win = ordered_range(projection.x_range());
    let y_win = ordered_range(projection.y_range());
    if x < x_win.0 || x > x_win.1 || projection.x_breaks().iter().any(|gap| gap.contains_open(x)) {
        return Ok(());
    }
    let vy0 = y0.max(y_win.0);
    let vy1 = y1.min(y_win.1);
    if vy0 > vy1 {
        return Ok(());
    }
    if (vy1 - vy0).abs() == 0.0 {
        if projection
            .y_breaks()
            .iter()
            .any(|gap| gap.contains_open(vy0))
        {
            return Ok(());
        }
        let (px, py) = projection.try_project(x, vy0)?;
        reserve_source(segments, 1)?;
        segments.push([Point2D::new(px, py), Point2D::new(px, py)]);
        return Ok(());
    }
    let start = (x, vy0);
    let end = (x, vy1);
    if projection.x_breaks().is_empty() && projection.y_breaks().is_empty() {
        let (px0, py0) = projection.try_project(start.0, start.1)?;
        let (px1, py1) = projection.try_project(end.0, end.1)?;
        reserve_source(segments, 1)?;
        segments.push([Point2D::new(px0, py0), Point2D::new(px1, py1)]);
    } else {
        for piece in
            split_segment_by_breaks(start, end, projection.x_breaks(), projection.y_breaks())?
        {
            let [(ax, ay), (bx, by)] = piece.points;
            let (px0, py0) = projection.try_project(ax, ay)?;
            let (px1, py1) = projection.try_project(bx, by)?;
            reserve_source(segments, 1)?;
            segments.push([Point2D::new(px0, py0), Point2D::new(px1, py1)]);
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "projects timeline rectangles and zero-duration ticks, builds geometry snapshots, and computes ink expansions in one pass"
)]
pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> std::result::Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    use crate::layout::interior::{
        automatic_absolute_ink_expansions, MarkPayload, SelectedMarkPlan,
    };
    let reg = context.registered;
    let crate::orchestrator::registration::FamilyRef::Timeline(prepared) = reg.family.as_ref()
    else {
        return Err(
            Error::Render("Timeline measurement requires root-prepared marks".into()).into(),
        );
    };
    let colors = prepared.resolved_colors(
        reg.categorical.as_ref().ok_or_else(|| {
            Error::Render("Timeline marks require prepared categorical colors".into())
        })?,
        request,
        context.operation,
    )?;

    let default_rgb = AccentColors::resolve(request.marks.get_accents(), 1)?.color(0)?;
    let default_fill = timeline_fill_style(chart, request, &colors, default_rgb, None)?;
    let default_line = {
        let mut style = base_line_style(request, Some(default_rgb));
        style.color = Color::rgb(default_rgb.0, default_rgb.1, default_rgb.2);
        style
    };

    let mut hue_fills = Vec::new();
    let mut hue_lines = Vec::new();
    reserve_source(&mut hue_fills, prepared.hue_levels.len())?;
    reserve_source(&mut hue_lines, prepared.hue_levels.len())?;
    for (slot, label) in prepared.hue_levels.iter().enumerate() {
        let rgb = colors.color(label)?;
        hue_fills.push(timeline_fill_style(
            chart,
            request,
            &colors,
            rgb,
            Some(slot),
        )?);
        hue_lines.push(base_line_style(request, Some(rgb)));
    }

    let projection = &layout.projection;
    let clip = projection.panel_box();
    let mut polygons = Vec::new();
    let mut segments = Vec::new();
    let mut items = Vec::new();
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let mut full = crate::render::geometry::GeometrySnapshot::new();

    if chart.primary_present_spec() && chart.primary_visible_spec() {
        reserve_source(&mut items, prepared.spans.len())?;
        for span in &prepared.spans {
            crate::operation::check()?;
            let row_id = chart.source_row_map().and_then(|sr| sr.get(span.slot));
            let group_key = crate::elements::ops::primary_row_group_key(chart, span.slot);
            if span.is_zero {
                let first = segments.len();
                append_instant_segments(&mut segments, projection, span.x0, span.y0, span.y1)?;
                if first == segments.len() {
                    continue;
                }
                let base = span
                    .hue
                    .map_or(&default_line, |idx| &hue_lines[idx])
                    .clone();
                let style = line_style(span.line_alpha.value, base);
                for piece in &segments[first..] {
                    geometry.line(piece, &style, Some(clip))?;
                    full.line(piece, &style, None)?;
                }
                items.push(DrawnSpan {
                    row_slot: span.slot,
                    row_id,
                    group_key,
                    data_position: span.data_position.clone(),
                    geometry: DrawnSpanGeometry::InstantLines {
                        range: first..segments.len(),
                        style,
                    },
                });
            } else {
                let first = polygons.len();
                append_span_polygons(
                    &mut polygons,
                    projection,
                    span.x0,
                    span.x1,
                    span.y0,
                    span.y1,
                )?;
                if first == polygons.len() {
                    continue;
                }
                let base = span
                    .hue
                    .map_or(&default_fill, |idx| &hue_fills[idx])
                    .clone();
                let span_fill = fill_style(span.fill_alpha.value, base);
                for quad in &polygons[first..] {
                    geometry.polygon(quad, &span_fill, Some(clip))?;
                    full.polygon(quad, &span_fill, None)?;
                }
                items.push(DrawnSpan {
                    row_slot: span.slot,
                    row_id,
                    group_key,
                    data_position: span.data_position.clone(),
                    geometry: DrawnSpanGeometry::Polygons {
                        range: first..polygons.len(),
                        fill: span_fill,
                    },
                });
            }
        }
    }

    let domain_expansions = if let Some(ink) = full
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let expand = [
            reg.raw_windows()[0].is_none() && reg.axes.groups(0).is_none(),
            prepared.has_lane_extent
                && reg.raw_windows()[1].is_none()
                && reg.axes.groups(1).is_none(),
        ];
        automatic_absolute_ink_expansions(
            [0, 1].map(|i| {
                prepared.ranges[i].unwrap_or([projection.x_range(), projection.y_range()][i])
            }),
            projection,
            ink,
            expand,
            context.fit_scope(),
        )?
    } else {
        [None, None]
    };

    let _ = prepared.has_categorical_lanes;
    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(SelectedMarkPlan {
            payload: MarkPayload::Timeline(TimelinePayload {
                clip,
                polygons,
                segments,
                items,
                domain_expansions,
            }),
            geometry,
        })?,
    ))
}
