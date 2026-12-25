//! Two-dimensional Cartesian errorbar plot with reusable horizontal, vertical, or dual-axis
//! error arms, independent per-axis interval selection, directional limit markers, exact
//! temporal and physical-unit arithmetic, and window/break-safe clipping.

#![expect(
    clippy::cast_precision_loss,
    reason = "validated row/category counts and temporal ratios are projected to bounded plotting coordinates"
)]

use std::collections::HashMap;

use crate::alpha::{
    marks::{line_style, point_ink, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::builder::PlotDescription;
use crate::coordinates::time::{PreparedTemporalAxis, TemporalKind};
use crate::coordinates::{AxisRef, AxisValue, DataCoordinate, DataPosition};
use crate::data::category::{CategoryKey, RawCategory};
use crate::data::{
    AxisValues, BooleanBinding, DurationUnit, GroupKey, PlotData, QuantityValues, RangeErrors,
};
use crate::decorations::legend::source::{LineRole, PointRole};
use crate::decorations::legend::GuideSourceKey;
use crate::elements::picking::ConnectionMembers;
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::elements::{ElementRole, ElementSide};
use crate::input::PlotInput;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::plots::position::{Anchor, Moves};
use crate::render::backend::{with_clip, Backend, LineStyle, Point2D, PointStyle};
use crate::spec::{ErrorbarArmOrder, ErrorbarCaps, ErrorbarCenter, GapPolicy, PlotMeasureContext};
use crate::theme::{AccentColors, CategoryColors};
use crate::units::{Converter, Equivalency, Unit};
use crate::{Color, Error, Result};

const NANOS_PER_DAY: i128 = DurationUnit::Day.nanoseconds();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArmLimits {
    TwoSided,
    LowerOnly,
    UpperOnly,
    Both,
}

impl ArmLimits {
    const fn from_flags(lower_only: bool, upper_only: bool) -> Self {
        match (lower_only, upper_only) {
            (false, false) => Self::TwoSided,
            (true, false) => Self::LowerOnly,
            (false, true) => Self::UpperOnly,
            (true, true) => Self::Both,
        }
    }

    const fn lower_active(self) -> bool {
        matches!(self, Self::TwoSided | Self::UpperOnly | Self::Both)
    }

    const fn upper_active(self) -> bool {
        matches!(self, Self::TwoSided | Self::LowerOnly | Self::Both)
    }
}

#[derive(Debug, Clone, Copy)]
struct ResolvedArm {
    /// Display-space coordinate of the original source-lower bound (`center - minus` or `lower`).
    lower: f64,
    /// Display-space coordinate of the original source-upper bound (`center + plus` or `upper`).
    upper: f64,
    /// Whether the display unit conversion reverses source order (e.g. `s -> Hz`).
    decreasing: bool,
    limits: ArmLimits,
    selected: bool,
}

#[derive(Debug, Clone)]
struct ErrorbarRecord {
    row: usize,
    row_id: Option<usize>,
    group_key: Option<GroupKey>,
    break_before: bool,
    center: Anchor,
    x_arm: Option<ResolvedArm>,
    y_arm: Option<ResolvedArm>,
    data_pos: Option<DataPosition>,
    point_alpha: ObservationAlpha,
    line_alpha: ObservationAlpha,
}

#[derive(Debug)]
struct ErrorbarGroup {
    label: Option<String>,
    group_key: Option<GroupKey>,
    records: Vec<ErrorbarRecord>,
}

#[derive(Debug)]
pub(crate) struct PreparedErrorbar {
    groups: Vec<ErrorbarGroup>,
    center_mode: ErrorbarCenter,
    caps: ErrorbarCaps,
    arm_order: ErrorbarArmOrder,
    arm_color: Option<Color>,
    arm_width: Option<f64>,
    arm_pattern: Option<crate::style::LinePattern>,
    cap_width: Option<f64>,
    pub(crate) ranges: [(f64, f64); 2],
}

pub(crate) type PreparedErrorbarResult = (
    PreparedErrorbar,
    [(f64, f64); 2],
    [Option<Vec<String>>; 2],
    Vec<CategoryKey>,
);

enum ResolvedAxisCoord {
    Numeric {
        source: Vec<Option<f64>>,
        display: Vec<Option<f64>>,
        source_unit: Option<Unit>,
        converter: Option<Converter>,
        equivalency: Option<Equivalency>,
    },
    Temporal {
        kind: TemporalKind,
        exact: Vec<Option<i128>>,
        display: Vec<Option<f64>>,
        frame: PreparedTemporalAxis,
    },
    Categorical {
        levels: Vec<String>,
        display: Vec<Option<f64>>,
    },
}

impl ResolvedAxisCoord {
    fn display_at(&self, row: usize) -> Option<f64> {
        match self {
            Self::Numeric { display, .. }
            | Self::Temporal { display, .. }
            | Self::Categorical { display, .. } => display[row],
        }
    }

    fn categories(&self) -> Option<Vec<String>> {
        match self {
            Self::Categorical { levels, .. } => Some(levels.clone()),
            _ => None,
        }
    }
}

fn axis_label(side: usize) -> &'static str {
    if side == 0 {
        "x"
    } else {
        "y"
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "resolves numeric, categorical, and temporal coordinates for one Errorbar axis in a single pass"
)]
fn resolve_axis_coords(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    values: &AxisValues,
    side: usize,
    allow_gaps: bool,
) -> Result<ResolvedAxisCoord> {
    let count = data.height();
    let label = axis_label(side);
    let physical = chart.payload.axis_order.pair([0, 1])[side];
    match values {
        AxisValues::Numeric(col) => {
            let source_unit = col
                .get_unit()
                .cloned()
                .or_else(|| chart.source_unit(physical).cloned());
            let converter = chart.estimate_converter(side)?;
            let equivalency = chart.axis_equivalency(physical);
            let mut source = Vec::new();
            let mut display = Vec::new();
            crate::data::source::reserve_source(&mut source, count)?;
            crate::data::source::reserve_source(&mut display, count)?;
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                match col.get(parent_slot).flatten() {
                    Some(v) if v.is_finite() => {
                        let disp = converter.as_ref().map_or(Ok(v), |conv| conv.convert(v))?;
                        if !disp.is_finite() {
                            return Err(Error::Data(
                                format!(
                                    "errorbar: {label} coordinate converts to non-finite value at source row {}",
                                    data.source_row(row)
                                )
                                .into(),
                            ));
                        }
                        source.push(Some(v));
                        display.push(Some(disp));
                    }
                    Some(v) => {
                        return Err(Error::Data(
                            format!(
                                "errorbar: {label} coordinate must be finite, got {v} at source row {}",
                                data.source_row(row)
                            )
                            .into(),
                        ));
                    }
                    None if allow_gaps => {
                        source.push(None);
                        display.push(None);
                    }
                    None => {
                        return Err(Error::Data(
                            format!(
                                "errorbar: {label} coordinate is null at source row {}",
                                data.source_row(row)
                            )
                            .into(),
                        ));
                    }
                }
            }
            Ok(ResolvedAxisCoord::Numeric {
                source,
                display,
                source_unit,
                converter,
                equivalency,
            })
        }
        AxisValues::Date(dv) => {
            let frame = data
                .temporal_axis(side)
                .cloned()
                .or_else(|| chart.prepared_temporal_axis(side).ok().flatten())
                .ok_or_else(|| {
                    Error::Data(format!("errorbar: missing temporal {label} axis frame").into())
                })?;
            let mut exact = Vec::new();
            let mut display = Vec::new();
            crate::data::source::reserve_source(&mut exact, count)?;
            crate::data::source::reserve_source(&mut display, count)?;
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                match dv.get(parent_slot).flatten() {
                    Some(d) => {
                        let ex = i128::from(d.days_since_epoch());
                        let disp = frame.to_display(ex)?;
                        exact.push(Some(ex));
                        display.push(Some(disp));
                    }
                    None if allow_gaps => {
                        exact.push(None);
                        display.push(None);
                    }
                    None => {
                        return Err(Error::Data(
                            format!(
                                "errorbar: {label} date is null at source row {}",
                                data.source_row(row)
                            )
                            .into(),
                        ));
                    }
                }
            }
            Ok(ResolvedAxisCoord::Temporal {
                kind: TemporalKind::Date,
                exact,
                display,
                frame,
            })
        }
        AxisValues::Instant(tv) => {
            let frame = data
                .temporal_axis(side)
                .cloned()
                .or_else(|| chart.prepared_temporal_axis(side).ok().flatten())
                .ok_or_else(|| {
                    Error::Data(format!("errorbar: missing temporal {label} axis frame").into())
                })?;
            let mut exact = Vec::new();
            let mut display = Vec::new();
            crate::data::source::reserve_source(&mut exact, count)?;
            crate::data::source::reserve_source(&mut display, count)?;
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                match tv.get(parent_slot).flatten() {
                    Some(t) => {
                        let ex = t.unix_ns();
                        let disp = frame.to_display(ex)?;
                        exact.push(Some(ex));
                        display.push(Some(disp));
                    }
                    None if allow_gaps => {
                        exact.push(None);
                        display.push(None);
                    }
                    None => {
                        return Err(Error::Data(
                            format!(
                                "errorbar: {label} timestamp is null at source row {}",
                                data.source_row(row)
                            )
                            .into(),
                        ));
                    }
                }
            }
            Ok(ResolvedAxisCoord::Temporal {
                kind: TemporalKind::Instant,
                exact,
                display,
                frame,
            })
        }
        AxisValues::Duration(duv) => {
            let frame = data
                .temporal_axis(side)
                .cloned()
                .or_else(|| chart.prepared_temporal_axis(side).ok().flatten())
                .ok_or_else(|| {
                    Error::Data(format!("errorbar: missing temporal {label} axis frame").into())
                })?;
            let mut exact = Vec::new();
            let mut display = Vec::new();
            crate::data::source::reserve_source(&mut exact, count)?;
            crate::data::source::reserve_source(&mut display, count)?;
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                match duv.get(parent_slot).flatten() {
                    Some(d) => {
                        let ex = d.nanoseconds();
                        let disp = frame.to_display(ex)?;
                        exact.push(Some(ex));
                        display.push(Some(disp));
                    }
                    None if allow_gaps => {
                        exact.push(None);
                        display.push(None);
                    }
                    None => {
                        return Err(Error::Data(
                            format!(
                                "errorbar: {label} duration is null at source row {}",
                                data.source_row(row)
                            )
                            .into(),
                        ));
                    }
                }
            }
            Ok(ResolvedAxisCoord::Temporal {
                kind: TemporalKind::Duration,
                exact,
                display,
                frame,
            })
        }
        AxisValues::Category(cat) => {
            let mut levels = Vec::new();
            let mut index_map = HashMap::<String, usize>::new();
            let mut display = Vec::new();
            crate::data::source::reserve_source(&mut display, count)?;
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let Some(raw) = cat.get(parent_slot).flatten() else {
                    return Err(Error::Data(
                        format!(
                            "errorbar: {label} category is null at source row {}",
                            data.source_row(row)
                        )
                        .into(),
                    ));
                };
                let normalized = crate::data::source::normalize_source_string(raw)?;
                let idx = if let Some(&existing) = index_map.get(&normalized) {
                    existing
                } else {
                    let next = levels.len();
                    index_map.insert(normalized.clone(), next);
                    levels.push(normalized);
                    next
                };
                display.push(Some(idx as f64 + 0.5));
            }
            Ok(ResolvedAxisCoord::Categorical { levels, display })
        }
        AxisValues::Keys(keys) => {
            let mut levels = Vec::new();
            let mut index_map = HashMap::<String, usize>::new();
            let mut display = Vec::new();
            crate::data::source::reserve_source(&mut display, count)?;
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let Some(raw) = keys.get(parent_slot).flatten() else {
                    return Err(Error::Data(
                        format!(
                            "errorbar: {label} key is null at source row {}",
                            data.source_row(row)
                        )
                        .into(),
                    ));
                };
                let label_text = format!("{raw:?}");
                let idx = if let Some(&existing) = index_map.get(&label_text) {
                    existing
                } else {
                    let next = levels.len();
                    index_map.insert(label_text.clone(), next);
                    levels.push(label_text);
                    next
                };
                display.push(Some(idx as f64 + 0.5));
            }
            Ok(ResolvedAxisCoord::Categorical { levels, display })
        }
    }
}

fn resolve_boolean_flag(
    binding: Option<&BooleanBinding>,
    parent_len: usize,
    parent_slot: usize,
    axis_name: &str,
    field: &str,
) -> Result<bool> {
    let Some(binding) = binding else {
        return Ok(false);
    };
    match binding {
        BooleanBinding::Fixed(v) => Ok(*v),
        BooleanBinding::Values(col) => {
            if col.len() != parent_len {
                return Err(Error::Data(
                    format!(
                        "errorbar: {axis_name}_{field} has length {}, expected {parent_len} observations",
                        col.len()
                    )
                    .into(),
                ));
            }
            col.get(parent_slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("errorbar: {axis_name}_{field} is null at slot {parent_slot}").into(),
                )
            })
        }
        BooleanBinding::Matrix(_) | BooleanBinding::Keyed(_) => Err(Error::Data(
            format!("errorbar: {axis_name}_{field} requires a Boolean scalar or observation-aligned column").into(),
        )),
    }
}

fn validate_boolean_binding_complete(
    binding: Option<&BooleanBinding>,
    parent_len: usize,
    axis_name: &str,
    field: &str,
) -> Result<()> {
    let Some(binding) = binding else {
        return Ok(());
    };
    match binding {
        BooleanBinding::Fixed(_) => Ok(()),
        BooleanBinding::Values(col) => {
            if col.len() != parent_len {
                return Err(Error::Data(
                    format!(
                        "errorbar: {axis_name}_{field} has length {}, expected {parent_len} observations",
                        col.len()
                    )
                    .into(),
                ));
            }
            if col.has_nulls() {
                for slot in 0..parent_len {
                    crate::operation::check()?;
                    if col.get(slot).flatten().is_none() {
                        return Err(Error::Data(
                            format!("errorbar: {axis_name}_{field} is null at slot {slot}").into(),
                        ));
                    }
                }
            }
            Ok(())
        }
        BooleanBinding::Matrix(_) | BooleanBinding::Keyed(_) => Err(Error::Data(
            format!("errorbar: {axis_name}_{field} requires a Boolean scalar or observation-aligned column").into(),
        )),
    }
}

fn extract_numeric_quantity(
    quantity: &QuantityValues,
    parent_len: usize,
    parent_slot: usize,
    axis_name: &str,
    role_name: &str,
    explicit_unit: Option<&Unit>,
    scalar_reference_unit: Option<&Unit>,
) -> Result<(Option<f64>, Option<Unit>)> {
    match quantity {
        QuantityValues::Scalar(AxisValue::Numeric(v)) => {
            if !v.is_finite() {
                return Err(Error::Data(
                    format!("errorbar: {axis_name} {role_name} must be finite, got {v}").into(),
                ));
            }
            Ok((Some(*v), explicit_unit.or(scalar_reference_unit).cloned()))
        }
        QuantityValues::Scalar(other) => Err(Error::Data(
            format!(
                "errorbar: {axis_name} {role_name} requires numeric values on a numeric axis, got {}",
                other.type_name()
            )
            .into(),
        )),
        QuantityValues::Vector(AxisValues::Numeric(col)) => {
            if col.len() != parent_len {
                return Err(Error::Data(
                    format!(
                        "errorbar: {axis_name} {role_name} has length {}, expected {parent_len} observations (only scalar magnitudes broadcast)",
                        col.len()
                    )
                    .into(),
                ));
            }
            let unit = col.get_unit().cloned().or_else(|| explicit_unit.cloned());
            match col.get(parent_slot).flatten() {
                Some(v) if v.is_finite() => Ok((Some(v), unit)),
                Some(v) => Err(Error::Data(
                    format!(
                        "errorbar: {axis_name} {role_name} must be finite, got {v} at slot {parent_slot}"
                    )
                    .into(),
                )),
                None => Ok((None, unit)),
            }
        }
        QuantityValues::Vector(other) => Err(Error::Data(
            format!(
                "errorbar: {axis_name} {role_name} requires numeric values on a numeric axis, got {:?}",
                other.name()
            )
            .into(),
        )),
        QuantityValues::Matrix(_) | QuantityValues::Keyed(_) => Err(Error::Data(
            format!(
                "errorbar: {axis_name} {role_name} requires a scalar or observation-aligned column"
            )
            .into(),
        )),
    }
}

fn convert_numeric_offset_to_source(
    raw: f64,
    err_unit: Option<&Unit>,
    source_unit: Option<&Unit>,
    equivalency: Option<Equivalency>,
    axis_name: &str,
    role_name: &str,
    slot: usize,
) -> Result<f64> {
    if !raw.is_finite() || raw < 0.0 {
        return Err(Error::Data(
            format!(
                "errorbar: {axis_name} {role_name} offset must be finite and nonnegative, got {raw} at slot {slot}"
            )
            .into(),
        ));
    }
    match (err_unit, source_unit) {
        (None, _) => Ok(raw),
        (Some(from), None) => Err(Error::Data(
            format!(
                "errorbar: {axis_name} {role_name} declares unit {:?}, but the {axis_name} axis has no declared unit",
                from.expression()
            )
            .into(),
        )),
        (Some(from), Some(to)) => {
            // An error offset is a difference quantity, never an absolute point (e.g. Δ°C vs °C).
            if from.may_be_temperature_point() {
                return Err(Error::Data(
                    format!(
                        "errorbar: {axis_name} {role_name} offset uses temperature point unit {:?}; declare a temperature difference unit such as Δ°C, Δ°F, or ΔK",
                        from.expression()
                    )
                    .into(),
                ));
            }
            let target_diff = to.difference()?;
            let conv = from.converter_in(&target_diff, equivalency)?;
            let converted = conv.convert(raw)?;
            if !converted.is_finite() || converted < 0.0 {
                return Err(Error::Data(
                    format!(
                        "errorbar: {axis_name} {role_name} offset converted to invalid magnitude {converted} at slot {slot}"
                    )
                    .into(),
                ));
            }
            Ok(converted)
        }
    }
}

fn convert_numeric_endpoint_to_source(
    raw: f64,
    err_unit: Option<&Unit>,
    source_unit: Option<&Unit>,
    equivalency: Option<Equivalency>,
    axis_name: &str,
    role_name: &str,
    slot: usize,
) -> Result<f64> {
    if !raw.is_finite() {
        return Err(Error::Data(
            format!(
                "errorbar: {axis_name} {role_name} endpoint must be finite, got {raw} at slot {slot}"
            )
            .into(),
        ));
    }
    match (err_unit, source_unit) {
        (None, _) => Ok(raw),
        (Some(from), None) => Err(Error::Data(
            format!(
                "errorbar: {axis_name} {role_name} endpoint declares unit {:?}, but the {axis_name} axis has no declared unit",
                from.expression()
            )
            .into(),
        )),
        (Some(from), Some(to)) => {
            if from.same_representation(to) {
                Ok(raw)
            } else {
                let conv = from.converter_in(to, equivalency)?;
                let converted = conv.convert(raw)?;
                if !converted.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "errorbar: {axis_name} {role_name} endpoint converted to non-finite value at slot {slot}"
                        )
                        .into(),
                    ));
                }
                Ok(converted)
            }
        }
    }
}

fn extract_duration_offset(
    quantity: &QuantityValues,
    parent_len: usize,
    parent_slot: usize,
    axis_name: &str,
    role_name: &str,
) -> Result<Option<i128>> {
    let nanos = match quantity {
        QuantityValues::Scalar(AxisValue::Duration(d)) => Some(d.nanoseconds()),
        QuantityValues::Scalar(other) => {
            return Err(Error::Data(
                format!(
                    "errorbar: temporal {axis_name} {role_name} offset requires a Duration, got {}",
                    other.type_name()
                )
                .into(),
            ))
        }
        QuantityValues::Vector(AxisValues::Duration(col)) => {
            if col.len() != parent_len {
                return Err(Error::Data(
                    format!(
                        "errorbar: {axis_name} {role_name} has length {}, expected {parent_len} observations (only scalar magnitudes broadcast)",
                        col.len()
                    )
                    .into(),
                ));
            }
            col.get(parent_slot)
                .flatten()
                .map(crate::data::Duration::nanoseconds)
        }
        QuantityValues::Vector(_) => {
            return Err(Error::Data(
                format!(
                    "errorbar: temporal {axis_name} {role_name} offset requires DurationValues"
                )
                .into(),
            ))
        }
        QuantityValues::Matrix(_) | QuantityValues::Keyed(_) => {
            return Err(Error::Data(
                format!(
                    "errorbar: {axis_name} {role_name} requires a scalar Duration or aligned DurationValues"
                )
                .into(),
            ))
        }
    };
    if let Some(ns) = nanos {
        if ns < 0 {
            return Err(Error::Data(
                format!(
                    "errorbar: temporal {axis_name} {role_name} offset duration must be nonnegative, got {ns} ns at slot {parent_slot}"
                )
                .into(),
            ));
        }
    }
    Ok(nanos)
}

fn extract_temporal_endpoint(
    quantity: &QuantityValues,
    kind: TemporalKind,
    parent_len: usize,
    parent_slot: usize,
    axis_name: &str,
    role_name: &str,
) -> Result<Option<i128>> {
    match (kind, quantity) {
        (TemporalKind::Date, QuantityValues::Scalar(AxisValue::Date(d))) => {
            Ok(Some(i128::from(d.days_since_epoch())))
        }
        (TemporalKind::Instant, QuantityValues::Scalar(AxisValue::Instant(t))) => {
            Ok(Some(t.unix_ns()))
        }
        (TemporalKind::Duration, QuantityValues::Scalar(AxisValue::Duration(d))) => {
            Ok(Some(d.nanoseconds()))
        }
        (TemporalKind::Date, QuantityValues::Vector(AxisValues::Date(col))) => {
            if col.len() != parent_len {
                return Err(Error::Data(
                    format!(
                        "errorbar: {axis_name} {role_name} has length {}, expected {parent_len} observations",
                        col.len()
                    )
                    .into(),
                ));
            }
            Ok(col
                .get(parent_slot)
                .flatten()
                .map(|d| i128::from(d.days_since_epoch())))
        }
        (TemporalKind::Instant, QuantityValues::Vector(AxisValues::Instant(col))) => {
            if col.len() != parent_len {
                return Err(Error::Data(
                    format!(
                        "errorbar: {axis_name} {role_name} has length {}, expected {parent_len} observations",
                        col.len()
                    )
                    .into(),
                ));
            }
            Ok(col
                .get(parent_slot)
                .flatten()
                .map(crate::data::Timestamp::unix_ns))
        }
        (TemporalKind::Duration, QuantityValues::Vector(AxisValues::Duration(col))) => {
            if col.len() != parent_len {
                return Err(Error::Data(
                    format!(
                        "errorbar: {axis_name} {role_name} has length {}, expected {parent_len} observations",
                        col.len()
                    )
                    .into(),
                ));
            }
            Ok(col
                .get(parent_slot)
                .flatten()
                .map(crate::data::Duration::nanoseconds))
        }
        _ => Err(Error::Data(
            format!(
                "errorbar: {axis_name} {role_name} endpoint must match the {} axis type",
                kind.label()
            )
            .into(),
        )),
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "computes source endpoints from nonnegative offsets and rejects nonzero collapse or overflow"
)]
fn compute_numeric_offset_endpoints(
    center_src: f64,
    minus_raw: f64,
    minus_src: f64,
    plus_raw: f64,
    plus_src: f64,
    axis_name: &str,
    minus_role: &str,
    plus_role: &str,
    slot: usize,
) -> Result<(f64, f64)> {
    let lo_src = center_src - minus_src;
    let hi_src = center_src + plus_src;
    if !lo_src.is_finite() {
        return Err(Error::Data(
            format!(
                "errorbar: {axis_name} {minus_role} offset overflowed finite range at slot {slot}"
            )
            .into(),
        ));
    }
    if !hi_src.is_finite() {
        return Err(Error::Data(
            format!(
                "errorbar: {axis_name} {plus_role} offset overflowed finite range at slot {slot}"
            )
            .into(),
        ));
    }
    if minus_raw > 0.0 && (minus_src <= 0.0 || lo_src >= center_src) {
        return Err(Error::Data(
            format!(
                "errorbar: {axis_name} nonzero {minus_role} offset ({minus_raw}) collapses to center {center_src} at slot {slot}"
            )
            .into(),
        ));
    }
    if plus_raw > 0.0 && (plus_src <= 0.0 || hi_src <= center_src) {
        return Err(Error::Data(
            format!(
                "errorbar: {axis_name} nonzero {plus_role} offset ({plus_raw}) collapses to center {center_src} at slot {slot}"
            )
            .into(),
        ));
    }
    Ok((lo_src, hi_src))
}

#[allow(
    clippy::too_many_arguments,
    reason = "converts source-lower and source-upper endpoints without swapping source identity and rejects display collapse"
)]
fn convert_arm_endpoints_to_display(
    center_src: f64,
    lo_src: f64,
    hi_src: f64,
    center_disp: f64,
    converter: Option<&Converter>,
    lower_active: bool,
    upper_active: bool,
    axis_name: &str,
    slot: usize,
) -> Result<(f64, f64, bool)> {
    let Some(conv) = converter else {
        return Ok((lo_src, hi_src, false));
    };
    let decreasing = conv.is_decreasing();
    let lo_disp = if lower_active {
        let v = conv.convert(lo_src)?;
        if !v.is_finite() {
            return Err(Error::Data(
                format!(
                    "errorbar: {axis_name} lower endpoint became non-finite after unit conversion at slot {slot}"
                )
                .into(),
            ));
        }
        let collapsed = lo_src < center_src
            && if decreasing {
                v <= center_disp
            } else {
                v >= center_disp
            };
        if collapsed {
            return Err(Error::Data(
                format!(
                    "errorbar: {axis_name} nonzero lower error arm collapsed to center after unit conversion at slot {slot}"
                )
                .into(),
            ));
        }
        v
    } else {
        center_disp
    };
    let hi_disp = if upper_active {
        let v = conv.convert(hi_src)?;
        if !v.is_finite() {
            return Err(Error::Data(
                format!(
                    "errorbar: {axis_name} upper endpoint became non-finite after unit conversion at slot {slot}"
                )
                .into(),
            ));
        }
        let collapsed = hi_src > center_src
            && if decreasing {
                v >= center_disp
            } else {
                v <= center_disp
            };
        if collapsed {
            return Err(Error::Data(
                format!(
                    "errorbar: {axis_name} nonzero upper error arm collapsed to center after unit conversion at slot {slot}"
                )
                .into(),
            ));
        }
        v
    } else {
        center_disp
    };
    Ok((lo_disp, hi_disp, decreasing))
}

#[allow(
    clippy::too_many_lines,
    reason = "validates all parent-row error operands, units, and temporal arithmetic prior to interval selection"
)]
fn validate_all_parent_errors(
    parent_len: usize,
    axis_values: &AxisValues,
    range: &RangeErrors,
    side: usize,
    source_unit: Option<&Unit>,
    converter: Option<&Converter>,
    equivalency: Option<Equivalency>,
) -> Result<()> {
    let axis_name = axis_label(side);
    validate_boolean_binding_complete(range.get_lower_only(), parent_len, axis_name, "lower_only")?;
    validate_boolean_binding_complete(range.get_upper_only(), parent_len, axis_name, "upper_only")?;
    let explicit_unit = range.get_unit();
    let scalar_ref_unit = range.get_reference_unit();

    match axis_values {
        AxisValues::Category(_) | AxisValues::Keys(_) => Err(Error::Data(
            format!("errorbar: cannot attach {axis_name} error arms to a categorical axis").into(),
        )),
        AxisValues::Numeric(center_col) => {
            for slot in 0..parent_len {
                crate::operation::check()?;
                let center_opt = center_col.get(slot).flatten();
                let lower_only = resolve_boolean_flag(
                    range.get_lower_only(),
                    parent_len,
                    slot,
                    axis_name,
                    "lower_only",
                )?;
                let upper_only = resolve_boolean_flag(
                    range.get_upper_only(),
                    parent_len,
                    slot,
                    axis_name,
                    "upper_only",
                )?;
                let lower_active = !lower_only || upper_only;
                let upper_active = !upper_only || lower_only;
                if let Some(sym) = range.get_symmetric() {
                    let (v, u) = extract_numeric_quantity(
                        sym,
                        parent_len,
                        slot,
                        axis_name,
                        "symmetric",
                        explicit_unit,
                        scalar_ref_unit,
                    )?;
                    if let Some(v) = v {
                        let d = convert_numeric_offset_to_source(
                            v,
                            u.as_ref(),
                            source_unit,
                            equivalency,
                            axis_name,
                            "symmetric",
                            slot,
                        )?;
                        if let Some(c) = center_opt.filter(|c| c.is_finite()) {
                            let (lo_src, hi_src) = compute_numeric_offset_endpoints(
                                c,
                                v,
                                d,
                                v,
                                d,
                                axis_name,
                                "symmetric",
                                "symmetric",
                                slot,
                            )?;
                            if let Some(conv) = converter {
                                let center_disp = conv.convert(c)?;
                                let _ = convert_arm_endpoints_to_display(
                                    c,
                                    lo_src,
                                    hi_src,
                                    center_disp,
                                    Some(conv),
                                    lower_active,
                                    upper_active,
                                    axis_name,
                                    slot,
                                )?;
                            }
                        }
                    }
                } else if let Some((minus, plus)) = range.get_offsets() {
                    let (m, mu) = extract_numeric_quantity(
                        minus,
                        parent_len,
                        slot,
                        axis_name,
                        "minus",
                        explicit_unit,
                        scalar_ref_unit,
                    )?;
                    let (p, pu) = extract_numeric_quantity(
                        plus,
                        parent_len,
                        slot,
                        axis_name,
                        "plus",
                        explicit_unit,
                        scalar_ref_unit,
                    )?;
                    let dm = m
                        .map(|m| {
                            convert_numeric_offset_to_source(
                                m,
                                mu.as_ref(),
                                source_unit,
                                equivalency,
                                axis_name,
                                "minus",
                                slot,
                            )
                        })
                        .transpose()?;
                    let dp = p
                        .map(|p| {
                            convert_numeric_offset_to_source(
                                p,
                                pu.as_ref(),
                                source_unit,
                                equivalency,
                                axis_name,
                                "plus",
                                slot,
                            )
                        })
                        .transpose()?;
                    if let (Some(c), Some(m_raw), Some(dm), Some(p_raw), Some(dp)) =
                        (center_opt.filter(|c| c.is_finite()), m, dm, p, dp)
                    {
                        let (lo_src, hi_src) = compute_numeric_offset_endpoints(
                            c, m_raw, dm, p_raw, dp, axis_name, "minus", "plus", slot,
                        )?;
                        if let Some(conv) = converter {
                            let center_disp = conv.convert(c)?;
                            let _ = convert_arm_endpoints_to_display(
                                c,
                                lo_src,
                                hi_src,
                                center_disp,
                                Some(conv),
                                lower_active,
                                upper_active,
                                axis_name,
                                slot,
                            )?;
                        }
                    }
                } else if let Some((lower, upper)) = range.get_endpoints() {
                    let (lo, lou) = extract_numeric_quantity(
                        lower,
                        parent_len,
                        slot,
                        axis_name,
                        "lower",
                        explicit_unit,
                        scalar_ref_unit,
                    )?;
                    let (hi, hiu) = extract_numeric_quantity(
                        upper,
                        parent_len,
                        slot,
                        axis_name,
                        "upper",
                        explicit_unit,
                        scalar_ref_unit,
                    )?;
                    match (lo, hi) {
                        (Some(lo), Some(hi)) => {
                            let lo_s = convert_numeric_endpoint_to_source(
                                lo,
                                lou.as_ref(),
                                source_unit,
                                equivalency,
                                axis_name,
                                "lower",
                                slot,
                            )?;
                            let hi_s = convert_numeric_endpoint_to_source(
                                hi,
                                hiu.as_ref(),
                                source_unit,
                                equivalency,
                                axis_name,
                                "upper",
                                slot,
                            )?;
                            if lo_s > hi_s {
                                return Err(Error::Data(
                                    format!(
                                        "errorbar: {axis_name} lower endpoint ({lo_s}) exceeds upper endpoint ({hi_s}) at slot {slot}"
                                    )
                                    .into(),
                                ));
                            }
                            if lou == hiu && lo < hi && lo_s >= hi_s {
                                return Err(Error::Data(
                                    format!(
                                        "errorbar: {axis_name} distinct endpoints [{lo}, {hi}] collapsed after unit conversion at slot {slot}"
                                    )
                                    .into(),
                                ));
                            }
                            if let Some(c) = center_opt.filter(|c| c.is_finite()) {
                                if lo_s > c || hi_s < c {
                                    return Err(Error::Data(
                                        format!(
                                            "errorbar: {axis_name} endpoints [{lo_s}, {hi_s}] must enclose center {c} at slot {slot}"
                                        )
                                        .into(),
                                    ));
                                }
                                if let Some(conv) = converter {
                                    let center_disp = conv.convert(c)?;
                                    let _ = convert_arm_endpoints_to_display(
                                        c,
                                        lo_s,
                                        hi_s,
                                        center_disp,
                                        Some(conv),
                                        lower_active,
                                        upper_active,
                                        axis_name,
                                        slot,
                                    )?;
                                }
                            }
                        }
                        (None, None) => {}
                        _ => {
                            return Err(Error::Data(
                                format!(
                                    "errorbar: {axis_name} lower and upper endpoints must both be present or both null at slot {slot}"
                                )
                                .into(),
                            ));
                        }
                    }
                }
            }
            Ok(())
        }
        AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_) => {
            let kind = axis_values
                .temporal_kind()
                .expect("temporal AxisValues has temporal_kind");
            for slot in 0..parent_len {
                crate::operation::check()?;
                let center_exact = temporal_exact_at(axis_values, slot);
                if let Some(sym) = range.get_symmetric() {
                    let _ = extract_duration_offset(sym, parent_len, slot, axis_name, "symmetric")?;
                } else if let Some((minus, plus)) = range.get_offsets() {
                    let _ = extract_duration_offset(minus, parent_len, slot, axis_name, "minus")?;
                    let _ = extract_duration_offset(plus, parent_len, slot, axis_name, "plus")?;
                } else if let Some((lower, upper)) = range.get_endpoints() {
                    let lo = extract_temporal_endpoint(
                        lower, kind, parent_len, slot, axis_name, "lower",
                    )?;
                    let hi = extract_temporal_endpoint(
                        upper, kind, parent_len, slot, axis_name, "upper",
                    )?;
                    match (lo, hi) {
                        (Some(lo), Some(hi)) => {
                            if lo > hi {
                                return Err(Error::Data(
                                    format!(
                                        "errorbar: {axis_name} lower temporal endpoint exceeds upper endpoint at slot {slot}"
                                    )
                                    .into(),
                                ));
                            }
                            if let Some(c) = center_exact {
                                if lo > c || hi < c {
                                    return Err(Error::Data(
                                        format!(
                                            "errorbar: {axis_name} temporal endpoints must enclose center at slot {slot}"
                                        )
                                        .into(),
                                    ));
                                }
                            }
                        }
                        (None, None) => {}
                        _ => {
                            return Err(Error::Data(
                                format!(
                                    "errorbar: {axis_name} temporal lower and upper endpoints must both be present or both null at slot {slot}"
                                )
                                .into(),
                            ));
                        }
                    }
                }
            }
            Ok(())
        }
    }
}

fn temporal_exact_at(axis: &AxisValues, slot: usize) -> Option<i128> {
    match axis {
        AxisValues::Date(dv) => dv
            .get(slot)
            .flatten()
            .map(|d| i128::from(d.days_since_epoch())),
        AxisValues::Instant(tv) => tv.get(slot).flatten().map(crate::data::Timestamp::unix_ns),
        AxisValues::Duration(duv) => duv
            .get(slot)
            .flatten()
            .map(crate::data::Duration::nanoseconds),
        _ => None,
    }
}

/// Observe errorbar temporal endpoints into the shared `TemporalDomainCollector` during
/// registration so automatic temporal axis domains encompass error arms (respecting `full` vs
/// `drawn`).
pub(crate) fn observe_errorbar_temporal_domain(
    chart: &PlotDescription,
    side: usize,
    selected_rows: Option<&[usize]>,
    include_bounds: bool,
    collector: &mut crate::coordinates::time::TemporalDomainCollector,
    axis_name: &str,
) -> Result<bool> {
    let PlotInput::Errorbar { x, y, arms } = chart.input_ref() else {
        return Ok(false);
    };
    let axis_values = if side == 0 { x } else { y };
    let Some(kind) = axis_values.temporal_kind() else {
        return Ok(false);
    };
    collector.observe_kind(kind, axis_name)?;
    let _ = collector.observe_axis_values(axis_values, selected_rows, None, false, axis_name)?;
    if !include_bounds {
        return Ok(true);
    }
    let range = if side == 0 {
        arms.get_x()
    } else {
        arms.get_y()
    };
    let parent_len = chart.row_count();
    let plan = if range.is_some() {
        chart.arm_plan_for_axis(side)?
    } else {
        crate::builder::intervals::ArmPlan::default()
    };
    let include_centers =
        !plan.drawn_domain || chart.errorbar_spec().center != ErrorbarCenter::None;

    let slots: Vec<usize> = match selected_rows {
        Some(rows) => rows.to_vec(),
        None => (0..parent_len).collect(),
    };

    for &slot in &slots {
        crate::operation::check()?;
        let Some(center_ex) = temporal_exact_at(axis_values, slot) else {
            continue;
        };
        let zone = match axis_values {
            AxisValues::Instant(tv) => tv.get(slot).flatten().and_then(|t| t.zone()),
            _ => None,
        };
        if include_centers {
            collector.observe_exact(kind, center_ex, zone, axis_name)?;
        }
        let Some(range) = range else {
            continue;
        };
        let Some((lo_ex, hi_ex)) = compute_temporal_exact_bounds(
            kind,
            center_ex,
            range,
            parent_len,
            slot,
            axis_label(side),
        )?
        else {
            continue;
        };
        let drawn_arm = plan.shows(slot, center_ex as f64, (lo_ex as f64, hi_ex as f64));
        if !plan.drawn_domain || drawn_arm {
            let lo_only = resolve_boolean_flag(
                range.get_lower_only(),
                parent_len,
                slot,
                axis_label(side),
                "lower_only",
            )?;
            let hi_only = resolve_boolean_flag(
                range.get_upper_only(),
                parent_len,
                slot,
                axis_label(side),
                "upper_only",
            )?;
            if !lo_only || hi_only {
                collector.observe_exact(kind, lo_ex, zone, axis_name)?;
            }
            if !hi_only || lo_only {
                collector.observe_exact(kind, hi_ex, zone, axis_name)?;
            }
        }
    }
    Ok(true)
}

fn compute_temporal_exact_bounds(
    kind: TemporalKind,
    center_ex: i128,
    range: &RangeErrors,
    parent_len: usize,
    slot: usize,
    axis_name: &str,
) -> Result<Option<(i128, i128)>> {
    if let Some(sym) = range.get_symmetric() {
        let Some(ns) = extract_duration_offset(sym, parent_len, slot, axis_name, "symmetric")?
        else {
            return Ok(None);
        };
        let delta = match kind {
            TemporalKind::Date => ns / NANOS_PER_DAY + i128::from(ns % NANOS_PER_DAY != 0),
            TemporalKind::Instant | TemporalKind::Duration => ns,
        };
        let lo = center_ex.checked_sub(delta).ok_or_else(|| {
            Error::Data("errorbar: temporal lower bound overflowed integer range".into())
        })?;
        let hi = center_ex.checked_add(delta).ok_or_else(|| {
            Error::Data("errorbar: temporal upper bound overflowed integer range".into())
        })?;
        Ok(Some((lo, hi)))
    } else if let Some((minus, plus)) = range.get_offsets() {
        let m = extract_duration_offset(minus, parent_len, slot, axis_name, "minus")?;
        let p = extract_duration_offset(plus, parent_len, slot, axis_name, "plus")?;
        let (Some(m_ns), Some(p_ns)) = (m, p) else {
            return Ok(None);
        };
        let (dm, dp) = match kind {
            TemporalKind::Date => (
                m_ns / NANOS_PER_DAY + i128::from(m_ns % NANOS_PER_DAY != 0),
                p_ns / NANOS_PER_DAY + i128::from(p_ns % NANOS_PER_DAY != 0),
            ),
            TemporalKind::Instant | TemporalKind::Duration => (m_ns, p_ns),
        };
        let lo = center_ex.checked_sub(dm).ok_or_else(|| {
            Error::Data("errorbar: temporal lower bound overflowed integer range".into())
        })?;
        let hi = center_ex.checked_add(dp).ok_or_else(|| {
            Error::Data("errorbar: temporal upper bound overflowed integer range".into())
        })?;
        Ok(Some((lo, hi)))
    } else if let Some((lower, upper)) = range.get_endpoints() {
        let lo = extract_temporal_endpoint(lower, kind, parent_len, slot, axis_name, "lower")?;
        let hi = extract_temporal_endpoint(upper, kind, parent_len, slot, axis_name, "upper")?;
        match (lo, hi) {
            (Some(lo), Some(hi)) => Ok(Some((lo, hi))),
            (None, None) => Ok(None),
            _ => Err(Error::Data(
                format!("errorbar: {axis_name} temporal endpoints mismatch at slot {slot}").into(),
            )),
        }
    } else {
        Ok(None)
    }
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "computes one observation's error arm endpoints in source units before nonlinear scale validation"
)]
fn resolve_row_arm(
    coord: &ResolvedAxisCoord,
    range: &RangeErrors,
    parent_len: usize,
    local_row: usize,
    parent_slot: usize,
    side: usize,
    plan: &crate::builder::intervals::ArmPlan,
    scale: &crate::coordinates::AxisScale,
) -> Result<Option<ResolvedArm>> {
    let axis_name = axis_label(side);
    let explicit_unit = range.get_unit();
    let scalar_ref_unit = range.get_reference_unit();
    let lower_only = resolve_boolean_flag(
        range.get_lower_only(),
        parent_len,
        parent_slot,
        axis_name,
        "lower_only",
    )?;
    let upper_only = resolve_boolean_flag(
        range.get_upper_only(),
        parent_len,
        parent_slot,
        axis_name,
        "upper_only",
    )?;
    let limits = ArmLimits::from_flags(lower_only, upper_only);
    let lower_active = limits.lower_active();
    let upper_active = limits.upper_active();

    match coord {
        ResolvedAxisCoord::Categorical { .. } => Err(Error::Data(
            format!("errorbar: cannot attach {axis_name} error arms to a categorical axis").into(),
        )),
        ResolvedAxisCoord::Numeric {
            source,
            display,
            source_unit,
            converter,
            equivalency,
        } => {
            let (Some(center_src), Some(center_disp)) = (source[local_row], display[local_row])
            else {
                return Ok(None);
            };
            let (lo_src, hi_src) = if let Some(sym) = range.get_symmetric() {
                let (v, u) = extract_numeric_quantity(
                    sym,
                    parent_len,
                    parent_slot,
                    axis_name,
                    "symmetric",
                    explicit_unit,
                    scalar_ref_unit,
                )?;
                let Some(v) = v else { return Ok(None) };
                let d = convert_numeric_offset_to_source(
                    v,
                    u.as_ref(),
                    source_unit.as_ref(),
                    *equivalency,
                    axis_name,
                    "symmetric",
                    parent_slot,
                )?;
                compute_numeric_offset_endpoints(
                    center_src,
                    v,
                    d,
                    v,
                    d,
                    axis_name,
                    "symmetric",
                    "symmetric",
                    parent_slot,
                )?
            } else if let Some((minus, plus)) = range.get_offsets() {
                let (m, mu) = extract_numeric_quantity(
                    minus,
                    parent_len,
                    parent_slot,
                    axis_name,
                    "minus",
                    explicit_unit,
                    scalar_ref_unit,
                )?;
                let (p, pu) = extract_numeric_quantity(
                    plus,
                    parent_len,
                    parent_slot,
                    axis_name,
                    "plus",
                    explicit_unit,
                    scalar_ref_unit,
                )?;
                let (Some(m), Some(p)) = (m, p) else {
                    return Ok(None);
                };
                let dm = convert_numeric_offset_to_source(
                    m,
                    mu.as_ref(),
                    source_unit.as_ref(),
                    *equivalency,
                    axis_name,
                    "minus",
                    parent_slot,
                )?;
                let dp = convert_numeric_offset_to_source(
                    p,
                    pu.as_ref(),
                    source_unit.as_ref(),
                    *equivalency,
                    axis_name,
                    "plus",
                    parent_slot,
                )?;
                compute_numeric_offset_endpoints(
                    center_src,
                    m,
                    dm,
                    p,
                    dp,
                    axis_name,
                    "minus",
                    "plus",
                    parent_slot,
                )?
            } else if let Some((lower, upper)) = range.get_endpoints() {
                let (lo, lou) = extract_numeric_quantity(
                    lower,
                    parent_len,
                    parent_slot,
                    axis_name,
                    "lower",
                    explicit_unit,
                    scalar_ref_unit,
                )?;
                let (hi, hiu) = extract_numeric_quantity(
                    upper,
                    parent_len,
                    parent_slot,
                    axis_name,
                    "upper",
                    explicit_unit,
                    scalar_ref_unit,
                )?;
                let (Some(lo), Some(hi)) = (lo, hi) else {
                    return Ok(None);
                };
                let lo_s = convert_numeric_endpoint_to_source(
                    lo,
                    lou.as_ref(),
                    source_unit.as_ref(),
                    *equivalency,
                    axis_name,
                    "lower",
                    parent_slot,
                )?;
                let hi_s = convert_numeric_endpoint_to_source(
                    hi,
                    hiu.as_ref(),
                    source_unit.as_ref(),
                    *equivalency,
                    axis_name,
                    "upper",
                    parent_slot,
                )?;
                if lo_s > hi_s || lo_s > center_src || hi_s < center_src {
                    return Err(Error::Data(
                        format!(
                            "errorbar: {axis_name} endpoints [{lo_s}, {hi_s}] must enclose center {center_src} at slot {parent_slot}"
                        )
                        .into(),
                    ));
                }
                if lou == hiu && lo < hi && lo_s >= hi_s {
                    return Err(Error::Data(
                        format!(
                            "errorbar: {axis_name} distinct endpoints [{lo}, {hi}] collapsed after unit conversion at slot {parent_slot}"
                        )
                        .into(),
                    ));
                }
                (lo_s, hi_s)
            } else {
                return Ok(None);
            };

            let (lo_disp, hi_disp, decreasing) = convert_arm_endpoints_to_display(
                center_src,
                lo_src,
                hi_src,
                center_disp,
                converter.as_ref(),
                lower_active,
                upper_active,
                axis_name,
                parent_slot,
            )?;

            // Validate computed original endpoints against any nonlinear axis scale BEFORE projection.
            if scale.is_nonlinear() {
                if lower_active {
                    scale.forward(lo_disp).map_err(|_| {
                        Error::Data(
                            format!(
                                "errorbar: {axis_name} lower endpoint {lo_disp} is outside the configured nonlinear scale domain at slot {parent_slot}"
                            )
                            .into(),
                        )
                    })?;
                }
                if upper_active {
                    scale.forward(hi_disp).map_err(|_| {
                        Error::Data(
                            format!(
                                "errorbar: {axis_name} upper endpoint {hi_disp} is outside the configured nonlinear scale domain at slot {parent_slot}"
                            )
                            .into(),
                        )
                    })?;
                }
            }

            let (span_lo, span_hi) = match limits {
                ArmLimits::LowerOnly => (center_disp.min(hi_disp), center_disp.max(hi_disp)),
                ArmLimits::UpperOnly => (lo_disp.min(center_disp), lo_disp.max(center_disp)),
                ArmLimits::TwoSided | ArmLimits::Both => {
                    (lo_disp.min(hi_disp), lo_disp.max(hi_disp))
                }
            };
            let selected = plan.shows(parent_slot, center_disp, (span_lo, span_hi));
            Ok(Some(ResolvedArm {
                lower: lo_disp,
                upper: hi_disp,
                decreasing,
                limits,
                selected,
            }))
        }
        ResolvedAxisCoord::Temporal {
            kind,
            exact,
            display,
            frame,
        } => {
            let (Some(center_ex), Some(center_disp)) = (exact[local_row], display[local_row])
            else {
                return Ok(None);
            };
            let (lo_disp, hi_disp, lo_nonzero, hi_nonzero) = if let Some(sym) =
                range.get_symmetric()
            {
                let Some(ns) =
                    extract_duration_offset(sym, parent_len, parent_slot, axis_name, "symmetric")?
                else {
                    return Ok(None);
                };
                let (lo, hi) = temporal_offset_display(*kind, center_ex, ns, ns, frame)?;
                (lo, hi, ns > 0, ns > 0)
            } else if let Some((minus, plus)) = range.get_offsets() {
                let m =
                    extract_duration_offset(minus, parent_len, parent_slot, axis_name, "minus")?;
                let p = extract_duration_offset(plus, parent_len, parent_slot, axis_name, "plus")?;
                let (Some(m_ns), Some(p_ns)) = (m, p) else {
                    return Ok(None);
                };
                let (lo, hi) = temporal_offset_display(*kind, center_ex, m_ns, p_ns, frame)?;
                (lo, hi, m_ns > 0, p_ns > 0)
            } else if let Some((lower, upper)) = range.get_endpoints() {
                let lo = extract_temporal_endpoint(
                    lower,
                    *kind,
                    parent_len,
                    parent_slot,
                    axis_name,
                    "lower",
                )?;
                let hi = extract_temporal_endpoint(
                    upper,
                    *kind,
                    parent_len,
                    parent_slot,
                    axis_name,
                    "upper",
                )?;
                let (Some(lo_ex), Some(hi_ex)) = (lo, hi) else {
                    return Ok(None);
                };
                (
                    frame.to_display(lo_ex)?,
                    frame.to_display(hi_ex)?,
                    lo_ex < center_ex,
                    hi_ex > center_ex,
                )
            } else {
                return Ok(None);
            };
            if lower_active && lo_nonzero && lo_disp >= center_disp {
                return Err(Error::Data(
                    format!(
                        "errorbar: temporal {axis_name} nonzero lower error arm collapsed to center at slot {parent_slot}"
                    )
                    .into(),
                ));
            }
            if upper_active && hi_nonzero && hi_disp <= center_disp {
                return Err(Error::Data(
                    format!(
                        "errorbar: temporal {axis_name} nonzero upper error arm collapsed to center at slot {parent_slot}"
                    )
                    .into(),
                ));
            }
            let (span_lo, span_hi) = match limits {
                ArmLimits::LowerOnly => (center_disp.min(hi_disp), center_disp.max(hi_disp)),
                ArmLimits::UpperOnly => (lo_disp.min(center_disp), lo_disp.max(center_disp)),
                ArmLimits::TwoSided | ArmLimits::Both => {
                    (lo_disp.min(hi_disp), lo_disp.max(hi_disp))
                }
            };
            let selected = plan.shows(parent_slot, center_disp, (span_lo, span_hi));
            Ok(Some(ResolvedArm {
                lower: lo_disp,
                upper: hi_disp,
                decreasing: false,
                limits,
                selected,
            }))
        }
    }
}

fn temporal_offset_display(
    kind: TemporalKind,
    center_ex: i128,
    minus_ns: i128,
    plus_ns: i128,
    frame: &PreparedTemporalAxis,
) -> Result<(f64, f64)> {
    match kind {
        TemporalKind::Date => {
            if minus_ns % NANOS_PER_DAY == 0 && plus_ns % NANOS_PER_DAY == 0 {
                let lo = center_ex
                    .checked_sub(minus_ns / NANOS_PER_DAY)
                    .ok_or_else(|| {
                        Error::Data("errorbar: date lower bound overflowed integer range".into())
                    })?;
                let hi = center_ex
                    .checked_add(plus_ns / NANOS_PER_DAY)
                    .ok_or_else(|| {
                        Error::Data("errorbar: date upper bound overflowed integer range".into())
                    })?;
                Ok((frame.to_display(lo)?, frame.to_display(hi)?))
            } else {
                let c = frame.to_display(center_ex)?;
                let div = frame.divisor as f64;
                let dm = (minus_ns as f64 / NANOS_PER_DAY as f64) / div;
                let dp = (plus_ns as f64 / NANOS_PER_DAY as f64) / div;
                Ok((c - dm, c + dp))
            }
        }
        TemporalKind::Instant | TemporalKind::Duration => {
            let lo = center_ex.checked_sub(minus_ns).ok_or_else(|| {
                Error::Data("errorbar: temporal lower bound overflowed integer range".into())
            })?;
            let hi = center_ex.checked_add(plus_ns).ok_or_else(|| {
                Error::Data("errorbar: temporal upper bound overflowed integer range".into())
            })?;
            Ok((frame.to_display(lo)?, frame.to_display(hi)?))
        }
    }
}

fn exact_data_position(
    x_values: &AxisValues,
    y_values: &AxisValues,
    x_coord: &ResolvedAxisCoord,
    y_coord: &ResolvedAxisCoord,
    local_row: usize,
    parent_slot: usize,
    chart: &PlotDescription,
) -> Option<DataPosition> {
    let coord = |vals: &AxisValues,
                 resolved: &ResolvedAxisCoord,
                 side: usize|
     -> Option<DataCoordinate> {
        let physical = chart.payload.axis_order.pair([0, 1])[side];
        let target_unit = chart.payload.axes[physical].effective_unit().cloned();
        match (vals, resolved) {
            (AxisValues::Date(dv), _) => Some(DataCoordinate::date(dv.get(parent_slot).flatten()?)),
            (AxisValues::Instant(tv), _) => Some(DataCoordinate::instant(
                tv.get(parent_slot).flatten()?.clone(),
            )),
            (AxisValues::Duration(duv), _) => {
                Some(DataCoordinate::duration(duv.get(parent_slot).flatten()?))
            }
            (AxisValues::Category(cat), _) => Some(DataCoordinate::key(cat.key_at(parent_slot)?)),
            (AxisValues::Keys(keys), _) => Some(DataCoordinate::key(
                keys.get(parent_slot).flatten()?.clone(),
            )),
            (
                AxisValues::Numeric(_),
                ResolvedAxisCoord::Numeric {
                    display,
                    source_unit,
                    ..
                },
            ) => {
                let v = display[local_row]?;
                let unit = target_unit.or_else(|| source_unit.clone());
                DataCoordinate::numeric(crate::coordinates::NumericCoordinate(v, unit)).ok()
            }
            _ => None,
        }
    };
    Some(DataPosition::new(
        coord(x_values, x_coord, 0)?,
        coord(y_values, y_coord, 1)?,
    ))
}

impl PreparedErrorbar {
    #[expect(
        clippy::too_many_lines,
        reason = "resolves 2D coordinates, validates complete error arms before selection, applies position moves, and computes full vs drawn domains in one pass"
    )]
    pub(crate) fn new(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
    ) -> Result<PreparedErrorbarResult> {
        data.validate_row_source()?;
        let PlotInput::Errorbar { x, y, arms } = chart.input_ref() else {
            return Err(Error::Render("errorbar: mismatched plot input".into()));
        };
        if x.len() != y.len() {
            return Err(Error::Data(
                format!(
                    "errorbar: x has {} rows but y has {} rows",
                    x.len(),
                    y.len()
                )
                .into(),
            ));
        }
        if arms.get_x().is_none() && arms.get_y().is_none() {
            return Err(Error::Data(
                "errorbar: at least one of horizontal (x) or vertical (y) error arms is required"
                    .into(),
            ));
        }

        let parent_len = chart.row_count();
        let count = data.height();
        if count == 0 {
            return Err(Error::Data("errorbar: no rows".into()));
        }

        // Validate ALL parent error entries BEFORE applying interval selection or center=none!
        let x_phys = chart.payload.axis_order.pair([0, 1])[0];
        let y_phys = chart.payload.axis_order.pair([0, 1])[1];
        if let Some(x_range) = arms.get_x() {
            let x_src_u = x
                .as_numeric()
                .and_then(crate::NumericValues::get_unit)
                .or_else(|| chart.source_unit(x_phys));
            let x_conv = if x.as_numeric().is_some() {
                chart.estimate_converter(0)?
            } else {
                None
            };
            validate_all_parent_errors(
                parent_len,
                x,
                x_range,
                0,
                x_src_u,
                x_conv.as_ref(),
                chart.axis_equivalency(x_phys),
            )?;
        }
        if let Some(y_range) = arms.get_y() {
            let y_src_u = y
                .as_numeric()
                .and_then(crate::NumericValues::get_unit)
                .or_else(|| chart.source_unit(y_phys));
            let y_conv = if y.as_numeric().is_some() {
                chart.estimate_converter(1)?
            } else {
                None
            };
            validate_all_parent_errors(
                parent_len,
                y,
                y_range,
                1,
                y_src_u,
                y_conv.as_ref(),
                chart.axis_equivalency(y_phys),
            )?;
        }

        let spec = chart.errorbar_spec();
        spec.caps.validate()?;
        if let Some(w) = spec.arm_width {
            crate::spec::ErrorbarSpec::validate_stroke_width("arm_width", w)?;
        }
        if let Some(w) = spec.cap_width {
            crate::spec::ErrorbarSpec::validate_stroke_width("cap_width", w)?;
        }

        let allow_gaps = spec.center.draws_line()
            && matches!(
                chart.gaps,
                GapPolicy::Break | GapPolicy::Connect | GapPolicy::FamilyDefault
            );
        let x_coord = resolve_axis_coords(chart, data, x, 0, allow_gaps)?;
        let y_coord = resolve_axis_coords(chart, data, y, 1, allow_gaps)?;

        let x_plan = if arms.get_x().is_some() {
            chart.arm_plan_for_axis(0)?
        } else {
            crate::builder::intervals::ArmPlan::default()
        };
        let y_plan = if arms.get_y().is_some() {
            chart.arm_plan_for_axis(1)?
        } else {
            crate::builder::intervals::ArmPlan::default()
        };
        let x_scale = &chart.x_axis_spec().scale;
        let y_scale = &chart.y_axis_spec().scale;

        let point_alpha_spec =
            chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
        let line_alpha_spec =
            chart.prepare_alpha(AlphaTarget::Line, AlphaUnitKind::Observation, &[])?;

        // Build valid observation rows for shared `Moves` position adjustments (dodge, nudge, jitter).
        let mut valid_rows = Vec::new();
        let mut valid_row_map = vec![None; count];
        for (row, slot_map) in valid_row_map.iter_mut().enumerate().take(count) {
            crate::operation::check()?;
            if let (Some(cx), Some(cy)) = (x_coord.display_at(row), y_coord.display_at(row)) {
                if x_scale.is_nonlinear() {
                    x_scale.forward(cx).map_err(|_| {
                        Error::Data(
                            format!(
                                "errorbar: x center {cx} is outside the configured nonlinear scale domain at source row {}",
                                data.source_row(row)
                            )
                            .into(),
                        )
                    })?;
                }
                if y_scale.is_nonlinear() {
                    y_scale.forward(cy).map_err(|_| {
                        Error::Data(
                            format!(
                                "errorbar: y center {cy} is outside the configured nonlinear scale domain at source row {}",
                                data.source_row(row)
                            )
                            .into(),
                        )
                    })?;
                }
                *slot_map = Some(valid_rows.len());
                valid_rows.push((row, cx, cy));
            }
        }
        if valid_rows.is_empty() {
            return Err(Error::Data("errorbar: no valid observations".into()));
        }
        let mut moves = Moves::new(&chart.payload.position, chart, data, &valid_rows)?;
        let mut placed_anchors = Vec::with_capacity(valid_rows.len());
        for (idx, &tuple) in valid_rows.iter().enumerate() {
            placed_anchors.push(moves.place(idx, tuple, data)?.anchor);
        }

        // Determine grouping: combine group and hue cleanly so each group gets its own connecting line
        // and hue gets categorical color identity.
        let hue_col = chart.hue_col();
        let group_col = chart.group_col();
        let hues_vec = hue_col
            .map(|col| crate::data::strict_strings(data, col, "errorbar"))
            .transpose()?;
        let groups_vec = group_col
            .map(|col| crate::data::strict_strings(data, col, "errorbar"))
            .transpose()?;

        let mut raw_records: Vec<(Option<String>, Option<String>, Option<ErrorbarRecord>)> =
            Vec::new();
        crate::data::source::reserve_source(&mut raw_records, count)?;

        let mut x_full = (f64::INFINITY, f64::NEG_INFINITY);
        let mut y_full = (f64::INFINITY, f64::NEG_INFINITY);
        let mut x_drawn = (f64::INFINITY, f64::NEG_INFINITY);
        let mut y_drawn = (f64::INFINITY, f64::NEG_INFINITY);
        let push_range = |bounds: &mut (f64, f64), v: f64| {
            bounds.0 = bounds.0.min(v);
            bounds.1 = bounds.1.max(v);
        };

        let connect_gaps = chart.gaps == GapPolicy::Connect;
        let mut gap_pending = false;

        for row in 0..count {
            crate::operation::check()?;
            let hue_label = hues_vec
                .as_ref()
                .map(|v| crate::data::source::copy_source_string(&v[row]))
                .transpose()?;
            let grp_label = groups_vec
                .as_ref()
                .map(|v| crate::data::source::copy_source_string(&v[row]))
                .transpose()?;

            let Some(valid_idx) = valid_row_map[row] else {
                if !connect_gaps {
                    gap_pending = true;
                }
                raw_records.push((hue_label, grp_label, None));
                continue;
            };
            let (_, base_x, base_y) = valid_rows[valid_idx];
            let anchor = placed_anchors[valid_idx];
            let dx = anchor.data[0] - base_x;
            let dy = anchor.data[1] - base_y;
            let parent_slot = data.row_index(row);
            let row_id = chart.source_row_map().and_then(|sr| sr.get(parent_slot));
            let group_key = crate::elements::ops::primary_row_group_key(chart, parent_slot);

            let x_arm = arms
                .get_x()
                .map(|r| {
                    resolve_row_arm(
                        &x_coord,
                        r,
                        parent_len,
                        row,
                        parent_slot,
                        0,
                        &x_plan,
                        x_scale,
                    )
                })
                .transpose()?
                .flatten()
                .map(|mut arm| {
                    arm.lower += dx;
                    arm.upper += dx;
                    arm
                });
            let y_arm = arms
                .get_y()
                .map(|r| {
                    resolve_row_arm(
                        &y_coord,
                        r,
                        parent_len,
                        row,
                        parent_slot,
                        1,
                        &y_plan,
                        y_scale,
                    )
                })
                .transpose()?
                .flatten()
                .map(|mut arm| {
                    arm.lower += dy;
                    arm.upper += dy;
                    arm
                });

            // Domain accounting: full vs drawn!
            push_range(&mut x_full, anchor.data[0]);
            push_range(&mut y_full, anchor.data[1]);
            if spec.center != ErrorbarCenter::None {
                push_range(&mut x_drawn, anchor.data[0]);
                push_range(&mut y_drawn, anchor.data[1]);
            }
            if let Some(arm) = x_arm {
                let observe = |bounds: &mut (f64, f64)| {
                    if arm.limits.lower_active() {
                        push_range(bounds, arm.lower);
                    }
                    if arm.limits.upper_active() {
                        push_range(bounds, arm.upper);
                    }
                };
                observe(&mut x_full);
                if arm.selected {
                    observe(&mut x_drawn);
                    push_range(&mut y_drawn, anchor.data[1]);
                }
            }
            if let Some(arm) = y_arm {
                let observe = |bounds: &mut (f64, f64)| {
                    if arm.limits.lower_active() {
                        push_range(bounds, arm.lower);
                    }
                    if arm.limits.upper_active() {
                        push_range(bounds, arm.upper);
                    }
                };
                observe(&mut y_full);
                if arm.selected {
                    observe(&mut y_drawn);
                    push_range(&mut x_drawn, anchor.data[0]);
                }
            }

            let point_alpha = ObservationAlpha::resolve(data, &point_alpha_spec, row)?;
            let line_alpha = ObservationAlpha::resolve(data, &line_alpha_spec, row)?;
            let data_pos = exact_data_position(x, y, &x_coord, &y_coord, row, parent_slot, chart);
            let record = ErrorbarRecord {
                row: parent_slot,
                row_id,
                group_key,
                break_before: gap_pending,
                center: anchor,
                x_arm,
                y_arm,
                data_pos,
                point_alpha,
                line_alpha,
            };
            gap_pending = false;
            raw_records.push((hue_label, grp_label, Some(record)));
        }

        // Group records while preserving first-seen order of (group, hue).
        let mut groups = Vec::<ErrorbarGroup>::new();
        let mut group_indices = HashMap::<(Option<String>, Option<String>), usize>::new();
        let mut hues_out = Vec::<CategoryKey>::new();
        let mut seen_hues = std::collections::HashSet::<String>::new();
        let hue_field = chart.hue_field();
        for (hue_label, grp_label, rec) in raw_records {
            let key = (grp_label.clone(), hue_label.clone());
            let gidx = if let Some(&idx) = group_indices.get(&key) {
                idx
            } else {
                let idx = groups.len();
                group_indices.insert(key, idx);
                if let (Some(h), Some(hf)) = (&hue_label, &hue_field) {
                    if seen_hues.insert(h.clone()) {
                        hues_out.push(CategoryKey::from_raw(hf.clone(), RawCategory::new(h)?));
                    }
                }
                let group_key = rec.as_ref().and_then(|r| r.group_key.clone());
                groups.push(ErrorbarGroup {
                    label: hue_label,
                    group_key,
                    records: Vec::new(),
                });
                idx
            };
            if let Some(rec) = rec {
                if groups[gidx].group_key.is_none() {
                    groups[gidx].group_key.clone_from(&rec.group_key);
                }
                groups[gidx].records.push(rec);
            }
        }

        chart.validate_categorical_colors(groups.iter().filter_map(|g| g.label.as_deref()))?;

        let x_cats = x_coord.categories();
        let y_cats = y_coord.categories();
        let finish_range = |cats: &Option<Vec<String>>,
                            full: (f64, f64),
                            drawn: (f64, f64),
                            use_drawn: bool,
                            side: usize|
         -> Result<(f64, f64)> {
            if let Some(levels) = cats {
                return Ok((0.0, levels.len() as f64));
            }
            let r = if use_drawn && drawn.0.is_finite() && drawn.1.is_finite() {
                drawn
            } else {
                full
            };
            if !r.0.is_finite() || !r.1.is_finite() {
                return Err(Error::Data(
                    format!("errorbar: no finite {} coordinates", axis_label(side)).into(),
                ));
            }
            Ok(r)
        };
        let x_range = finish_range(&x_cats, x_full, x_drawn, x_plan.drawn_domain, 0)?;
        let y_range = finish_range(&y_cats, y_full, y_drawn, y_plan.drawn_domain, 1)?;
        let ranges = [x_range, y_range];

        Ok((
            Self {
                groups,
                center_mode: spec.center,
                caps: spec.caps,
                arm_order: spec.arm_order,
                arm_color: spec.arm_color,
                arm_width: spec.arm_width,
                arm_pattern: spec.arm_pattern.clone(),
                cap_width: spec.cap_width,
                ranges,
            },
            ranges,
            [x_cats, y_cats],
            hues_out,
        ))
    }

    pub(crate) fn checked_primary_mark_count(&self) -> Result<u128> {
        self.groups.iter().try_fold(0_u128, |count, group| {
            count
                .checked_add(group.records.len() as u128)
                .ok_or_else(|| Error::Render("errorbar primary mark count overflowed".into()))
        })
    }

    pub(crate) fn color_keys(&self) -> impl Iterator<Item = &str> {
        self.groups.iter().filter_map(|g| g.label.as_deref())
    }

    pub(crate) fn alpha_guide(
        &self,
        chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let point_style = chart.legend_point_style(
            theme,
            (0, 0, 0),
            theme.marks.get_points().get_radii().get_scatter(),
        );
        let stroke_style = self.base_arm_style(theme, (0, 0, 0));
        for rec in self.groups.iter().flat_map(|g| &g.records) {
            if self.center_mode.draws_points() {
                guide.point(
                    AlphaGlyphRole::Primary,
                    rec.point_alpha,
                    point_style.clone(),
                    false,
                )?;
            }
            if rec.x_arm.is_some_and(|a| a.selected)
                || rec.y_arm.is_some_and(|a| a.selected)
                || self.center_mode.draws_line()
            {
                guide.line(
                    AlphaGlyphRole::Line,
                    AlphaUnitKind::Observation,
                    AlphaUnit::observation(rec.line_alpha),
                    rec.line_alpha.value,
                    stroke_style.clone(),
                    false,
                )?;
            }
        }
        Ok(())
    }

    fn base_arm_style(&self, theme: &crate::theme::ResolvedTheme, rgb: (u8, u8, u8)) -> LineStyle {
        let mut style = theme
            .marks
            .get_strokes()
            .get_summaries()
            .get_estimate_interval()
            .backend_style();
        style.color = self
            .arm_color
            .unwrap_or_else(|| Color::rgb(rgb.0, rgb.1, rgb.2));
        if let Some(w) = self.arm_width {
            #[expect(clippy::cast_possible_truncation, reason = "CSS pixel stroke width")]
            {
                style.width = w as f32;
            }
        }
        if let Some(pat) = &self.arm_pattern {
            style.pattern = pat.clone();
        }
        style
    }

    fn base_cap_style(&self, theme: &crate::theme::ResolvedTheme, rgb: (u8, u8, u8)) -> LineStyle {
        let mut style = self.base_arm_style(theme, rgb);
        style.pattern = crate::style::LinePattern::Solid;
        if let Some(w) = self.cap_width {
            #[expect(clippy::cast_possible_truncation, reason = "CSS pixel stroke width")]
            {
                style.width = w as f32;
            }
        }
        style
    }

    fn base_center_line_style(theme: &crate::theme::ResolvedTheme, rgb: (u8, u8, u8)) -> LineStyle {
        theme
            .marks
            .get_data_lines()
            .get_series_line()
            .backend_style(rgb)
    }

    fn cap_half_px(&self, theme: &crate::theme::ResolvedTheme) -> f64 {
        match self.caps {
            ErrorbarCaps::Theme => f64::from(
                theme
                    .marks
                    .get_extents()
                    .get_point_interval_cap_half_height(),
            ),
            ErrorbarCaps::None => 0.0,
            ErrorbarCaps::Px(full) => 0.5 * full,
        }
    }

    fn limit_arrow_half_px(&self, theme: &crate::theme::ResolvedTheme) -> f64 {
        let base = f64::from(
            theme
                .marks
                .get_extents()
                .get_point_interval_cap_half_height(),
        );
        match self.caps {
            ErrorbarCaps::Px(full) => (0.5 * full).max(3.5),
            _ => base.max(4.0),
        }
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<std::sync::Arc<CategoryColors>> {
        let keys = if let Some(global) = binding.parent.as_deref() {
            crate::data::source::collect_source(
                global.values().map(crate::data::source::copy_source_string),
            )?
        } else {
            let mut keys = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for group in &self.groups {
                if let Some(label) = &group.label {
                    if seen.insert(label.as_str()) {
                        keys.push(crate::data::source::copy_source_string(label)?);
                    }
                }
            }
            keys
        };
        binding.resolve(keys.iter().map(String::as_str), theme, resources)
    }

    pub(crate) fn group_order(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
    ) -> Result<Vec<usize>> {
        if let Some(global) = binding.parent.as_deref() {
            let mut order = Vec::new();
            crate::data::source::reserve_source(&mut order, self.groups.len())?;
            for key in global.values() {
                for (idx, g) in self.groups.iter().enumerate() {
                    if g.label.as_deref() == Some(key) && !order.contains(&idx) {
                        order.push(idx);
                    }
                }
            }
            for (idx, group) in self.groups.iter().enumerate() {
                if group.label.is_none() || !order.contains(&idx) {
                    order.push(idx);
                }
            }
            Ok(order)
        } else {
            Ok((0..self.groups.len()).collect())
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
        let mut seen = std::collections::HashSet::new();
        if chart.hue_col().is_some() {
            for &idx in order {
                let Some(group) = self.groups.get(idx) else {
                    continue;
                };
                let Some(label) = group.label.as_deref() else {
                    continue;
                };
                if !seen.insert(label) {
                    continue;
                }
                let color = colors.color(label)?;
                let identity = chart.point_legend_identity(label)?;
                let mut entry = GuideSourceKey::hue_only(identity)?;
                if self.center_mode.draws_line() {
                    entry = entry.with_line(
                        Self::base_center_line_style(theme, color),
                        LineRole::SeriesLine,
                    );
                } else {
                    entry =
                        entry.with_line(self.base_arm_style(theme, color), LineRole::SeriesLine);
                }
                if self.center_mode.draws_points() {
                    entry = entry.with_point(
                        chart.legend_point_style(
                            theme,
                            color,
                            theme.marks.get_points().get_radii().get_scatter(),
                        ),
                        PointRole::Primary,
                    );
                }
                entries.push(entry);
            }
        }
        Ok(entries)
    }
}

pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64)> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Errorbar(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Errorbar intrinsic requires root-prepared marks".into()))?;
    let count = prepared.checked_primary_mark_count()?;
    if count == 0 {
        return Err(Error::Render(
            "Errorbar has no retained primary marks".into(),
        ));
    }

    let mut width = 0.0_f64;
    let mut height = 0.0_f64;
    if prepared.center_mode.draws_points() {
        let style = chart.point_style(
            theme,
            (0, 0, 0),
            theme.marks.get_points().get_radii().get_scatter(),
        );
        crate::render::backend::validate_point_style(&style)?;
        if let Some(ink) = point_ink(
            &style,
            prepared.groups.iter().flat_map(|g| {
                g.records
                    .iter()
                    .map(|r| (r.center.data[0], r.center.data[1], r.point_alpha))
            }),
        )? {
            let (w, h) = ink.dimensions();
            width = width.max(w);
            height = height.max(h);
        }
    }
    let arm_w =
        crate::render::geometry::line_ink_width(&prepared.base_arm_style(theme, (0, 0, 0)))?;
    let cap_half = prepared.cap_half_px(theme);
    width = width.max(arm_w).max(2.0 * cap_half);
    height = height.max(arm_w).max(2.0 * cap_half);

    let reg = registered.expect("prepared Errorbar occurrence");
    let raw_windows = reg.raw_windows();
    let min_x = if let Some(cats) = reg.axes.groups(0) {
        width.max(1.0 / 1024.0) * cats.raw.len().max(1) as f64
    } else if raw_windows[0].is_none() {
        width
    } else {
        0.0
    };
    let min_y = if let Some(cats) = reg.axes.groups(1) {
        height.max(1.0 / 1024.0) * cats.raw.len().max(1) as f64
    } else if raw_windows[1].is_none() {
        height
    } else {
        0.0
    };
    Ok((min_x, min_y))
}

#[derive(Debug)]
struct DrawnArmSegment {
    axis: AxisRef,
    row_slot: usize,
    row_id: Option<usize>,
    group_key: Option<GroupKey>,
    data_pos: Option<DataPosition>,
    points: [Point2D; 2],
    style: LineStyle,
}

#[derive(Debug)]
struct DrawnCapOrLimit {
    role: ElementRole,
    axis: AxisRef,
    side: ElementSide,
    row_slot: usize,
    row_id: Option<usize>,
    group_key: Option<GroupKey>,
    data_pos: Option<DataPosition>,
    polyline: Vec<Point2D>,
    style: LineStyle,
}

#[derive(Debug)]
struct DrawnCenterPoint {
    row_slot: usize,
    row_id: Option<usize>,
    group_key: Option<GroupKey>,
    data_pos: Option<DataPosition>,
    point: Point2D,
    style: PointStyle,
}

#[derive(Debug)]
struct DrawnCenterLine {
    group_key: Option<GroupKey>,
    members: Option<std::sync::Arc<ConnectionMembers>>,
    points: Vec<Point2D>,
    style: LineStyle,
}

#[derive(Debug)]
pub(crate) struct ErrorbarPayload {
    clip: crate::layout::PixelRect,
    arm_order: ErrorbarArmOrder,
    arms: Vec<DrawnArmSegment>,
    caps_and_limits: Vec<DrawnCapOrLimit>,
    center_lines: Vec<DrawnCenterLine>,
    center_points: Vec<DrawnCenterPoint>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl ErrorbarPayload {
    fn draw_arms_and_caps(&self, backend: &mut dyn Backend) -> Result<()> {
        for seg in &self.arms {
            let mut tag = PrimaryMarkTag::role(ElementRole::ErrorBar)
                .with_axis(seg.axis.clone())
                .with_row(seg.row_slot, seg.row_id)
                .with_group(seg.group_key.clone());
            tag.data_pos.clone_from(&seg.data_pos);
            with_mark_tag(backend, &tag, |b| b.draw_line(&seg.points, &seg.style))?;
        }
        for mark in &self.caps_and_limits {
            let mut tag = PrimaryMarkTag::role(mark.role)
                .with_axis(mark.axis.clone())
                .with_side(mark.side)
                .with_row(mark.row_slot, mark.row_id)
                .with_group(mark.group_key.clone());
            tag.data_pos.clone_from(&mark.data_pos);
            with_mark_tag(backend, &tag, |b| b.draw_line(&mark.polyline, &mark.style))?;
        }
        Ok(())
    }

    fn draw_centers(&self, backend: &mut dyn Backend) -> Result<()> {
        for (idx, line) in self.center_lines.iter().enumerate() {
            let tag = PrimaryMarkTag::role(ElementRole::Line)
                .with_group(line.group_key.clone())
                .with_connector(idx, line.members.as_ref());
            with_mark_tag(backend, &tag, |b| b.draw_line(&line.points, &line.style))?;
        }
        for pt in &self.center_points {
            let mut tag = PrimaryMarkTag::role(ElementRole::Point)
                .with_row(pt.row_slot, pt.row_id)
                .with_group(pt.group_key.clone());
            tag.data_pos.clone_from(&pt.data_pos);
            with_mark_tag(backend, &tag, |b| {
                b.draw_scatter(std::slice::from_ref(&pt.point), &pt.style)
            })?;
        }
        Ok(())
    }

    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        with_clip(backend, self.clip, |backend| match self.arm_order {
            ErrorbarArmOrder::BelowCenter => {
                self.draw_arms_and_caps(backend)?;
                self.draw_centers(backend)
            }
            ErrorbarArmOrder::AboveCenter => {
                self.draw_centers(backend)?;
                self.draw_arms_and_caps(backend)
            }
        })
    }
}

fn in_visible_axis(
    value: f64,
    window: (f64, f64),
    breaks: &[crate::coordinates::AxisInterval],
) -> bool {
    let lo = window.0.min(window.1);
    let hi = window.0.max(window.1);
    (lo..=hi).contains(&value) && !breaks.iter().any(|b| b.contains_open(value))
}

fn apply_screen_offset(px: (f64, f64), screen: [f64; 2]) -> Point2D {
    // Projection coordinates are Y-up; CSS screen offset y is positive downward.
    Point2D::new(px.0 + screen[0], px.1 - screen[1])
}

/// Emit clipped segments along one arm interval `[a, b]` on `axis` (`0` for X, `1` for Y),
/// honoring both display window bounds and axis breaks without fabricating endpoints at clip cuts.
#[expect(
    clippy::too_many_arguments,
    reason = "single helper clips one axis-aligned error arm against window and breaks and emits exact pixel segments"
)]
fn push_clipped_arm_segments(
    out: &mut Vec<DrawnArmSegment>,
    projection: &crate::layout::Projection,
    axis_side: usize,
    a: f64,
    b: f64,
    orth: f64,
    screen_offset: [f64; 2],
    x_window: (f64, f64),
    y_window: (f64, f64),
    record: &ErrorbarRecord,
    style: &LineStyle,
) -> Result<()> {
    let x_breaks = projection.x_breaks();
    let y_breaks = projection.y_breaks();
    let (arm_window, orth_window, orth_breaks) = if axis_side == 0 {
        (x_window, y_window, y_breaks)
    } else {
        (y_window, x_window, x_breaks)
    };
    if !in_visible_axis(orth, orth_window, orth_breaks) {
        return Ok(());
    }
    let w_lo = arm_window.0.min(arm_window.1);
    let w_hi = arm_window.0.max(arm_window.1);
    let s_lo = a.min(b);
    let s_hi = a.max(b);
    if s_hi < w_lo || s_lo > w_hi || s_hi <= s_lo {
        return Ok(());
    }
    let c_lo = s_lo.max(w_lo);
    let c_hi = s_hi.min(w_hi);
    if c_lo >= c_hi {
        return Ok(());
    }
    let (p0, p1) = if axis_side == 0 {
        ((c_lo, orth), (c_hi, orth))
    } else {
        ((orth, c_lo), (orth, c_hi))
    };
    let axis_ref = if axis_side == 0 {
        AxisRef::X
    } else {
        AxisRef::Y
    };
    if x_breaks.is_empty() && y_breaks.is_empty() {
        let q0 = apply_screen_offset(projection.try_project(p0.0, p0.1)?, screen_offset);
        let q1 = apply_screen_offset(projection.try_project(p1.0, p1.1)?, screen_offset);
        out.push(DrawnArmSegment {
            axis: axis_ref,
            row_slot: record.row,
            row_id: record.row_id,
            group_key: record.group_key.clone(),
            data_pos: record.data_pos.clone(),
            points: [q0, q1],
            style: style.clone(),
        });
    } else {
        for piece in crate::coordinates::scale::split_segment_by_breaks(p0, p1, x_breaks, y_breaks)?
        {
            let q0 = apply_screen_offset(
                projection.try_project(piece.points[0].0, piece.points[0].1)?,
                screen_offset,
            );
            let q1 = apply_screen_offset(
                projection.try_project(piece.points[1].0, piece.points[1].1)?,
                screen_offset,
            );
            out.push(DrawnArmSegment {
                axis: axis_ref.clone(),
                row_slot: record.row,
                row_id: record.row_id,
                group_key: record.group_key.clone(),
                data_pos: record.data_pos.clone(),
                points: [q0, q1],
                style: style.clone(),
            });
        }
    }
    Ok(())
}

/// Sign (+1 or -1) of increasing scientific data along `axis_side` in plot pixel coordinates
/// (Y-up pixel coordinates used by `Projection::try_project`).
fn increasing_data_pixel_sign(projection: &crate::layout::Projection, axis_side: usize) -> f64 {
    let mapping = projection.axis_mapping(if axis_side == 0 {
        crate::layout::AxisSide::Bottom
    } else {
        crate::layout::AxisSide::Left
    });
    if mapping.reversed {
        -1.0
    } else {
        1.0
    }
}

fn cap_polyline(tip: Point2D, axis_side: usize, half_px: f64) -> Vec<Point2D> {
    if axis_side == 0 {
        // Horizontal arm -> vertical cap perpendicular to X.
        vec![
            Point2D::new(tip.x, tip.y - half_px),
            Point2D::new(tip.x, tip.y + half_px),
        ]
    } else {
        // Vertical arm -> horizontal cap perpendicular to Y.
        vec![
            Point2D::new(tip.x - half_px, tip.y),
            Point2D::new(tip.x + half_px, tip.y),
        ]
    }
}

/// Open chevron arrowhead at `tip` pointing along `dir_sign` (`+1` or `-1` in pixel axis `axis_side`).
fn limit_chevron_polyline(
    tip: Point2D,
    axis_side: usize,
    dir_sign: f64,
    half_px: f64,
) -> Vec<Point2D> {
    let wing = half_px;
    let back = half_px * 1.15;
    if axis_side == 0 {
        let bx = tip.x - dir_sign * back;
        vec![
            Point2D::new(bx, tip.y - wing),
            tip,
            Point2D::new(bx, tip.y + wing),
        ]
    } else {
        let by = tip.y - dir_sign * back;
        vec![
            Point2D::new(tip.x - wing, by),
            tip,
            Point2D::new(tip.x + wing, by),
        ]
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "projects error arms, caps, directional limit markers, and optional center lines/points in one pass"
)]
pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> std::result::Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let reg = context.registered;
    let crate::orchestrator::registration::FamilyRef::Errorbar(prepared) = reg.family.as_ref()
    else {
        return Err(
            Error::Render("Errorbar measurement requires root-prepared marks".into()).into(),
        );
    };
    let theme = request;
    let colors = prepared.resolved_colors(
        reg.categorical
            .as_ref()
            .ok_or_else(|| Error::Render("Errorbar requires prepared categorical colors".into()))?,
        theme,
        context.operation,
    )?;
    let default_rgb = AccentColors::resolve(theme.marks.get_accents(), 1)?.color(0)?;
    let visible = chart.primary_present_spec() && chart.primary_visible_spec();
    let projection = &layout.projection;
    let clip = projection.panel_box();
    let x_window = projection.x_range();
    let y_window = projection.y_range();
    let x_breaks = projection.x_breaks();
    let y_breaks = projection.y_breaks();
    let base_radius = theme.marks.get_points().get_radii().get_scatter();
    let cap_half = prepared.cap_half_px(theme);
    let arrow_half = prepared.limit_arrow_half_px(theme);
    let x_inc_sign = increasing_data_pixel_sign(projection, 0);
    let y_inc_sign = increasing_data_pixel_sign(projection, 1);

    let mut arms = Vec::new();
    let mut caps_and_limits = Vec::new();
    let mut center_lines = Vec::new();
    let mut center_points = Vec::new();

    if visible {
        let source_rows = chart.source_row_map();
        for group in &prepared.groups {
            let rgb = match group.label.as_deref() {
                Some(label) => colors.color(label)?,
                None => default_rgb,
            };
            let base_arm = prepared.base_arm_style(theme, rgb);
            let base_cap = prepared.base_cap_style(theme, rgb);
            let base_center_line = PreparedErrorbar::base_center_line_style(theme, rgb);
            let base_point = chart.point_style(theme, rgb, base_radius);

            // 1. Connecting center line runs (when center is Line or LinePoints).
            if prepared.center_mode.draws_line() {
                for run in group.records.chunk_by(|_, next| !next.break_before) {
                    if run.len() < 2 {
                        continue;
                    }
                    let line_alpha = run.first().and_then(|r| r.line_alpha.value);
                    let style = line_style(line_alpha, base_center_line.clone());
                    let mut seg_points = Vec::new();
                    let mut seg_pairs: Vec<[usize; 2]> = Vec::new();
                    let flush = |points: &mut Vec<Point2D>,
                                 pairs: &mut Vec<[usize; 2]>,
                                 out: &mut Vec<DrawnCenterLine>|
                     -> Result<()> {
                        if points.len() >= 2 {
                            let members = ConnectionMembers::new(
                                pairs.iter().copied(),
                                group.group_key.as_ref(),
                                source_rows,
                                None,
                                |slot| chart.observation_slot(slot),
                                |_| Ok(None),
                            )?
                            .into();
                            out.push(DrawnCenterLine {
                                group_key: group.group_key.clone(),
                                members: Some(members),
                                points: std::mem::take(points),
                                style: style.clone(),
                            });
                        } else {
                            points.clear();
                        }
                        pairs.clear();
                        Ok(())
                    };
                    for pair in run.windows(2) {
                        let a = &pair[0];
                        let b = &pair[1];
                        let p0 = (a.center.data[0], a.center.data[1]);
                        let p1 = (b.center.data[0], b.center.data[1]);
                        let pieces = if x_breaks.is_empty() && y_breaks.is_empty() {
                            vec![crate::coordinates::scale::SegmentPiece {
                                points: [p0, p1],
                                from_start: true,
                                to_end: true,
                            }]
                        } else {
                            crate::coordinates::scale::split_segment_by_breaks(
                                p0, p1, x_breaks, y_breaks,
                            )?
                        };
                        for piece in pieces {
                            if !piece.from_start {
                                flush(&mut seg_points, &mut seg_pairs, &mut center_lines)?;
                            }
                            let q0 = apply_screen_offset(
                                projection.try_project(piece.points[0].0, piece.points[0].1)?,
                                a.center.screen,
                            );
                            let q1 = apply_screen_offset(
                                projection.try_project(piece.points[1].0, piece.points[1].1)?,
                                b.center.screen,
                            );
                            if seg_points.is_empty() {
                                seg_points.push(q0);
                            }
                            seg_points.push(q1);
                            seg_pairs.push([a.row, b.row]);
                            if !piece.to_end {
                                flush(&mut seg_points, &mut seg_pairs, &mut center_lines)?;
                            }
                        }
                    }
                    flush(&mut seg_points, &mut seg_pairs, &mut center_lines)?;
                }
            }

            // 2. Per-observation arms, caps, limit markers, and center points.
            for rec in &group.records {
                crate::operation::check()?;
                let cx = rec.center.data[0];
                let cy = rec.center.data[1];
                let arm_style = line_style(rec.line_alpha.value, base_arm.clone());
                let cap_style = line_style(rec.line_alpha.value, base_cap.clone());

                for (axis_side, arm_opt, center_val, orth_val, inc_sign) in [
                    (0_usize, rec.x_arm, cx, cy, x_inc_sign),
                    (1_usize, rec.y_arm, cy, cx, y_inc_sign),
                ] {
                    let Some(arm) = arm_opt else {
                        continue;
                    };
                    if !arm.selected {
                        continue;
                    }
                    let axis_ref = if axis_side == 0 {
                        AxisRef::X
                    } else {
                        AxisRef::Y
                    };
                    let (arm_window, arm_breaks, orth_window, orth_breaks) = if axis_side == 0 {
                        (x_window, x_breaks, y_window, y_breaks)
                    } else {
                        (y_window, y_breaks, x_window, x_breaks)
                    };
                    let orth_visible = in_visible_axis(orth_val, orth_window, orth_breaks);
                    // Pixel sign of increasing *source* quantity (flips under a decreasing unit
                    // conversion such as `s -> Hz`, and flips under an axis reversal).
                    let source_inc_sign = if arm.decreasing { -inc_sign } else { inc_sign };

                    match arm.limits {
                        ArmLimits::TwoSided => {
                            // Normal two-sided error arm: [lower, upper] + caps at true unclipped ends.
                            push_clipped_arm_segments(
                                &mut arms,
                                projection,
                                axis_side,
                                arm.lower,
                                arm.upper,
                                orth_val,
                                rec.center.screen,
                                x_window,
                                y_window,
                                rec,
                                &arm_style,
                            )?;
                            if cap_half > 0.0 && orth_visible {
                                for (val, side) in [
                                    (arm.lower, ElementSide::Lower),
                                    (arm.upper, ElementSide::Upper),
                                ] {
                                    if in_visible_axis(val, arm_window, arm_breaks) {
                                        let (px_x, px_y) = if axis_side == 0 {
                                            (val, orth_val)
                                        } else {
                                            (orth_val, val)
                                        };
                                        let tip = apply_screen_offset(
                                            projection.try_project(px_x, px_y)?,
                                            rec.center.screen,
                                        );
                                        caps_and_limits.push(DrawnCapOrLimit {
                                            role: ElementRole::ErrorCap,
                                            axis: axis_ref.clone(),
                                            side,
                                            row_slot: rec.row,
                                            row_id: rec.row_id,
                                            group_key: rec.group_key.clone(),
                                            data_pos: rec.data_pos.clone(),
                                            polyline: cap_polyline(tip, axis_side, cap_half),
                                            style: cap_style.clone(),
                                        });
                                    }
                                }
                            }
                        }
                        ArmLimits::LowerOnly => {
                            // Lower limit: true source value >= center -> arm [center, source-upper]
                            // + arrow toward larger source values (`+source_inc_sign`).
                            push_clipped_arm_segments(
                                &mut arms,
                                projection,
                                axis_side,
                                center_val,
                                arm.upper,
                                orth_val,
                                rec.center.screen,
                                x_window,
                                y_window,
                                rec,
                                &arm_style,
                            )?;
                            if orth_visible && in_visible_axis(arm.upper, arm_window, arm_breaks) {
                                let (px_x, px_y) = if axis_side == 0 {
                                    (arm.upper, orth_val)
                                } else {
                                    (orth_val, arm.upper)
                                };
                                let tip = apply_screen_offset(
                                    projection.try_project(px_x, px_y)?,
                                    rec.center.screen,
                                );
                                caps_and_limits.push(DrawnCapOrLimit {
                                    role: ElementRole::LimitMarker,
                                    axis: axis_ref.clone(),
                                    side: ElementSide::Lower,
                                    row_slot: rec.row,
                                    row_id: rec.row_id,
                                    group_key: rec.group_key.clone(),
                                    data_pos: rec.data_pos.clone(),
                                    polyline: limit_chevron_polyline(
                                        tip,
                                        axis_side,
                                        source_inc_sign,
                                        arrow_half,
                                    ),
                                    style: cap_style.clone(),
                                });
                            }
                        }
                        ArmLimits::UpperOnly => {
                            // Upper limit: true source value <= center -> arm [source-lower, center]
                            // + arrow toward smaller source values (`-source_inc_sign`).
                            push_clipped_arm_segments(
                                &mut arms,
                                projection,
                                axis_side,
                                arm.lower,
                                center_val,
                                orth_val,
                                rec.center.screen,
                                x_window,
                                y_window,
                                rec,
                                &arm_style,
                            )?;
                            if orth_visible && in_visible_axis(arm.lower, arm_window, arm_breaks) {
                                let (px_x, px_y) = if axis_side == 0 {
                                    (arm.lower, orth_val)
                                } else {
                                    (orth_val, arm.lower)
                                };
                                let tip = apply_screen_offset(
                                    projection.try_project(px_x, px_y)?,
                                    rec.center.screen,
                                );
                                caps_and_limits.push(DrawnCapOrLimit {
                                    role: ElementRole::LimitMarker,
                                    axis: axis_ref.clone(),
                                    side: ElementSide::Upper,
                                    row_slot: rec.row,
                                    row_id: rec.row_id,
                                    group_key: rec.group_key.clone(),
                                    data_pos: rec.data_pos.clone(),
                                    polyline: limit_chevron_polyline(
                                        tip,
                                        axis_side,
                                        -source_inc_sign,
                                        arrow_half,
                                    ),
                                    style: cap_style.clone(),
                                });
                            }
                        }
                        ArmLimits::Both => {
                            // Both lower_only and upper_only: draw both directional markers without
                            // fabricating a finite span if lower == center == upper.
                            push_clipped_arm_segments(
                                &mut arms,
                                projection,
                                axis_side,
                                center_val,
                                arm.upper,
                                orth_val,
                                rec.center.screen,
                                x_window,
                                y_window,
                                rec,
                                &arm_style,
                            )?;
                            push_clipped_arm_segments(
                                &mut arms,
                                projection,
                                axis_side,
                                arm.lower,
                                center_val,
                                orth_val,
                                rec.center.screen,
                                x_window,
                                y_window,
                                rec,
                                &arm_style,
                            )?;
                            if orth_visible && in_visible_axis(arm.upper, arm_window, arm_breaks) {
                                let (px_x, px_y) = if axis_side == 0 {
                                    (arm.upper, orth_val)
                                } else {
                                    (orth_val, arm.upper)
                                };
                                let tip = apply_screen_offset(
                                    projection.try_project(px_x, px_y)?,
                                    rec.center.screen,
                                );
                                caps_and_limits.push(DrawnCapOrLimit {
                                    role: ElementRole::LimitMarker,
                                    axis: axis_ref.clone(),
                                    side: ElementSide::Lower,
                                    row_slot: rec.row,
                                    row_id: rec.row_id,
                                    group_key: rec.group_key.clone(),
                                    data_pos: rec.data_pos.clone(),
                                    polyline: limit_chevron_polyline(
                                        tip,
                                        axis_side,
                                        source_inc_sign,
                                        arrow_half,
                                    ),
                                    style: cap_style.clone(),
                                });
                            }
                            if orth_visible && in_visible_axis(arm.lower, arm_window, arm_breaks) {
                                let (px_x, px_y) = if axis_side == 0 {
                                    (arm.lower, orth_val)
                                } else {
                                    (orth_val, arm.lower)
                                };
                                let tip = apply_screen_offset(
                                    projection.try_project(px_x, px_y)?,
                                    rec.center.screen,
                                );
                                caps_and_limits.push(DrawnCapOrLimit {
                                    role: ElementRole::LimitMarker,
                                    axis: axis_ref.clone(),
                                    side: ElementSide::Upper,
                                    row_slot: rec.row,
                                    row_id: rec.row_id,
                                    group_key: rec.group_key.clone(),
                                    data_pos: rec.data_pos.clone(),
                                    polyline: limit_chevron_polyline(
                                        tip,
                                        axis_side,
                                        -source_inc_sign,
                                        arrow_half,
                                    ),
                                    style: cap_style.clone(),
                                });
                            }
                        }
                    }
                }

                // Center point marker: drawn ONLY when center_mode draws points AND center is inside
                // the visible window and outside any axis break!
                if prepared.center_mode.draws_points()
                    && in_visible_axis(cx, x_window, x_breaks)
                    && in_visible_axis(cy, y_window, y_breaks)
                {
                    let mut p_style = base_point.clone();
                    if let Some(alpha) = rec.point_alpha.value {
                        p_style.color = p_style.color.with_alpha(alpha.alpha);
                    }
                    let pt =
                        apply_screen_offset(projection.try_project(cx, cy)?, rec.center.screen);
                    center_points.push(DrawnCenterPoint {
                        row_slot: rec.row,
                        row_id: rec.row_id,
                        group_key: rec.group_key.clone(),
                        data_pos: rec.data_pos.clone(),
                        point: pt,
                        style: p_style,
                    });
                }
            }
        }
    }

    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let mut full = crate::render::geometry::GeometrySnapshot::new();
    for seg in &arms {
        geometry.line(&seg.points, &seg.style, Some(clip))?;
        full.line(&seg.points, &seg.style, None)?;
    }
    for mark in &caps_and_limits {
        geometry.line(&mark.polyline, &mark.style, Some(clip))?;
        full.line(&mark.polyline, &mark.style, None)?;
    }
    for line in &center_lines {
        geometry.line(&line.points, &line.style, Some(clip))?;
        full.line(&line.points, &line.style, None)?;
    }
    for pt in &center_points {
        geometry.scatter(std::slice::from_ref(&pt.point), &pt.style, clip)?;
        full.scatter_with_clip(std::slice::from_ref(&pt.point), &pt.style, None)?;
    }
    let domain_expansions = if let Some(ink) = full
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.ranges,
            &layout.projection,
            ink,
            [
                reg.raw_windows()[0].is_none() && reg.axes.groups(0).is_none(),
                reg.raw_windows()[1].is_none() && reg.axes.groups(1).is_none(),
            ],
            context.fit_scope(),
        )?
    } else {
        [None, None]
    };

    let payload = ErrorbarPayload {
        clip,
        arm_order: prepared.arm_order,
        arms,
        caps_and_limits,
        center_lines,
        center_points,
        domain_expansions,
    };
    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Errorbar(payload),
            geometry,
        })?,
    ))
}
