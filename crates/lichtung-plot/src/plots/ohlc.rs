//! Standalone OHLC (open-high-low-close candlestick and tick bar) family implementation.

#![expect(
    clippy::cast_precision_loss,
    reason = "validated row counts and exact temporal differences project to bounded plotting coordinates"
)]

use std::cmp::Ordering;

use num_bigint::{BigInt, BigUint};

use crate::alpha::{
    marks::{fill_style, line_style, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::builder::PlotDescription;
use crate::coordinates::scale::split_segment_by_breaks;
use crate::coordinates::time::PreparedTemporalAxis;
use crate::coordinates::{
    AxisScale, AxisValue, DataCoordinate, DataPosition, FloatingAxis, NumericCoordinate,
};
use crate::data::source::{push_source, reserve_source, sort_source_by};
use crate::data::{AxisValues, DurationUnit, PlotData, QuantityValues};
use crate::elements::primary_emit::{
    resolve_ohlc_bar_width_override, with_mark_tag, PrimaryMarkTag,
};
use crate::elements::ElementRole;
use crate::input::ohlc::validate_ohlc_input;
use crate::input::PlotInput;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::panel::AxisSide;
use crate::plots::ticks::base_line_style;
use crate::render::backend::{with_clip, Backend, FillStyle, LineStyle, Point2D};
use crate::spec::{OhlcStyle, PlotMeasureContext, WidthUnit};
use crate::theme::AccentColors;
use crate::units::{Converter, Unit};
use crate::{Color, Error, Result};

/// Default fraction of local positive time spacing used when `bar_width` is automatic.
const AUTO_SPACING_FRACTION: f64 = 0.65;
/// Exact nanoseconds in one standard day (86,400 s).
const DAY_NS: i128 = 86_400_000_000_000;
/// Default outline stroke width for candlestick bodies (CSS px).
const CANDLE_STROKE_WIDTH: f32 = 1.25;
/// Minimum visible stroke width for flat (`open == close`) crossbars (CSS px).
const DOJI_STROKE_WIDTH: f32 = 1.6;
/// Minimum stroke width for OHLC wicks and open/close ticks (CSS px).
const WICK_MIN_STROKE_WIDTH: f32 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TradeDirection {
    Rising,
    Falling,
    Unchanged,
}

#[derive(Debug, Clone, Copy)]
enum HorizontalExtent {
    /// Display-space horizontal span `[x_lo, x_hi]` (`x_lo < x_hi`), plus exact display center.
    Data {
        center: f64,
        left: f64,
        right: f64,
        /// Original-time side for open tick in display coordinates (`left` when increasing, `right` when decreasing).
        open_edge: f64,
        /// Original-time side for close tick in display coordinates (`right` when increasing, `left` when decreasing).
        close_edge: f64,
    },
    /// Constant CSS pixel full width centered on display coordinate `center`.
    Px {
        center: f64,
        width_px: f64,
        /// True when display X unit conversion reverses raw time order.
        decreasing: bool,
    },
}

impl HorizontalExtent {
    const fn center(self) -> f64 {
        match self {
            Self::Data { center, .. } | Self::Px { center, .. } => center,
        }
    }

    const fn display_bounds(self) -> (f64, f64) {
        match self {
            Self::Data { left, right, .. } => (left, right),
            Self::Px { center, .. } => (center, center),
        }
    }
}

#[derive(Debug, Clone)]
struct PreparedRecord {
    slot: usize,
    horizontal: HorizontalExtent,
    open_disp: f64,
    high_disp: f64,
    low_disp: f64,
    close_disp: f64,
    direction: TradeDirection,
    fill_alpha: ObservationAlpha,
    line_alpha: ObservationAlpha,
    data_position: Option<DataPosition>,
}

#[derive(Debug)]
pub(crate) struct PreparedOhlc {
    records: Vec<PreparedRecord>,
    style: OhlcStyle,
    pub(crate) ranges: [Option<(f64, f64)>; 2],
}

impl PreparedOhlc {
    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.records.len() as u128
    }

    pub(crate) fn alpha_guide(
        &self,
        _chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let accents = AccentColors::resolve(theme.marks.get_accents(), 2)?;
        let falling_rgb = accents.color(1)?;
        let falling_color = Color::rgb(falling_rgb.0, falling_rgb.1, falling_rgb.2);
        let body = FillStyle::new(falling_color, falling_color, CANDLE_STROKE_WIDTH);
        let stroke = base_line_style(theme, Some(falling_rgb));
        for rec in &self.records {
            guide.line(
                AlphaGlyphRole::Line,
                AlphaUnitKind::Observation,
                AlphaUnit::observation(rec.line_alpha),
                rec.line_alpha.value,
                stroke.clone(),
                false,
            )?;
            if self.style == OhlcStyle::Candle && rec.direction != TradeDirection::Unchanged {
                guide.fill(
                    AlphaGlyphRole::Fill,
                    AlphaUnitKind::Observation,
                    AlphaUnit::observation(rec.fill_alpha),
                    rec.fill_alpha.value,
                    body.clone(),
                    false,
                )?;
            }
        }
        Ok(())
    }
}

pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64)> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Ohlc(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("OHLC intrinsic requires root-prepared marks".into()))?;
    let stroke_w = crate::render::geometry::line_ink_width(&base_line_style(theme, None))?;
    let max_px = prepared
        .records
        .iter()
        .filter_map(|r| match r.horizontal {
            HorizontalExtent::Px { width_px, .. } => Some(width_px),
            HorizontalExtent::Data { .. } => None,
        })
        .fold(0.0_f64, f64::max);
    let reg = registered.expect("prepared OHLC occurrence");
    let raw_windows = reg.raw_windows();
    let x_min = if raw_windows[0].is_none() {
        stroke_w.max(max_px)
    } else {
        0.0
    };
    let y_min = if raw_windows[1].is_none() {
        stroke_w
    } else {
        0.0
    };
    Ok((x_min, y_min))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ExactTime {
    Numeric(u64),
    Exact(i128),
}

impl ExactTime {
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
}

impl Ord for ExactTime {
    fn cmp(&self, other: &Self) -> Ordering {
        match (*self, *other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(&b),
            (Self::Exact(a), Self::Exact(b)) => a.cmp(&b),
            _ => unreachable!("all rows in one OHLC plot share one time representation"),
        }
    }
}

impl PartialOrd for ExactTime {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, Copy)]
enum RawTimeValue {
    Numeric(f64),
    Date(i128),
    Instant(i128),
    Duration(i128),
}

impl RawTimeValue {
    fn sort_key(self) -> ExactTime {
        match self {
            Self::Numeric(v) => ExactTime::from_f64(v),
            Self::Date(d) | Self::Instant(d) | Self::Duration(d) => ExactTime::Exact(d),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum ResolvedOhlcWidth {
    /// Positive difference in raw numeric X source unit.
    Data(f64),
    /// Positive elapsed duration in nanoseconds.
    DurationNs(i128),
    /// Positive constant CSS pixel full width.
    Px(f64),
    /// Positive fraction of local positive spacing (from auto default or element `bar_width` edit).
    LocalFraction(f64),
}

fn exact_f64_eq(a: f64, b: f64) -> bool {
    a.partial_cmp(&b) == Some(Ordering::Equal)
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
        .map_err(|err| Error::Data(format!("ohlc {role} at source row {row}: {err}").into()))?;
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
                "ohlc {role} at source row {row} declares unit {} without a matching base unit",
                from.expression()
            )
            .into(),
        ));
    };
    if from.same_representation(to) {
        return Ok(value);
    }
    let src_diff = from
        .difference()
        .map_err(|err| Error::Data(format!("ohlc {role} at source row {row}: {err}").into()))?;
    let dst_diff = to
        .difference()
        .map_err(|err| Error::Data(format!("ohlc {role} at source row {row}: {err}").into()))?;
    let conv = src_diff
        .converter_to(&dst_diff)
        .map_err(|err| Error::Data(format!("ohlc {role} at source row {row}: {err}").into()))?;
    conv.convert(value)
        .map_err(|err| Error::Data(format!("ohlc {role} at source row {row}: {err}").into()))
}

fn read_finite_numeric(
    values: &crate::NumericValues,
    slot: usize,
    role: &str,
    source_row: usize,
) -> Result<f64> {
    let raw = values.get(slot).flatten().ok_or_else(|| {
        Error::Data(format!("ohlc {role} contains null at source row {source_row}").into())
    })?;
    if !raw.is_finite() {
        return Err(Error::Data(
            format!("ohlc {role} must be finite at source row {source_row}, got {raw}").into(),
        ));
    }
    Ok(raw)
}

fn read_raw_time(
    time: &AxisValues,
    slot: usize,
    source_row: usize,
) -> Result<(RawTimeValue, Option<DataCoordinate>)> {
    match time {
        AxisValues::Numeric(values) => {
            let raw = read_finite_numeric(values, slot, "time", source_row)?;
            Ok((RawTimeValue::Numeric(raw), None))
        }
        AxisValues::Date(values) => {
            let date = values.get(slot).flatten().ok_or_else(|| {
                Error::Data(format!("ohlc time contains null at source row {source_row}").into())
            })?;
            Ok((
                RawTimeValue::Date(i128::from(date.days_since_epoch())),
                Some(DataCoordinate::date(date)),
            ))
        }
        AxisValues::Instant(values) => {
            let ts = values.get(slot).flatten().ok_or_else(|| {
                Error::Data(format!("ohlc time contains null at source row {source_row}").into())
            })?;
            Ok((
                RawTimeValue::Instant(ts.unix_ns()),
                Some(DataCoordinate::instant(ts.clone())),
            ))
        }
        AxisValues::Duration(values) => {
            let dur = values.get(slot).flatten().ok_or_else(|| {
                Error::Data(format!("ohlc time contains null at source row {source_row}").into())
            })?;
            Ok((
                RawTimeValue::Duration(dur.nanoseconds()),
                Some(DataCoordinate::duration(dur)),
            ))
        }
        AxisValues::Category(_) | AxisValues::Keys(_) => Err(Error::Data(
            "ohlc time requires continuous numeric or exact temporal values, not categories".into(),
        )),
    }
}

/// Compute local positive numeric spacing for each selected panel record.
///
/// Duplicate timestamps share the exact spacing to their nearest strictly distinct neighbors;
/// when fewer than two distinct timestamps exist in the panel, all entries remain `None`.
fn compute_local_positive_spacings(times: &[RawTimeValue]) -> Result<Vec<Option<f64>>> {
    let mut spacings = Vec::new();
    reserve_source(&mut spacings, times.len())?;
    spacings.resize(times.len(), None);
    if times.len() < 2 {
        return Ok(spacings);
    }
    let mut order: Vec<(ExactTime, usize)> = Vec::new();
    reserve_source(&mut order, times.len())?;
    for (row, &t) in times.iter().enumerate() {
        crate::operation::check()?;
        push_source(&mut order, (t.sort_key(), row))?;
    }
    sort_source_by(&mut order, |a, b| a.0.cmp(&b.0))?;

    let mut run_start = 0;
    while run_start < order.len() {
        crate::operation::check()?;
        let key = order[run_start].0;
        let mut run_end = run_start + 1;
        while run_end < order.len() && order[run_end].0 == key {
            run_end += 1;
        }
        let current = times[order[run_start].1];
        let left_gap = (run_start > 0)
            .then(|| raw_time_positive_diff(times[order[run_start - 1].1], current))
            .transpose()?;
        let right_gap = (run_end < order.len())
            .then(|| raw_time_positive_diff(current, times[order[run_end].1]))
            .transpose()?;
        let local = match (left_gap, right_gap) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        if let Some(val) = local.filter(|v| v.is_finite() && *v > 0.0) {
            for &(_, row) in &order[run_start..run_end] {
                spacings[row] = Some(val);
            }
        }
        run_start = run_end;
    }
    Ok(spacings)
}

fn raw_time_positive_diff(earlier: RawTimeValue, later: RawTimeValue) -> Result<f64> {
    match (earlier, later) {
        (RawTimeValue::Numeric(a), RawTimeValue::Numeric(b)) => {
            let diff = b - a;
            if !diff.is_finite() || diff <= 0.0 {
                return Err(Error::Data(
                    "ohlc time spacing overflows finite numeric range".into(),
                ));
            }
            Ok(diff)
        }
        (RawTimeValue::Date(a), RawTimeValue::Date(b)) => {
            let diff_days = b.checked_sub(a).ok_or_else(|| {
                Error::Data("ohlc date spacing overflows exact integer range".into())
            })?;
            let diff_ns = diff_days.checked_mul(DAY_NS).ok_or_else(|| {
                Error::Data("ohlc date spacing overflows nanosecond range".into())
            })?;
            Ok(diff_ns as f64)
        }
        (RawTimeValue::Instant(a), RawTimeValue::Instant(b))
        | (RawTimeValue::Duration(a), RawTimeValue::Duration(b)) => {
            let diff = b.checked_sub(a).ok_or_else(|| {
                Error::Data("ohlc temporal spacing overflows exact integer range".into())
            })?;
            Ok(diff as f64)
        }
        _ => unreachable!("all rows in one OHLC plot share one time representation"),
    }
}

fn compute_local_positive_spacings_i128(times: &[RawTimeValue]) -> Result<Vec<Option<i128>>> {
    let mut spacings = Vec::new();
    reserve_source(&mut spacings, times.len())?;
    spacings.resize(times.len(), None);
    if times.len() < 2 {
        return Ok(spacings);
    }
    let mut order: Vec<(i128, usize)> = Vec::new();
    reserve_source(&mut order, times.len())?;
    for (row, &t) in times.iter().enumerate() {
        crate::operation::check()?;
        let exact = match t {
            RawTimeValue::Date(d) => d.checked_mul(DAY_NS).ok_or_else(|| {
                Error::Data("ohlc date overflows nanosecond spacing range".into())
            })?,
            RawTimeValue::Instant(ns) | RawTimeValue::Duration(ns) => ns,
            RawTimeValue::Numeric(_) => return Ok(spacings),
        };
        push_source(&mut order, (exact, row))?;
    }
    sort_source_by(&mut order, |a, b| a.0.cmp(&b.0))?;

    let mut run_start = 0;
    while run_start < order.len() {
        crate::operation::check()?;
        let current = order[run_start].0;
        let mut run_end = run_start + 1;
        while run_end < order.len() && order[run_end].0 == current {
            run_end += 1;
        }
        let left_gap = (run_start > 0)
            .then(|| {
                current.checked_sub(order[run_start - 1].0).ok_or_else(|| {
                    Error::Data("ohlc temporal spacing overflows exact range".into())
                })
            })
            .transpose()?;
        let right_gap = (run_end < order.len())
            .then(|| {
                order[run_end].0.checked_sub(current).ok_or_else(|| {
                    Error::Data("ohlc temporal spacing overflows exact range".into())
                })
            })
            .transpose()?;
        let local = match (left_gap, right_gap) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        if let Some(val) = local.filter(|&v| v > 0) {
            for &(_, row) in &order[run_start..run_end] {
                spacings[row] = Some(val);
            }
        }
        run_start = run_end;
    }
    Ok(spacings)
}

fn validate_bar_width_declaration(
    width: &crate::plots::MarkWidth,
    is_temporal_x: bool,
    row_count: usize,
) -> Result<()> {
    match width.get_unit() {
        WidthUnit::Slot => {
            return Err(Error::Data(
                "ohlc bar_width cannot use slot units on a continuous or temporal time axis; use px, data, or duration".into(),
            ));
        }
        WidthUnit::Data if is_temporal_x => {
            return Err(Error::Data(
                "ohlc data bar_width requires a numeric time axis; use duration or px for temporal OHLC widths".into(),
            ));
        }
        WidthUnit::Duration if !is_temporal_x => {
            return Err(Error::Data(
                "ohlc duration bar_width requires a date, instant, or duration time axis; use data or px for numeric OHLC widths".into(),
            ));
        }
        WidthUnit::Data | WidthUnit::Duration | WidthUnit::Px => {}
    }
    match width.get_value() {
        QuantityValues::Scalar(_) => Ok(()),
        QuantityValues::Vector(values) => {
            if values.len() != row_count {
                return Err(Error::Data(
                    format!(
                        "ohlc bar_width column length ({}) does not match time length ({row_count})",
                        values.len()
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        QuantityValues::Matrix(_) | QuantityValues::Keyed(_) => Err(Error::Data(
            "ohlc bar_width requires a scalar or aligned per-record vector".into(),
        )),
    }
}

fn resolve_declared_width_at(
    width: &crate::plots::MarkWidth,
    slot: usize,
    source_row: usize,
    x_source_unit: Option<&Unit>,
) -> Result<ResolvedOhlcWidth> {
    let unit = width.get_unit();
    match (unit, width.get_value()) {
        (WidthUnit::Px, QuantityValues::Scalar(AxisValue::Numeric(v))) => {
            if !v.is_finite() || *v <= 0.0 {
                return Err(Error::Data(
                    format!(
                        "ohlc px bar_width must be positive and finite at source row {source_row}"
                    )
                    .into(),
                ));
            }
            Ok(ResolvedOhlcWidth::Px(*v))
        }
        (WidthUnit::Px, QuantityValues::Vector(AxisValues::Numeric(col))) => {
            let v = read_finite_numeric(col, slot, "bar_width", source_row)?;
            if v <= 0.0 {
                return Err(Error::Data(
                    format!(
                        "ohlc px bar_width must be positive at source row {source_row}, got {v}"
                    )
                    .into(),
                ));
            }
            Ok(ResolvedOhlcWidth::Px(v))
        }
        (WidthUnit::Data, QuantityValues::Scalar(AxisValue::Numeric(v))) => {
            if !v.is_finite() || *v <= 0.0 {
                return Err(Error::Data(
                    format!("ohlc data bar_width must be positive and finite at source row {source_row}").into(),
                ));
            }
            let converted = convert_delta_unit(
                *v,
                width.get_physical_unit(),
                x_source_unit,
                "bar_width",
                source_row,
            )?;
            if !converted.is_finite() || converted <= 0.0 {
                return Err(Error::Data(
                    format!("ohlc data bar_width must remain positive after unit conversion at source row {source_row}").into(),
                ));
            }
            Ok(ResolvedOhlcWidth::Data(converted))
        }
        (WidthUnit::Data, QuantityValues::Vector(AxisValues::Numeric(col))) => {
            let v = read_finite_numeric(col, slot, "bar_width", source_row)?;
            if v <= 0.0 {
                return Err(Error::Data(
                    format!(
                        "ohlc data bar_width must be positive at source row {source_row}, got {v}"
                    )
                    .into(),
                ));
            }
            let converted = convert_delta_unit(
                v,
                col.get_unit().or_else(|| width.get_physical_unit()),
                x_source_unit,
                "bar_width",
                source_row,
            )?;
            if !converted.is_finite() || converted <= 0.0 {
                return Err(Error::Data(
                    format!("ohlc data bar_width must remain positive after unit conversion at source row {source_row}").into(),
                ));
            }
            Ok(ResolvedOhlcWidth::Data(converted))
        }
        (WidthUnit::Duration, QuantityValues::Scalar(AxisValue::Duration(d))) => {
            let ns = d.nanoseconds();
            if ns <= 0 {
                return Err(Error::Data(
                    format!("ohlc duration bar_width must be positive at source row {source_row}")
                        .into(),
                ));
            }
            Ok(ResolvedOhlcWidth::DurationNs(ns))
        }
        (WidthUnit::Duration, QuantityValues::Vector(AxisValues::Duration(col))) => {
            let d = col.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("ohlc duration bar_width contains null at source row {source_row}")
                        .into(),
                )
            })?;
            let ns = d.nanoseconds();
            if ns <= 0 {
                return Err(Error::Data(
                    format!("ohlc duration bar_width must be positive at source row {source_row}")
                        .into(),
                ));
            }
            Ok(ResolvedOhlcWidth::DurationNs(ns))
        }
        _ => Err(Error::Data(
            format!("unsupported ohlc bar_width representation at source row {source_row}").into(),
        )),
    }
}

fn resolve_edit_bar_width(
    chart: &PlotDescription,
    style: OhlcStyle,
    slot: usize,
    row_id: Option<usize>,
    is_temporal_x: bool,
) -> Option<ResolvedOhlcWidth> {
    let edited = match style {
        OhlcStyle::Candle => {
            resolve_ohlc_bar_width_override(chart, ElementRole::CandleBody, slot, row_id)
        }
        OhlcStyle::Ticks => {
            resolve_ohlc_bar_width_override(chart, ElementRole::OpenTick, slot, row_id).or_else(
                || resolve_ohlc_bar_width_override(chart, ElementRole::CloseTick, slot, row_id),
            )
        }
    }?;
    match chart
        .bar_width_spec()
        .map(crate::plots::MarkWidth::get_unit)
    {
        Some(WidthUnit::Px) => Some(ResolvedOhlcWidth::Px(edited)),
        Some(WidthUnit::Data) if !is_temporal_x => Some(ResolvedOhlcWidth::Data(edited)),
        Some(WidthUnit::Duration) if is_temporal_x => {
            let unit_ns = match chart
                .bar_width_spec()
                .map(crate::plots::MarkWidth::get_value)
            {
                Some(QuantityValues::Vector(AxisValues::Duration(col))) => col.unit().nanoseconds(),
                _ => DurationUnit::Second.nanoseconds(),
            };
            let ns = (edited * (unit_ns as f64)).round();
            if ns.is_finite() && ns >= 1.0 && ns <= (i128::MAX as f64) {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "bounded finite positive nanosecond count checked against i128::MAX"
                )]
                let clamped = ns as i128;
                Some(ResolvedOhlcWidth::DurationNs(clamped))
            } else {
                None
            }
        }
        _ => Some(ResolvedOhlcWidth::LocalFraction(edited)),
    }
}

/// Observe temporal timestamps (and explicit duration widths) into the shared temporal domain collector.
#[expect(
    clippy::too_many_lines,
    reason = "handles exact Date, Instant, and Duration observation with explicit duration widths and auto edge padding"
)]
pub(crate) fn observe_ohlc_temporal_domain(
    collector: &mut crate::coordinates::time::TemporalDomainCollector,
    time: &AxisValues,
    bar_width: Option<&crate::plots::MarkWidth>,
    rows: Option<&[usize]>,
    include_bounds: bool,
    axis_name: &str,
) -> Result<()> {
    use crate::coordinates::time::TemporalKind;

    let observed = collector.observe_axis_values(time, rows, None, include_bounds, axis_name)?;
    if !observed || !include_bounds {
        return Ok(());
    }
    let count = rows.map_or_else(|| time.len(), <[usize]>::len);
    let slot_at = |idx: usize| rows.map_or(idx, |selected| selected[idx]);
    let explicit_dur = bar_width.filter(|w| w.get_unit() == WidthUnit::Duration);
    let needs_auto_pad = bar_width.is_none();
    match time {
        AxisValues::Numeric(_) | AxisValues::Category(_) | AxisValues::Keys(_) => Ok(()),
        AxisValues::Date(values) => {
            let mut raw_days: Vec<i128> = Vec::new();
            if needs_auto_pad {
                reserve_source(&mut raw_days, count)?;
            }
            for idx in 0..count {
                crate::operation::check()?;
                let slot = slot_at(idx);
                if let Some(date) = values.get(slot).flatten() {
                    let day = i128::from(date.days_since_epoch());
                    if needs_auto_pad {
                        push_source(&mut raw_days, day)?;
                    }
                    if let Some(w) = explicit_dur {
                        if let Some(ns) = read_duration_ns_unchecked(w, slot) {
                            let half_days_ceil = (ns / 2 + DAY_NS - 1) / DAY_NS;
                            if let Some(lo) = day.checked_sub(half_days_ceil) {
                                collector.observe_exact(TemporalKind::Date, lo, None, axis_name)?;
                            }
                            if let Some(hi) = day.checked_add(half_days_ceil) {
                                collector.observe_exact(TemporalKind::Date, hi, None, axis_name)?;
                            }
                        }
                    }
                }
            }
            if needs_auto_pad && raw_days.len() >= 2 {
                sort_source_by(&mut raw_days, Ord::cmp)?;
                raw_days.dedup();
                if raw_days.len() >= 2 {
                    let first_gap = raw_days[1].saturating_sub(raw_days[0]);
                    let last_gap =
                        raw_days[raw_days.len() - 1].saturating_sub(raw_days[raw_days.len() - 2]);
                    let pad_lo = (first_gap + 1) / 2;
                    let pad_hi = (last_gap + 1) / 2;
                    if let Some(lo) = raw_days[0].checked_sub(pad_lo) {
                        collector.observe_exact(TemporalKind::Date, lo, None, axis_name)?;
                    }
                    if let Some(hi) = raw_days[raw_days.len() - 1].checked_add(pad_hi) {
                        collector.observe_exact(TemporalKind::Date, hi, None, axis_name)?;
                    }
                }
            }
            Ok(())
        }
        AxisValues::Instant(values) => {
            let mut raw_ns: Vec<i128> = Vec::new();
            if needs_auto_pad {
                reserve_source(&mut raw_ns, count)?;
            }
            for idx in 0..count {
                crate::operation::check()?;
                let slot = slot_at(idx);
                if let Some(ts) = values.get(slot).flatten() {
                    let ns = ts.unix_ns();
                    if needs_auto_pad {
                        push_source(&mut raw_ns, ns)?;
                    }
                    if let Some(w) = explicit_dur {
                        if let Some(w_ns) = read_duration_ns_unchecked(w, slot) {
                            let half = w_ns - w_ns / 2;
                            if let Some(lo) = ns.checked_sub(half) {
                                collector.observe_exact(
                                    TemporalKind::Instant,
                                    lo,
                                    ts.zone(),
                                    axis_name,
                                )?;
                            }
                            if let Some(hi) = ns.checked_add(half) {
                                collector.observe_exact(
                                    TemporalKind::Instant,
                                    hi,
                                    ts.zone(),
                                    axis_name,
                                )?;
                            }
                        }
                    }
                }
            }
            if needs_auto_pad && raw_ns.len() >= 2 {
                sort_source_by(&mut raw_ns, Ord::cmp)?;
                raw_ns.dedup();
                if raw_ns.len() >= 2 {
                    let first_gap = raw_ns[1].saturating_sub(raw_ns[0]);
                    let last_gap =
                        raw_ns[raw_ns.len() - 1].saturating_sub(raw_ns[raw_ns.len() - 2]);
                    if let Some(lo) = raw_ns[0].checked_sub(first_gap / 2) {
                        collector.observe_exact(TemporalKind::Instant, lo, None, axis_name)?;
                    }
                    if let Some(hi) = raw_ns[raw_ns.len() - 1].checked_add(last_gap / 2) {
                        collector.observe_exact(TemporalKind::Instant, hi, None, axis_name)?;
                    }
                }
            }
            Ok(())
        }
        AxisValues::Duration(values) => {
            let mut raw_ns: Vec<i128> = Vec::new();
            if needs_auto_pad {
                reserve_source(&mut raw_ns, count)?;
            }
            for idx in 0..count {
                crate::operation::check()?;
                let slot = slot_at(idx);
                if let Some(d) = values.get(slot).flatten() {
                    let ns = d.nanoseconds();
                    if needs_auto_pad {
                        push_source(&mut raw_ns, ns)?;
                    }
                    if let Some(w) = explicit_dur {
                        if let Some(w_ns) = read_duration_ns_unchecked(w, slot) {
                            let half = w_ns - w_ns / 2;
                            if let Some(lo) = ns.checked_sub(half) {
                                collector.observe_exact(
                                    TemporalKind::Duration,
                                    lo,
                                    None,
                                    axis_name,
                                )?;
                            }
                            if let Some(hi) = ns.checked_add(half) {
                                collector.observe_exact(
                                    TemporalKind::Duration,
                                    hi,
                                    None,
                                    axis_name,
                                )?;
                            }
                        }
                    }
                }
            }
            if needs_auto_pad && raw_ns.len() >= 2 {
                sort_source_by(&mut raw_ns, Ord::cmp)?;
                raw_ns.dedup();
                if raw_ns.len() >= 2 {
                    let first_gap = raw_ns[1].saturating_sub(raw_ns[0]);
                    let last_gap =
                        raw_ns[raw_ns.len() - 1].saturating_sub(raw_ns[raw_ns.len() - 2]);
                    if let Some(lo) = raw_ns[0].checked_sub(first_gap / 2) {
                        collector.observe_exact(TemporalKind::Duration, lo, None, axis_name)?;
                    }
                    if let Some(hi) = raw_ns[raw_ns.len() - 1].checked_add(last_gap / 2) {
                        collector.observe_exact(TemporalKind::Duration, hi, None, axis_name)?;
                    }
                }
            }
            Ok(())
        }
    }
}

fn read_duration_ns_unchecked(width: &crate::plots::MarkWidth, slot: usize) -> Option<i128> {
    match width.get_value() {
        QuantityValues::Scalar(AxisValue::Duration(d)) => Some(d.nanoseconds()).filter(|&n| n > 0),
        QuantityValues::Vector(AxisValues::Duration(col)) => col
            .get(slot)
            .flatten()
            .map(crate::data::Duration::nanoseconds)
            .filter(|&n| n > 0),
        _ => None,
    }
}

fn apply_converter(
    converter: Option<&Converter>,
    value: f64,
    role: &str,
    source_row: usize,
) -> Result<f64> {
    match converter {
        Some(conv) => conv.convert(value).map_err(|err| {
            Error::Data(
                format!("ohlc {role} unit conversion failed at source row {source_row}: {err}")
                    .into(),
            )
        }),
        None => Ok(value),
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "computes raw-space horizontal edges with exact unit/temporal precision before display projection"
)]
fn resolve_horizontal_extent(
    raw_time: RawTimeValue,
    width: ResolvedOhlcWidth,
    numeric_spacing: Option<f64>,
    temporal_spacing: Option<i128>,
    x_scale: &AxisScale,
    x_converter: Option<&Converter>,
    x_display_unit: Option<&Unit>,
    temporal_x: Option<&PreparedTemporalAxis>,
    source_row: usize,
) -> Result<(HorizontalExtent, Option<DataCoordinate>)> {
    match raw_time {
        RawTimeValue::Numeric(t_raw) => {
            let center_disp = apply_converter(x_converter, t_raw, "time", source_row)?;
            if !center_disp.is_finite() {
                return Err(Error::Data(
                    format!("ohlc time overflows display unit at source row {source_row}").into(),
                ));
            }
            validate_scale_domain(x_scale, center_disp, "time", source_row)?;
            let anchor =
                DataCoordinate::numeric(NumericCoordinate(center_disp, x_display_unit.cloned()))
                    .ok();
            match width {
                ResolvedOhlcWidth::Px(w_px) => {
                    let decreasing = x_converter.is_some_and(Converter::is_decreasing);
                    Ok((
                        HorizontalExtent::Px {
                            center: center_disp,
                            width_px: w_px,
                            decreasing,
                        },
                        anchor,
                    ))
                }
                ResolvedOhlcWidth::Data(w_raw) => {
                    let half = w_raw * 0.5;
                    let raw_lo = t_raw - half;
                    let raw_hi = t_raw + half;
                    if !raw_lo.is_finite() || !raw_hi.is_finite() {
                        return Err(Error::Data(
                            format!(
                                "ohlc bar_width overflows numeric time at source row {source_row}"
                            )
                            .into(),
                        ));
                    }
                    if exact_f64_eq(raw_lo, t_raw) || exact_f64_eq(raw_hi, t_raw) {
                        return Err(Error::Data(
                            format!("ohlc bar_width collapses relative to time origin at source row {source_row}").into(),
                        ));
                    }
                    let disp_lo = apply_converter(x_converter, raw_lo, "bar_width", source_row)?;
                    let disp_hi = apply_converter(x_converter, raw_hi, "bar_width", source_row)?;
                    if !disp_lo.is_finite()
                        || !disp_hi.is_finite()
                        || exact_f64_eq(disp_lo, disp_hi)
                    {
                        return Err(Error::Data(
                            format!("ohlc bar_width collapses or overflows display axis at source row {source_row}").into(),
                        ));
                    }
                    validate_scale_domain(x_scale, disp_lo, "bar_width left edge", source_row)?;
                    validate_scale_domain(x_scale, disp_hi, "bar_width right edge", source_row)?;
                    Ok((
                        HorizontalExtent::Data {
                            center: center_disp,
                            left: disp_lo.min(disp_hi),
                            right: disp_lo.max(disp_hi),
                            open_edge: disp_lo,
                            close_edge: disp_hi,
                        },
                        anchor,
                    ))
                }
                ResolvedOhlcWidth::LocalFraction(fraction) => {
                    let spacing = numeric_spacing.ok_or_else(|| {
                        Error::Data(
                            "ohlc automatic bar_width requires at least two distinct time positions with positive spacing; supply an explicit bar_width (px or data)".into(),
                        )
                    })?;
                    let w_raw = spacing * fraction;
                    resolve_horizontal_extent(
                        raw_time,
                        ResolvedOhlcWidth::Data(w_raw),
                        numeric_spacing,
                        temporal_spacing,
                        x_scale,
                        x_converter,
                        x_display_unit,
                        temporal_x,
                        source_row,
                    )
                }
                ResolvedOhlcWidth::DurationNs(_) => Err(Error::Data(
                    "ohlc duration bar_width requires a temporal time axis".into(),
                )),
            }
        }
        RawTimeValue::Date(days) => {
            let axis = temporal_x.ok_or_else(|| {
                Error::Render("ohlc temporal time requires prepared temporal x-axis".into())
            })?;
            let center_disp = axis.to_display(days)?;
            validate_scale_domain(x_scale, center_disp, "time", source_row)?;
            match width {
                ResolvedOhlcWidth::Px(w_px) => Ok((
                    HorizontalExtent::Px {
                        center: center_disp,
                        width_px: w_px,
                        decreasing: false,
                    },
                    None,
                )),
                ResolvedOhlcWidth::DurationNs(w_ns) => {
                    let half_disp = crate::numeric::binary::signed_ratio(
                        BigInt::from(w_ns),
                        BigUint::from(2_u64)
                            * BigUint::from(DAY_NS.unsigned_abs())
                            * BigUint::from(axis.divisor),
                    )?;
                    let left = center_disp - half_disp;
                    let right = center_disp + half_disp;
                    if !left.is_finite() || !right.is_finite() || exact_f64_eq(left, right) {
                        return Err(Error::Data(
                            format!("ohlc duration bar_width collapses or overflows date axis at source row {source_row}").into(),
                        ));
                    }
                    validate_scale_domain(x_scale, left, "bar_width left edge", source_row)?;
                    validate_scale_domain(x_scale, right, "bar_width right edge", source_row)?;
                    Ok((
                        HorizontalExtent::Data {
                            center: center_disp,
                            left,
                            right,
                            open_edge: left,
                            close_edge: right,
                        },
                        None,
                    ))
                }
                ResolvedOhlcWidth::LocalFraction(fraction) => {
                    let spacing_ns = temporal_spacing.ok_or_else(|| {
                        Error::Data(
                            "ohlc automatic bar_width requires at least two distinct dates with positive spacing; supply an explicit bar_width (px or duration)".into(),
                        )
                    })?;
                    let scaled = (spacing_ns as f64) * fraction;
                    if !scaled.is_finite() || scaled < 1.0 || scaled > (i128::MAX as f64) {
                        return Err(Error::Data(
                            format!("ohlc automatic date bar_width out of range at source row {source_row}").into(),
                        ));
                    }
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "bounded finite positive nanosecond count checked against i128::MAX"
                    )]
                    let w_ns = scaled.round() as i128;
                    resolve_horizontal_extent(
                        raw_time,
                        ResolvedOhlcWidth::DurationNs(w_ns),
                        numeric_spacing,
                        temporal_spacing,
                        x_scale,
                        x_converter,
                        x_display_unit,
                        temporal_x,
                        source_row,
                    )
                }
                ResolvedOhlcWidth::Data(_) => Err(Error::Data(
                    "ohlc data bar_width is not supported on a date axis; use duration or px"
                        .into(),
                )),
            }
        }
        RawTimeValue::Instant(ns) | RawTimeValue::Duration(ns) => {
            let axis = temporal_x.ok_or_else(|| {
                Error::Render("ohlc temporal time requires prepared temporal x-axis".into())
            })?;
            let center_disp = axis.to_display(ns)?;
            validate_scale_domain(x_scale, center_disp, "time", source_row)?;
            match width {
                ResolvedOhlcWidth::Px(w_px) => Ok((
                    HorizontalExtent::Px {
                        center: center_disp,
                        width_px: w_px,
                        decreasing: false,
                    },
                    None,
                )),
                ResolvedOhlcWidth::DurationNs(w_ns) => {
                    let half_floor = w_ns / 2;
                    let half_ceil = w_ns - half_floor;
                    if ns.checked_sub(half_ceil).is_none() || ns.checked_add(half_ceil).is_none() {
                        return Err(Error::Data(
                            format!("ohlc duration bar_width overflows temporal range at source row {source_row}").into(),
                        ));
                    }
                    let half_disp = crate::numeric::binary::signed_ratio(
                        BigInt::from(w_ns),
                        BigUint::from(2_u64) * BigUint::from(axis.divisor),
                    )?;
                    let left = center_disp - half_disp;
                    let right = center_disp + half_disp;
                    if !left.is_finite() || !right.is_finite() || exact_f64_eq(left, right) {
                        return Err(Error::Data(
                            format!("ohlc duration bar_width collapses or overflows temporal axis at source row {source_row}").into(),
                        ));
                    }
                    validate_scale_domain(x_scale, left, "bar_width left edge", source_row)?;
                    validate_scale_domain(x_scale, right, "bar_width right edge", source_row)?;
                    Ok((
                        HorizontalExtent::Data {
                            center: center_disp,
                            left,
                            right,
                            open_edge: left,
                            close_edge: right,
                        },
                        None,
                    ))
                }
                ResolvedOhlcWidth::LocalFraction(fraction) => {
                    let spacing_ns = temporal_spacing.ok_or_else(|| {
                        Error::Data(
                            "ohlc automatic bar_width requires at least two distinct timestamps with positive spacing; supply an explicit bar_width (px or duration)".into(),
                        )
                    })?;
                    let half_disp = crate::numeric::binary::signed_ratio(
                        BigInt::from(spacing_ns),
                        BigUint::from(2_u64) * BigUint::from(axis.divisor),
                    )? * fraction;
                    let left = center_disp - half_disp;
                    let right = center_disp + half_disp;
                    if !left.is_finite() || !right.is_finite() || exact_f64_eq(left, right) {
                        return Err(Error::Data(
                            format!(
                                "ohlc automatic bar_width collapses at source row {source_row}"
                            )
                            .into(),
                        ));
                    }
                    validate_scale_domain(x_scale, left, "bar_width left edge", source_row)?;
                    validate_scale_domain(x_scale, right, "bar_width right edge", source_row)?;
                    Ok((
                        HorizontalExtent::Data {
                            center: center_disp,
                            left,
                            right,
                            open_edge: left,
                            close_edge: right,
                        },
                        None,
                    ))
                }
                ResolvedOhlcWidth::Data(_) => Err(Error::Data(
                    "ohlc data bar_width is not supported on a temporal axis; use duration or px"
                        .into(),
                )),
            }
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "single audited pass validating OHLC invariants in raw price units, computing local positive spacing, and projecting display geometry"
)]
pub(crate) fn prepare(chart: &PlotDescription, data: PlotData<'_, '_>) -> Result<PreparedOhlc> {
    let PlotInput::Ohlc {
        time,
        open,
        high,
        low,
        close,
        style,
    } = chart.input_ref()
    else {
        return Err(Error::Render("OHLC preparation requires OHLC input".into()));
    };

    data.validate_row_source()?;
    validate_ohlc_input(time, open, high, low, close)?;
    let n = time.len();
    let is_temporal_x = !matches!(time, AxisValues::Numeric(_));
    if let Some(width_decl) = chart.bar_width_spec() {
        validate_bar_width_declaration(width_decl, is_temporal_x, n)?;
    }

    let x_temporal = data.resolved_temporal_axis(0)?;
    let temporal_x = x_temporal.as_ref();

    let x_spec = axis_spec(chart, 0);
    let y_spec = axis_spec(chart, 1);
    let x_scale = &x_spec.scale;
    let y_scale = &y_spec.scale;
    let x_relation = chart.axis_equivalency(0);
    let y_relation = chart.axis_equivalency(1);
    let x_axis_source_unit = x_spec.units.as_deref().and_then(|u| u.source.as_ref());
    let x_source_unit = time
        .as_numeric()
        .and_then(crate::NumericValues::get_unit)
        .or(x_axis_source_unit);
    let x_target_unit = x_spec.effective_unit();

    let x_converter = match (x_source_unit, x_target_unit) {
        (Some(src), Some(dst)) if src != dst => {
            Some(src.converter_in(dst, x_relation).map_err(|err| {
                Error::Data(format!("ohlc time unit conversion failed: {err}").into())
            })?)
        }
        _ => None,
    };
    let x_display_unit = x_target_unit.or(x_source_unit);

    let y_axis_source_unit = y_spec.units.as_deref().and_then(|u| u.source.as_ref());
    let price_ref_unit = open
        .get_unit()
        .or_else(|| high.get_unit())
        .or_else(|| low.get_unit())
        .or_else(|| close.get_unit())
        .or(y_axis_source_unit);
    let y_target_unit = y_spec.effective_unit();

    // Ensure all four price columns share one directly compatible physical dimension
    // (never allow an axis equivalency to mix distinct physical quantities as one price).
    let build_direct = |role: &str, col_unit: Option<&Unit>| -> Result<Option<Converter>> {
        match (col_unit, price_ref_unit) {
            (Some(src), Some(dst)) if src != dst => {
                src.converter_in(dst, None).map(Some).map_err(|err| {
                    Error::Data(
                        format!("ohlc {role} unit is incompatible with price dimension: {err}")
                            .into(),
                    )
                })
            }
            _ => Ok(None),
        }
    };
    let build_target = |role: &str, col_unit: Option<&Unit>| -> Result<Option<Converter>> {
        match (col_unit, y_target_unit) {
            (Some(src), Some(dst)) if src != dst => {
                src.converter_in(dst, y_relation).map(Some).map_err(|err| {
                    Error::Data(format!("ohlc {role} unit conversion failed: {err}").into())
                })
            }
            _ => Ok(None),
        }
    };
    let open_src_unit = open.get_unit().or(y_axis_source_unit);
    let high_src_unit = high.get_unit().or(y_axis_source_unit);
    let low_src_unit = low.get_unit().or(y_axis_source_unit);
    let close_src_unit = close.get_unit().or(y_axis_source_unit);

    let open_to_ref = build_direct("open", open_src_unit)?;
    let high_to_ref = build_direct("high", high_src_unit)?;
    let low_to_ref = build_direct("low", low_src_unit)?;
    let close_to_ref = build_direct("close", close_src_unit)?;

    let open_to_disp = build_target("open", open_src_unit)?;
    let high_to_disp = build_target("high", high_src_unit)?;
    let low_to_disp = build_target("low", low_src_unit)?;
    let close_to_disp = build_target("close", close_src_unit)?;

    let count = data.height();
    if count == 0 {
        return Ok(PreparedOhlc {
            records: Vec::new(),
            style: *style,
            ranges: [None, None],
        });
    }

    let source_rows = chart.source_row_map();
    let mut raw_times = Vec::new();
    let mut time_anchors = Vec::new();
    let mut width_choices = Vec::new();
    reserve_source(&mut raw_times, count)?;
    reserve_source(&mut time_anchors, count)?;
    reserve_source(&mut width_choices, count)?;
    let mut needs_auto_spacing = false;
    for row in 0..count {
        crate::operation::check()?;
        let slot = data.row_index(row);
        let row_id = source_rows.and_then(|sr| sr.get(slot));
        let source_row = data.source_row(row);
        let (raw_t, anchor) = read_raw_time(time, slot, source_row)?;
        let width_choice = if let Some(override_width) =
            resolve_edit_bar_width(chart, *style, slot, row_id, is_temporal_x)
        {
            override_width
        } else if let Some(decl) = chart.bar_width_spec() {
            resolve_declared_width_at(decl, slot, source_row, x_source_unit)?
        } else {
            ResolvedOhlcWidth::LocalFraction(AUTO_SPACING_FRACTION)
        };
        if matches!(width_choice, ResolvedOhlcWidth::LocalFraction(_)) {
            needs_auto_spacing = true;
        }
        push_source(&mut raw_times, raw_t)?;
        push_source(&mut time_anchors, anchor)?;
        push_source(&mut width_choices, width_choice)?;
    }

    let numeric_spacings = if needs_auto_spacing && !is_temporal_x {
        compute_local_positive_spacings(&raw_times)?
    } else {
        Vec::new()
    };
    let temporal_spacings = if needs_auto_spacing && is_temporal_x {
        compute_local_positive_spacings_i128(&raw_times)?
    } else {
        Vec::new()
    };

    let fill_alpha_spec =
        chart.prepare_alpha(AlphaTarget::Fill, AlphaUnitKind::Observation, &[])?;
    let line_alpha_spec =
        chart.prepare_alpha(AlphaTarget::Line, AlphaUnitKind::Observation, &[])?;

    let mut records = Vec::new();
    reserve_source(&mut records, count)?;
    let mut x_min = f64::INFINITY;
    let mut x_max = f64::NEG_INFINITY;
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;

    for row in 0..count {
        crate::operation::check()?;
        let slot = data.row_index(row);
        let source_row = data.source_row(row);

        let o_val = read_finite_numeric(open, slot, "open", source_row)?;
        let h_val = read_finite_numeric(high, slot, "high", source_row)?;
        let l_val = read_finite_numeric(low, slot, "low", source_row)?;
        let c_val = read_finite_numeric(close, slot, "close", source_row)?;

        // Align all four prices in the shared raw source reference unit BEFORE display conversion.
        let o_raw = apply_converter(open_to_ref.as_ref(), o_val, "open", source_row)?;
        let h_raw = apply_converter(high_to_ref.as_ref(), h_val, "high", source_row)?;
        let l_raw = apply_converter(low_to_ref.as_ref(), l_val, "low", source_row)?;
        let c_raw = apply_converter(close_to_ref.as_ref(), c_val, "close", source_row)?;

        let oc_min = o_raw.min(c_raw);
        let oc_max = o_raw.max(c_raw);
        if l_raw > oc_min || oc_max > h_raw || l_raw > h_raw {
            return Err(Error::Data(
                format!(
                    "ohlc prices violate low <= min(open, close) <= max(open, close) <= high at source row {source_row} (open={o_raw}, high={h_raw}, low={l_raw}, close={c_raw})"
                )
                .into(),
            ));
        }

        let direction = if exact_f64_eq(c_raw, o_raw) {
            TradeDirection::Unchanged
        } else if c_raw > o_raw {
            TradeDirection::Rising
        } else {
            TradeDirection::Falling
        };

        let open_disp = apply_converter(open_to_disp.as_ref(), o_val, "open", source_row)?;
        let high_disp = apply_converter(high_to_disp.as_ref(), h_val, "high", source_row)?;
        let low_disp = apply_converter(low_to_disp.as_ref(), l_val, "low", source_row)?;
        let close_disp = apply_converter(close_to_disp.as_ref(), c_val, "close", source_row)?;

        for (role, val) in [
            ("open", open_disp),
            ("high", high_disp),
            ("low", low_disp),
            ("close", close_disp),
        ] {
            if !val.is_finite() {
                return Err(Error::Data(
                    format!("ohlc {role} overflows display unit at source row {source_row}").into(),
                ));
            }
            validate_scale_domain(y_scale, val, role, source_row)?;
        }

        if !exact_f64_eq(h_raw, l_raw) && exact_f64_eq(high_disp, low_disp) {
            return Err(Error::Data(
                format!("ohlc high/low range collapses in display unit at source row {source_row}")
                    .into(),
            ));
        }
        if !exact_f64_eq(o_raw, c_raw) && exact_f64_eq(open_disp, close_disp) {
            return Err(Error::Data(
                format!(
                    "ohlc open/close body collapses in display unit at source row {source_row}"
                )
                .into(),
            ));
        }

        let (horizontal, num_x_anchor) = resolve_horizontal_extent(
            raw_times[row],
            width_choices[row],
            numeric_spacings.get(row).copied().flatten(),
            temporal_spacings.get(row).copied().flatten(),
            x_scale,
            x_converter.as_ref(),
            x_display_unit,
            temporal_x,
            source_row,
        )?;

        let (hx0, hx1) = horizontal.display_bounds();
        x_min = x_min.min(hx0);
        x_max = x_max.max(hx1);
        let row_y_lo = low_disp.min(high_disp).min(open_disp).min(close_disp);
        let row_y_hi = low_disp.max(high_disp).max(open_disp).max(close_disp);
        y_min = y_min.min(row_y_lo);
        y_max = y_max.max(row_y_hi);

        let x_coord = time_anchors[row].clone().or(num_x_anchor);
        let y_coord = DataCoordinate::numeric(NumericCoordinate(
            close_disp,
            y_target_unit.or(price_ref_unit).cloned(),
        ))
        .ok();
        let data_position = match (x_coord, y_coord) {
            (Some(x), Some(y)) => Some(DataPosition { x, y }),
            _ => None,
        };
        let fill_alpha = ObservationAlpha::resolve(data, &fill_alpha_spec, row)?;
        let line_alpha = ObservationAlpha::resolve(data, &line_alpha_spec, row)?;

        records.push(PreparedRecord {
            slot,
            horizontal,
            open_disp,
            high_disp,
            low_disp,
            close_disp,
            direction,
            fill_alpha,
            line_alpha,
            data_position,
        });
    }

    let x_range = (x_min.is_finite() && x_max.is_finite()).then_some((x_min, x_max));
    let y_range = (y_min.is_finite() && y_max.is_finite()).then_some((y_min, y_max));

    Ok(PreparedOhlc {
        records,
        style: *style,
        ranges: [x_range, y_range],
    })
}

/// Measured OHLC drawing payload committed to the winning layout.
#[derive(Debug, Clone)]
pub(crate) struct OhlcPayload {
    clip: crate::layout::PixelRect,
    polygons: Vec<[Point2D; 4]>,
    segments: Vec<[Point2D; 2]>,
    items: Vec<DrawnOhlcMark>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

#[derive(Debug, Clone)]
enum DrawnOhlcGeometry {
    /// Complete unclipped polygon(s) with fill + stroke.
    Polygons {
        range: std::ops::Range<usize>,
        fill: FillStyle,
    },
    /// Clipped body fill (no fake border on cut edges) + only unclipped original border segments.
    ClippedBody {
        fill_range: std::ops::Range<usize>,
        fill: FillStyle,
        edge_range: std::ops::Range<usize>,
        edge_style: LineStyle,
    },
    /// Line segments (wicks, doji crossbars, open/close ticks).
    Lines {
        range: std::ops::Range<usize>,
        style: LineStyle,
    },
}

#[derive(Debug, Clone)]
struct DrawnOhlcMark {
    role: ElementRole,
    row_slot: usize,
    row_id: Option<usize>,
    data_position: Option<DataPosition>,
    geometry: DrawnOhlcGeometry,
}

impl OhlcPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        with_clip(backend, self.clip, |backend| {
            for item in &self.items {
                let mut tag = PrimaryMarkTag::role(item.role).with_row(item.row_slot, item.row_id);
                tag.data_pos.clone_from(&item.data_position);
                with_mark_tag(backend, &tag, |b| match &item.geometry {
                    DrawnOhlcGeometry::Polygons { range, fill } => self.polygons[range.clone()]
                        .iter()
                        .try_for_each(|quad| b.draw_polygon(quad, fill)),
                    DrawnOhlcGeometry::ClippedBody {
                        fill_range,
                        fill,
                        edge_range,
                        edge_style,
                    } => {
                        for quad in &self.polygons[fill_range.clone()] {
                            b.draw_polygon(quad, fill)?;
                        }
                        for seg in &self.segments[edge_range.clone()] {
                            b.draw_line(seg, edge_style)?;
                        }
                        Ok(())
                    }
                    DrawnOhlcGeometry::Lines { range, style } => self.segments[range.clone()]
                        .iter()
                        .try_for_each(|seg| b.draw_line(seg, style)),
                })?;
            }
            Ok(())
        })
    }
}

/// Append vertical wick segment(s) clipped cleanly to window and axis breaks (no end caps at cuts).
fn append_vertical_segment(
    segments: &mut Vec<[Point2D; 2]>,
    projection: &crate::layout::Projection,
    x: f64,
    y_a: f64,
    y_b: f64,
) -> Result<()> {
    let x_win = ordered_range(projection.x_range());
    let y_win = ordered_range(projection.y_range());
    if x < x_win.0 || x > x_win.1 || projection.x_breaks().iter().any(|g| g.contains_open(x)) {
        return Ok(());
    }
    let y0 = y_a.min(y_b);
    let y1 = y_a.max(y_b);
    let vy0 = y0.max(y_win.0);
    let vy1 = y1.min(y_win.1);
    if vy0 >= vy1 {
        return Ok(());
    }
    if projection.x_breaks().is_empty() && projection.y_breaks().is_empty() {
        let (px0, py0) = projection.try_project(x, vy0)?;
        let (px1, py1) = projection.try_project(x, vy1)?;
        reserve_source(segments, 1)?;
        segments.push([Point2D::new(px0, py0), Point2D::new(px1, py1)]);
    } else {
        for piece in split_segment_by_breaks(
            (x, vy0),
            (x, vy1),
            projection.x_breaks(),
            projection.y_breaks(),
        )? {
            let [(ax, ay), (bx, by)] = piece.points;
            let (px0, py0) = projection.try_project(ax, ay)?;
            let (px1, py1) = projection.try_project(bx, by)?;
            reserve_source(segments, 1)?;
            segments.push([Point2D::new(px0, py0), Point2D::new(px1, py1)]);
        }
    }
    Ok(())
}

/// Append horizontal segment(s) in data coordinates clipped cleanly to window & breaks.
fn append_horizontal_data_segment(
    segments: &mut Vec<[Point2D; 2]>,
    projection: &crate::layout::Projection,
    x_a: f64,
    x_b: f64,
    y: f64,
) -> Result<()> {
    let x_win = ordered_range(projection.x_range());
    let y_win = ordered_range(projection.y_range());
    if y < y_win.0 || y > y_win.1 || projection.y_breaks().iter().any(|g| g.contains_open(y)) {
        return Ok(());
    }
    let x0 = x_a.min(x_b);
    let x1 = x_a.max(x_b);
    let vx0 = x0.max(x_win.0);
    let vx1 = x1.min(x_win.1);
    if vx0 >= vx1 {
        return Ok(());
    }
    if projection.x_breaks().is_empty() && projection.y_breaks().is_empty() {
        let (px0, py0) = projection.try_project(vx0, y)?;
        let (px1, py1) = projection.try_project(vx1, y)?;
        reserve_source(segments, 1)?;
        segments.push([Point2D::new(px0, py0), Point2D::new(px1, py1)]);
    } else {
        for piece in split_segment_by_breaks(
            (vx0, y),
            (vx1, y),
            projection.x_breaks(),
            projection.y_breaks(),
        )? {
            let [(ax, ay), (bx, by)] = piece.points;
            let (px0, py0) = projection.try_project(ax, ay)?;
            let (px1, py1) = projection.try_project(bx, by)?;
            reserve_source(segments, 1)?;
            segments.push([Point2D::new(px0, py0), Point2D::new(px1, py1)]);
        }
    }
    Ok(())
}

/// Compute sorted physical X pixel segments of the panel separated by axis-break gaps.
fn physical_x_segments(projection: &crate::layout::Projection) -> Result<Vec<(f64, f64)>> {
    let (x0, x1, _, _) = projection.pixel_box();
    let p_lo = x0.min(x1);
    let p_hi = x0.max(x1);
    let span = p_hi - p_lo;
    let raw_gaps = projection.x_gap_fractions();
    if raw_gaps.is_empty() || span <= 0.0 {
        let mut out = Vec::new();
        reserve_source(&mut out, 1)?;
        out.push((p_lo, p_hi));
        return Ok(out);
    }
    let mut gaps = Vec::new();
    reserve_source(&mut gaps, raw_gaps.len())?;
    let reversed = projection.x_reversed();
    for &(glo, ghi) in raw_gaps {
        let (a, b) = if reversed {
            (1.0 - ghi, 1.0 - glo)
        } else {
            (glo, ghi)
        };
        let lo = (p_lo + a * span).clamp(p_lo, p_hi);
        let hi = (p_lo + b * span).clamp(p_lo, p_hi);
        if lo < hi {
            gaps.push((lo, hi));
        }
    }
    sort_source_by(&mut gaps, |a, b| a.0.total_cmp(&b.0))?;
    let mut segs = Vec::new();
    reserve_source(&mut segs, gaps.len() + 1)?;
    let mut cursor = p_lo;
    for (glo, ghi) in gaps {
        if glo > cursor {
            segs.push((cursor, glo));
        }
        cursor = cursor.max(ghi);
    }
    if p_hi > cursor {
        segs.push((cursor, p_hi));
    }
    Ok(segs)
}

/// Clip a pixel-space horizontal span `[raw_left, raw_right]` anchored at `cx` to the physical
/// panel segment belonging to `cx` (never painting across break gaps, while retaining partial
/// visibility when an off-window center's pixel width enters the panel).
fn clip_px_span_to_segment(
    cx: f64,
    raw_left: f64,
    raw_right: f64,
    segs: &[(f64, f64)],
) -> Option<(f64, f64)> {
    const EPS: f64 = 1e-6;
    let first = *segs.first()?;
    let last = *segs.last()?;
    let seg = if cx < first.0 - EPS {
        first
    } else if cx > last.1 + EPS {
        last
    } else {
        *segs
            .iter()
            .find(|&&(lo, hi)| cx >= lo - EPS && cx <= hi + EPS)?
    };
    let px0 = raw_left.max(seg.0);
    let px1 = raw_right.min(seg.1);
    (px0 < px1).then_some((px0, px1))
}

/// Append horizontal segment in CSS pixel offsets around a projected data anchor, recording
/// unclipped ink for automatic-domain expansion and clipping painted ink to the owning physical
/// panel segment.
#[expect(
    clippy::too_many_arguments,
    reason = "needs projection, physical break segments, unclipped full-ink collector, and style"
)]
fn append_horizontal_px_segment(
    segments: &mut Vec<[Point2D; 2]>,
    full: &mut crate::render::geometry::GeometrySnapshot,
    full_style: &LineStyle,
    projection: &crate::layout::Projection,
    x_phys_segments: &[(f64, f64)],
    x_center: f64,
    dx_left: f64,
    dx_right: f64,
    y: f64,
) -> Result<()> {
    let x_win = ordered_range(projection.x_range());
    let y_win = ordered_range(projection.y_range());
    if projection
        .x_breaks()
        .iter()
        .any(|g| g.contains_open(x_center))
        || y < y_win.0
        || y > y_win.1
        || projection.y_breaks().iter().any(|g| g.contains_open(y))
    {
        return Ok(());
    }
    let cx = projection.try_project_axis(AxisSide::Bottom, x_center)?;
    let py = projection.try_project_axis(AxisSide::Left, y)?;
    let raw_left = (cx + dx_left).min(cx + dx_right);
    let raw_right = (cx + dx_left).max(cx + dx_right);
    if raw_left >= raw_right {
        return Ok(());
    }
    if x_center >= x_win.0 && x_center <= x_win.1 {
        full.line(
            &[Point2D::new(raw_left, py), Point2D::new(raw_right, py)],
            full_style,
            None,
        )?;
    }
    let Some((a, b)) = clip_px_span_to_segment(cx, raw_left, raw_right, x_phys_segments) else {
        return Ok(());
    };
    reserve_source(segments, 1)?;
    segments.push([Point2D::new(a, py), Point2D::new(b, py)]);
    Ok(())
}

/// Build clipped body fill polygons and ONLY unclipped original boundary edge segments so that
/// window clipping or axis breaks NEVER fabricate synthetic end-caps along the cut boundary.
fn append_data_candle_body(
    polygons: &mut Vec<[Point2D; 4]>,
    segments: &mut Vec<[Point2D; 2]>,
    projection: &crate::layout::Projection,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
) -> Result<bool> {
    let x_win = ordered_range(projection.x_range());
    let y_win = ordered_range(projection.y_range());
    let vx0 = x0.max(x_win.0);
    let vx1 = x1.min(x_win.1);
    let vy0 = y0.max(y_win.0);
    let vy1 = y1.min(y_win.1);
    if vx0 >= vx1 || vy0 >= vy1 {
        return Ok(false);
    }

    let x_pieces = FloatingAxis::sample_varying_segments((vx0, vx1), projection.x_breaks());
    let y_pieces = FloatingAxis::sample_varying_segments((vy0, vy1), projection.y_breaks());
    if x_pieces.is_empty() || y_pieces.is_empty() {
        return Ok(false);
    }
    let x_clipped =
        x_pieces.len() != 1 || !exact_f64_eq(x_pieces[0].0, x0) || !exact_f64_eq(x_pieces[0].1, x1);
    let y_clipped =
        y_pieces.len() != 1 || !exact_f64_eq(y_pieces[0].0, y0) || !exact_f64_eq(y_pieces[0].1, y1);
    let clipped_any = x_clipped || y_clipped;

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

    if clipped_any {
        // Draw ONLY original edges that survived window & break clipping intact.
        if y_pieces.first().is_some_and(|&(a, _)| exact_f64_eq(a, y0)) {
            for &(rx0, rx1) in &x_pieces {
                if rx0 < rx1 {
                    let (ax, ay) = projection.try_project(rx0, y0)?;
                    let (bx, by) = projection.try_project(rx1, y0)?;
                    reserve_source(segments, 1)?;
                    segments.push([Point2D::new(ax, ay), Point2D::new(bx, by)]);
                }
            }
        }
        if y_pieces.last().is_some_and(|&(_, b)| exact_f64_eq(b, y1)) {
            for &(rx0, rx1) in &x_pieces {
                if rx0 < rx1 {
                    let (ax, ay) = projection.try_project(rx0, y1)?;
                    let (bx, by) = projection.try_project(rx1, y1)?;
                    reserve_source(segments, 1)?;
                    segments.push([Point2D::new(ax, ay), Point2D::new(bx, by)]);
                }
            }
        }
        if x_pieces.first().is_some_and(|&(a, _)| exact_f64_eq(a, x0)) {
            for &(ry0, ry1) in &y_pieces {
                if ry0 < ry1 {
                    let (ax, ay) = projection.try_project(x0, ry0)?;
                    let (bx, by) = projection.try_project(x0, ry1)?;
                    reserve_source(segments, 1)?;
                    segments.push([Point2D::new(ax, ay), Point2D::new(bx, by)]);
                }
            }
        }
        if x_pieces.last().is_some_and(|&(_, b)| exact_f64_eq(b, x1)) {
            for &(ry0, ry1) in &y_pieces {
                if ry0 < ry1 {
                    let (ax, ay) = projection.try_project(x1, ry0)?;
                    let (bx, by) = projection.try_project(x1, ry1)?;
                    reserve_source(segments, 1)?;
                    segments.push([Point2D::new(ax, ay), Point2D::new(bx, by)]);
                }
            }
        }
    }
    Ok(clipped_any)
}

#[expect(
    clippy::too_many_arguments,
    reason = "records unclipped full ink and clipped break-safe polygon/edge geometry in one pass"
)]
fn append_px_candle_body(
    polygons: &mut Vec<[Point2D; 4]>,
    segments: &mut Vec<[Point2D; 2]>,
    full: &mut crate::render::geometry::GeometrySnapshot,
    full_fill: &FillStyle,
    projection: &crate::layout::Projection,
    x_phys_segments: &[(f64, f64)],
    x_center: f64,
    width_px: f64,
    y0: f64,
    y1: f64,
) -> Result<bool> {
    let x_win = ordered_range(projection.x_range());
    let y_win = ordered_range(projection.y_range());
    if projection
        .x_breaks()
        .iter()
        .any(|g| g.contains_open(x_center))
    {
        return Ok(false);
    }
    let vy0 = y0.max(y_win.0);
    let vy1 = y1.min(y_win.1);
    if vy0 >= vy1 {
        return Ok(false);
    }
    let y_pieces = FloatingAxis::sample_varying_segments((vy0, vy1), projection.y_breaks());
    if y_pieces.is_empty() {
        return Ok(false);
    }
    let cx = projection.try_project_axis(AxisSide::Bottom, x_center)?;
    let raw_left = cx - width_px * 0.5;
    let raw_right = cx + width_px * 0.5;

    if x_center >= x_win.0 && x_center <= x_win.1 {
        for &(ry0, ry1) in &y_pieces {
            if ry0 >= ry1 {
                continue;
            }
            crate::operation::check()?;
            let py0 = projection.try_project_axis(AxisSide::Left, ry0)?;
            let py1 = projection.try_project_axis(AxisSide::Left, ry1)?;
            full.polygon(
                &[
                    Point2D::new(raw_left, py0),
                    Point2D::new(raw_left, py1),
                    Point2D::new(raw_right, py1),
                    Point2D::new(raw_right, py0),
                ],
                full_fill,
                None,
            )?;
        }
    }

    let Some((px0, px1)) = clip_px_span_to_segment(cx, raw_left, raw_right, x_phys_segments) else {
        return Ok(false);
    };

    let eps = 1e-9;
    let y_clipped =
        y_pieces.len() != 1 || !exact_f64_eq(y_pieces[0].0, y0) || !exact_f64_eq(y_pieces[0].1, y1);
    let x_clipped = px0 > raw_left + eps || px1 < raw_right - eps;
    let clipped_any = x_clipped || y_clipped;

    for &(ry0, ry1) in &y_pieces {
        if ry0 >= ry1 {
            continue;
        }
        crate::operation::check()?;
        let py0 = projection.try_project_axis(AxisSide::Left, ry0)?;
        let py1 = projection.try_project_axis(AxisSide::Left, ry1)?;
        reserve_source(polygons, 1)?;
        polygons.push([
            Point2D::new(px0, py0),
            Point2D::new(px0, py1),
            Point2D::new(px1, py1),
            Point2D::new(px1, py0),
        ]);
    }

    if clipped_any {
        if y_pieces.first().is_some_and(|&(a, _)| exact_f64_eq(a, y0)) {
            let py = projection.try_project_axis(AxisSide::Left, y0)?;
            reserve_source(segments, 1)?;
            segments.push([Point2D::new(px0, py), Point2D::new(px1, py)]);
        }
        if y_pieces.last().is_some_and(|&(_, b)| exact_f64_eq(b, y1)) {
            let py = projection.try_project_axis(AxisSide::Left, y1)?;
            reserve_source(segments, 1)?;
            segments.push([Point2D::new(px0, py), Point2D::new(px1, py)]);
        }
        if px0 <= raw_left + eps {
            for &(ry0, ry1) in &y_pieces {
                if ry0 < ry1 {
                    let py0 = projection.try_project_axis(AxisSide::Left, ry0)?;
                    let py1 = projection.try_project_axis(AxisSide::Left, ry1)?;
                    reserve_source(segments, 1)?;
                    segments.push([Point2D::new(px0, py0), Point2D::new(px0, py1)]);
                }
            }
        }
        if px1 >= raw_right - eps {
            for &(ry0, ry1) in &y_pieces {
                if ry0 < ry1 {
                    let py0 = projection.try_project_axis(AxisSide::Left, ry0)?;
                    let py1 = projection.try_project_axis(AxisSide::Left, ry1)?;
                    reserve_source(segments, 1)?;
                    segments.push([Point2D::new(px1, py0), Point2D::new(px1, py1)]);
                }
            }
        }
    }
    Ok(clipped_any)
}

#[expect(
    clippy::too_many_lines,
    reason = "measures candle/tick geometry, print-distinguishable defaults, clipping without fake caps, and automatic ink expansion in one pass"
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
    let crate::orchestrator::registration::FamilyRef::Ohlc(prepared) = reg.family.as_ref() else {
        return Err(Error::Render("OHLC measurement requires root-prepared marks".into()).into());
    };

    // Print-distinguishable defaults:
    // - Rising: open/hollow high-luminance body with strong accent-0 outline.
    // - Falling: solid dark accent-1 body with matching dark outline.
    // - Unchanged: high-contrast neutral dark crossbar / wick.
    let accents = AccentColors::resolve(request.marks.get_accents(), 2)?;
    let rising_rgb = accents.color(0)?;
    let falling_rgb = accents.color(1)?;
    let rising_stroke = Color::rgb(rising_rgb.0, rising_rgb.1, rising_rgb.2);
    let falling_color = Color::rgb(falling_rgb.0, falling_rgb.1, falling_rgb.2);
    let neutral_color = Color::rgb(52, 58, 64);
    let hollow_fill = Color::rgb(252, 252, 252);

    let rising_fill = FillStyle::new(hollow_fill, rising_stroke, CANDLE_STROKE_WIDTH);
    let falling_fill = FillStyle::new(falling_color, falling_color, CANDLE_STROKE_WIDTH);

    let base_wick = {
        let mut s = base_line_style(request, None);
        s.width = s.width.max(WICK_MIN_STROKE_WIDTH);
        s
    };
    let rising_line = LineStyle {
        color: rising_stroke,
        width: base_wick.width,
        pattern: base_wick.pattern.clone(),
    };
    let falling_line = LineStyle {
        color: falling_color,
        width: base_wick.width,
        pattern: base_wick.pattern.clone(),
    };
    let neutral_line = LineStyle {
        color: neutral_color,
        width: base_wick.width,
        pattern: base_wick.pattern.clone(),
    };
    let doji_line = LineStyle {
        color: neutral_color,
        width: base_wick.width.max(DOJI_STROKE_WIDTH),
        pattern: base_wick.pattern.clone(),
    };

    let projection = &layout.projection;
    let clip = projection.panel_box();
    let x_reversed = projection.x_reversed();
    let x_phys_segments = physical_x_segments(projection)?;
    let mut polygons = Vec::new();
    let mut segments = Vec::new();
    let mut items = Vec::new();
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let mut full = crate::render::geometry::GeometrySnapshot::new();

    if chart.primary_present_spec() && chart.primary_visible_spec() {
        reserve_source(&mut items, prepared.records.len() * 3)?;
        for rec in &prepared.records {
            crate::operation::check()?;
            let row_id = chart.source_row_map().and_then(|sr| sr.get(rec.slot));
            let wick_base = match rec.direction {
                TradeDirection::Rising => &rising_line,
                TradeDirection::Falling => &falling_line,
                TradeDirection::Unchanged => &neutral_line,
            };
            let wick_style = line_style(rec.line_alpha.value, wick_base.clone());
            let body_lo = rec.open_disp.min(rec.close_disp);
            let body_hi = rec.open_disp.max(rec.close_disp);
            let low_edge = rec.low_disp.min(rec.high_disp);
            let high_edge = rec.low_disp.max(rec.high_disp);

            match prepared.style {
                OhlcStyle::Candle => {
                    // 1. Wick (outside candle body so hollow/alpha bodies stay unobstructed).
                    let wick_start = segments.len();
                    if rec.direction == TradeDirection::Unchanged || exact_f64_eq(body_lo, body_hi)
                    {
                        append_vertical_segment(
                            &mut segments,
                            projection,
                            rec.horizontal.center(),
                            low_edge,
                            high_edge,
                        )?;
                    } else {
                        if low_edge < body_lo {
                            append_vertical_segment(
                                &mut segments,
                                projection,
                                rec.horizontal.center(),
                                low_edge,
                                body_lo,
                            )?;
                        }
                        if body_hi < high_edge {
                            append_vertical_segment(
                                &mut segments,
                                projection,
                                rec.horizontal.center(),
                                body_hi,
                                high_edge,
                            )?;
                        }
                    }
                    if wick_start < segments.len() {
                        for seg in &segments[wick_start..] {
                            geometry.line(seg, &wick_style, Some(clip))?;
                            full.line(seg, &wick_style, None)?;
                        }
                        items.push(DrawnOhlcMark {
                            role: ElementRole::Wick,
                            row_slot: rec.slot,
                            row_id,
                            data_position: rec.data_position.clone(),
                            geometry: DrawnOhlcGeometry::Lines {
                                range: wick_start..segments.len(),
                                style: wick_style.clone(),
                            },
                        });
                    }

                    // 2. CandleBody (or visible horizontal crossbar when open == close).
                    if rec.direction == TradeDirection::Unchanged || exact_f64_eq(body_lo, body_hi)
                    {
                        let bar_start = segments.len();
                        let cross_style = line_style(rec.line_alpha.value, doji_line.clone());
                        match rec.horizontal {
                            HorizontalExtent::Data { left, right, .. } => {
                                append_horizontal_data_segment(
                                    &mut segments,
                                    projection,
                                    left,
                                    right,
                                    rec.open_disp,
                                )?;
                            }
                            HorizontalExtent::Px {
                                center, width_px, ..
                            } => {
                                append_horizontal_px_segment(
                                    &mut segments,
                                    &mut full,
                                    &cross_style,
                                    projection,
                                    &x_phys_segments,
                                    center,
                                    -width_px * 0.5,
                                    width_px * 0.5,
                                    rec.open_disp,
                                )?;
                            }
                        }
                        if bar_start < segments.len() {
                            for seg in &segments[bar_start..] {
                                geometry.line(seg, &cross_style, Some(clip))?;
                                if matches!(rec.horizontal, HorizontalExtent::Data { .. }) {
                                    full.line(seg, &cross_style, None)?;
                                }
                            }
                            items.push(DrawnOhlcMark {
                                role: ElementRole::CandleBody,
                                row_slot: rec.slot,
                                row_id,
                                data_position: rec.data_position.clone(),
                                geometry: DrawnOhlcGeometry::Lines {
                                    range: bar_start..segments.len(),
                                    style: cross_style,
                                },
                            });
                        }
                    } else {
                        let base_fill = match rec.direction {
                            TradeDirection::Rising => rising_fill.clone(),
                            TradeDirection::Falling | TradeDirection::Unchanged => {
                                falling_fill.clone()
                            }
                        };
                        let styled_fill = fill_style(rec.fill_alpha.value, base_fill);
                        let poly_start = polygons.len();
                        let edge_start = segments.len();
                        let clipped = match rec.horizontal {
                            HorizontalExtent::Data { left, right, .. } => append_data_candle_body(
                                &mut polygons,
                                &mut segments,
                                projection,
                                left,
                                right,
                                body_lo,
                                body_hi,
                            )?,
                            HorizontalExtent::Px {
                                center, width_px, ..
                            } => append_px_candle_body(
                                &mut polygons,
                                &mut segments,
                                &mut full,
                                &styled_fill,
                                projection,
                                &x_phys_segments,
                                center,
                                width_px,
                                body_lo,
                                body_hi,
                            )?,
                        };
                        if poly_start < polygons.len() {
                            let is_data = matches!(rec.horizontal, HorizontalExtent::Data { .. });
                            if clipped {
                                let fill_only =
                                    FillStyle::new(styled_fill.color, Color::TRANSPARENT, 0.0);
                                let edge_style = LineStyle {
                                    color: styled_fill.stroke,
                                    width: styled_fill.stroke_width,
                                    pattern: crate::style::LinePattern::Solid,
                                };
                                for quad in &polygons[poly_start..] {
                                    geometry.polygon(quad, &fill_only, Some(clip))?;
                                    if is_data {
                                        full.polygon(quad, &fill_only, None)?;
                                    }
                                }
                                for seg in &segments[edge_start..] {
                                    geometry.line(seg, &edge_style, Some(clip))?;
                                    if is_data {
                                        full.line(seg, &edge_style, None)?;
                                    }
                                }
                                items.push(DrawnOhlcMark {
                                    role: ElementRole::CandleBody,
                                    row_slot: rec.slot,
                                    row_id,
                                    data_position: rec.data_position.clone(),
                                    geometry: DrawnOhlcGeometry::ClippedBody {
                                        fill_range: poly_start..polygons.len(),
                                        fill: fill_only,
                                        edge_range: edge_start..segments.len(),
                                        edge_style,
                                    },
                                });
                            } else {
                                for quad in &polygons[poly_start..] {
                                    geometry.polygon(quad, &styled_fill, Some(clip))?;
                                    if is_data {
                                        full.polygon(quad, &styled_fill, None)?;
                                    }
                                }
                                items.push(DrawnOhlcMark {
                                    role: ElementRole::CandleBody,
                                    row_slot: rec.slot,
                                    row_id,
                                    data_position: rec.data_position.clone(),
                                    geometry: DrawnOhlcGeometry::Polygons {
                                        range: poly_start..polygons.len(),
                                        fill: styled_fill,
                                    },
                                });
                            }
                        }
                    }
                }
                OhlcStyle::Ticks => {
                    // 1. Full high-to-low vertical wick.
                    let wick_start = segments.len();
                    append_vertical_segment(
                        &mut segments,
                        projection,
                        rec.horizontal.center(),
                        low_edge,
                        high_edge,
                    )?;
                    if wick_start < segments.len() {
                        for seg in &segments[wick_start..] {
                            geometry.line(seg, &wick_style, Some(clip))?;
                            full.line(seg, &wick_style, None)?;
                        }
                        items.push(DrawnOhlcMark {
                            role: ElementRole::Wick,
                            row_slot: rec.slot,
                            row_id,
                            data_position: rec.data_position.clone(),
                            geometry: DrawnOhlcGeometry::Lines {
                                range: wick_start..segments.len(),
                                style: wick_style.clone(),
                            },
                        });
                    }

                    // 2. OpenTick (earlier-time side to center at y = open).
                    let open_start = segments.len();
                    match rec.horizontal {
                        HorizontalExtent::Data {
                            center, open_edge, ..
                        } => {
                            append_horizontal_data_segment(
                                &mut segments,
                                projection,
                                open_edge,
                                center,
                                rec.open_disp,
                            )?;
                        }
                        HorizontalExtent::Px {
                            center,
                            width_px,
                            decreasing,
                        } => {
                            let flip = x_reversed ^ decreasing;
                            let dx = if flip {
                                width_px * 0.5
                            } else {
                                -width_px * 0.5
                            };
                            append_horizontal_px_segment(
                                &mut segments,
                                &mut full,
                                &wick_style,
                                projection,
                                &x_phys_segments,
                                center,
                                dx,
                                0.0,
                                rec.open_disp,
                            )?;
                        }
                    }
                    if open_start < segments.len() {
                        for seg in &segments[open_start..] {
                            geometry.line(seg, &wick_style, Some(clip))?;
                            if matches!(rec.horizontal, HorizontalExtent::Data { .. }) {
                                full.line(seg, &wick_style, None)?;
                            }
                        }
                        items.push(DrawnOhlcMark {
                            role: ElementRole::OpenTick,
                            row_slot: rec.slot,
                            row_id,
                            data_position: rec.data_position.clone(),
                            geometry: DrawnOhlcGeometry::Lines {
                                range: open_start..segments.len(),
                                style: wick_style.clone(),
                            },
                        });
                    }

                    // 3. CloseTick (center to later-time side at y = close).
                    let close_start = segments.len();
                    match rec.horizontal {
                        HorizontalExtent::Data {
                            center, close_edge, ..
                        } => {
                            append_horizontal_data_segment(
                                &mut segments,
                                projection,
                                center,
                                close_edge,
                                rec.close_disp,
                            )?;
                        }
                        HorizontalExtent::Px {
                            center,
                            width_px,
                            decreasing,
                        } => {
                            let flip = x_reversed ^ decreasing;
                            let dx = if flip {
                                -width_px * 0.5
                            } else {
                                width_px * 0.5
                            };
                            append_horizontal_px_segment(
                                &mut segments,
                                &mut full,
                                &wick_style,
                                projection,
                                &x_phys_segments,
                                center,
                                0.0,
                                dx,
                                rec.close_disp,
                            )?;
                        }
                    }
                    if close_start < segments.len() {
                        for seg in &segments[close_start..] {
                            geometry.line(seg, &wick_style, Some(clip))?;
                            if matches!(rec.horizontal, HorizontalExtent::Data { .. }) {
                                full.line(seg, &wick_style, None)?;
                            }
                        }
                        items.push(DrawnOhlcMark {
                            role: ElementRole::CloseTick,
                            row_slot: rec.slot,
                            row_id,
                            data_position: rec.data_position.clone(),
                            geometry: DrawnOhlcGeometry::Lines {
                                range: close_start..segments.len(),
                                style: wick_style,
                            },
                        });
                    }
                }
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
            reg.raw_windows()[1].is_none() && reg.axes.groups(1).is_none(),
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

    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(SelectedMarkPlan {
            payload: MarkPayload::Ohlc(OhlcPayload {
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
