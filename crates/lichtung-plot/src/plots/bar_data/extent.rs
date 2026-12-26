//! Shared bar extent controls: baseline, width, gap and direct record endpoints.

use std::collections::HashMap;

use crate::builder::PlotDescription;
use crate::coordinates::AxisValue;
use crate::data::{AxisValues, CellValueData, CellValues, PlotData, QuantityValues, RawKey};
use crate::plots::bar_data::{BarMode, PreparedBar, PreparedBars};
use crate::spec::{BarErrorSpec, BarInput, BarSource, Baseline, GapUnit, MarkWidth, WidthUnit};
use crate::units::Unit;
use crate::{Error, Result};

/// Resolved full entity width for one prepared bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ResolvedWidth {
    /// Whole-mark edits express the full width in category-axis slots.
    AxisSlot(f64),
    /// Fraction of the assigned slot in scale space.
    Slot(f64),
    /// Original numeric category-axis difference.
    Data(f64),
    /// Exact elapsed duration in nanoseconds.
    Duration(i128),
    /// Constant CSS pixel width.
    Px(f64),
}

/// Resolved net gap for one prepared bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ResolvedGap {
    /// Fraction of the assigned sub-slot.
    Fraction(f64),
    /// Original numeric category-axis difference.
    Data(f64),
    /// Exact elapsed duration in nanoseconds.
    Duration(i128),
    /// Constant CSS pixel net gap.
    Px(f64),
}

/// Resolved baseline in its original and display value-axis coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ResolvedBaseline {
    /// Numeric baseline, retaining source and target coordinates.
    Numeric { source: f64, target: f64 },
    /// Gregorian date baseline.
    Date { raw: i128, display: f64 },
    /// Exact instant baseline.
    Instant { raw: i128, display: f64 },
    /// Exact duration baseline.
    Duration { raw: i128, display: f64 },
}

fn error(message: impl Into<String>) -> Error {
    Error::Data(message.into().into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PositionKind {
    Categorical,
    Numeric,
    Temporal,
}

struct PositionAxis<'a> {
    kind: PositionKind,
    native: bool,
    source_unit: Option<&'a Unit>,
}

fn position_axis(chart: &PlotDescription, category_side: usize) -> Result<PositionAxis<'_>> {
    let (positions, _) = chart
        .input_ref()
        .positions()
        .ok_or_else(|| error("bar positions are missing"))?;
    let kind = match positions.values() {
        AxisValues::Numeric(_) => PositionKind::Numeric,
        AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_) => {
            PositionKind::Temporal
        }
        AxisValues::Category(_) | AxisValues::Keys(_) => PositionKind::Categorical,
    };
    let native = chart.native_positions().is_some();
    let source_unit = chart.source_unit(category_side).or_else(|| {
        positions
            .values()
            .as_numeric()
            .and_then(crate::NumericValues::get_unit)
    });
    Ok(PositionAxis {
        kind,
        native,
        source_unit,
    })
}

fn axis_value_at<'a>(
    values: &'a AxisValues,
    index: usize,
    role: &str,
    label: &str,
) -> Result<(AxisValue, Option<&'a Unit>)> {
    match values {
        AxisValues::Numeric(values) => {
            let value = values
                .get(index)
                .ok_or_else(|| error(format!("{role} for {label} is missing row {index}")))?;
            let value = value
                .ok_or_else(|| error(format!("{role} for {label} contains null at row {index}")))?;
            if !value.is_finite() {
                return Err(error(format!(
                    "{role} for {label} contains non-finite value at row {index}"
                )));
            }
            Ok((AxisValue::Numeric(value), values.get_unit()))
        }
        AxisValues::Date(values) => {
            let value = values
                .get(index)
                .flatten()
                .ok_or_else(|| error(format!("{role} for {label} contains null at row {index}")))?;
            Ok((AxisValue::Date(value), None))
        }
        AxisValues::Instant(values) => {
            let value =
                values.get(index).flatten().cloned().ok_or_else(|| {
                    error(format!("{role} for {label} contains null at row {index}"))
                })?;
            Ok((AxisValue::Instant(value), None))
        }
        AxisValues::Duration(values) => {
            let value = values
                .get(index)
                .flatten()
                .ok_or_else(|| error(format!("{role} for {label} contains null at row {index}")))?;
            Ok((AxisValue::Duration(value), None))
        }
        AxisValues::Category(_) | AxisValues::Keys(_) => Err(error(format!(
            "{role} for {label} requires numeric or temporal values"
        ))),
    }
}

fn cell_value_at<'a>(
    values: &'a CellValueData,
    row: usize,
    role: &str,
    label: &str,
) -> Result<(AxisValue, Option<&'a Unit>)> {
    match values {
        CellValueData::Numeric(values) => {
            let value = values
                .get(row)
                .ok_or_else(|| error(format!("{role} for {label} is missing keyed row {row}")))?;
            let value = value.ok_or_else(|| {
                error(format!(
                    "{role} for {label} contains null at keyed row {row}"
                ))
            })?;
            if !value.is_finite() {
                return Err(error(format!(
                    "{role} for {label} contains non-finite value at keyed row {row}"
                )));
            }
            Ok((AxisValue::Numeric(value), values.get_unit()))
        }
        CellValueData::Axis(values) => axis_value_at(values, row, role, label),
        CellValueData::Duration(values) => {
            let value = values.get(row).flatten().ok_or_else(|| {
                error(format!(
                    "{role} for {label} contains null at keyed row {row}"
                ))
            })?;
            Ok((AxisValue::Duration(value), None))
        }
        CellValueData::Text(_) | CellValueData::Boolean(_) => Err(error(format!(
            "{role} for {label} requires numeric or temporal keyed values"
        ))),
    }
}

fn raw_bits_eq(left: &AxisValue, right: &AxisValue) -> bool {
    match (left, right) {
        (AxisValue::Numeric(a), AxisValue::Numeric(b)) => a.to_bits() == b.to_bits(),
        (AxisValue::Date(a), AxisValue::Date(b)) => a == b,
        (AxisValue::Instant(a), AxisValue::Instant(b)) => a.unix_ns() == b.unix_ns(),
        (AxisValue::Duration(a), AxisValue::Duration(b)) => a.nanoseconds() == b.nanoseconds(),
        _ => false,
    }
}

fn array_value_at(
    values: &crate::data::ArrayValues,
    flat: usize,
    role: &str,
    label: &str,
) -> Result<AxisValue> {
    match values {
        crate::data::ArrayValues::F64D2(values) => {
            let shape = values.shape();
            let width = shape[1];
            if width == 0 {
                return Err(error(format!("{role} for {label} has no matrix columns")));
            }
            let row = flat / width;
            let column = flat % width;
            let value = values
                .get([row, column])
                .flatten()
                .copied()
                .ok_or_else(|| {
                    error(format!(
                        "{role} for {label} has no value at matrix slot {flat}"
                    ))
                })?;
            if !value.is_finite() {
                return Err(error(format!(
                    "{role} for {label} contains a non-finite matrix value"
                )));
            }
            Ok(AxisValue::Numeric(value))
        }
        crate::data::ArrayValues::DurationD2(values) => {
            let shape = values.shape();
            let width = shape[1];
            if width == 0 {
                return Err(error(format!("{role} for {label} has no matrix columns")));
            }
            let row = flat / width;
            let column = flat % width;
            let value = values
                .get([row, column])
                .flatten()
                .copied()
                .ok_or_else(|| {
                    error(format!(
                        "{role} for {label} has no value at matrix slot {flat}"
                    ))
                })?;
            Ok(AxisValue::Duration(value))
        }
        _ => Err(error(format!(
            "{role} for {label} requires a numeric or duration matrix"
        ))),
    }
}

struct ControlRows {
    rows: Vec<Vec<usize>>,
    keys: Vec<Vec<RawKey>>,
    labels: Vec<String>,
    keyed_lookup: Option<(usize, HashMap<Vec<RawKey>, usize>)>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "one shared key-domain pass resolves entity keys, labels and source rows"
)]
fn control_rows(
    _chart: &PlotDescription,
    _data: PlotData<'_, '_>,
    prepared: &PreparedBars,
    categories: &[String],
    series: &[String],
    category_column: &crate::CategoryValues,
    series_column: Option<&crate::CategoryValues>,
    facet_identity: &crate::stats::cell::FacetIdentity,
    role: &str,
    keyed: Option<&CellValues>,
) -> Result<ControlRows> {
    let mut rows = Vec::with_capacity(prepared.bars.len());
    let mut keys = Vec::with_capacity(prepared.bars.len());
    let mut labels = Vec::with_capacity(prepared.bars.len());
    let mut keyed_lookup = None;
    if let Some(cells) = keyed {
        let expected_dimensions = facet_identity.0.len() + 1 + usize::from(series_column.is_some());
        let dimensions = cells.keys().dimensions().len();
        if dimensions != expected_dimensions {
            let mut roles = Vec::new();
            if !facet_identity.0.is_empty() {
                roles.push("facet");
            }
            roles.push("position");
            if series_column.is_some() {
                roles.push("series");
            }
            return Err(error(format!(
                "bar {role} keyed table requires {expected_dimensions} keys ({}), got {dimensions}",
                roles.join(", ")
            )));
        }
        let mut lookup = HashMap::new();
        lookup
            .try_reserve(cells.keys().len())
            .map_err(|_| error("bar control key lookup allocation failed"))?;
        for (index, key) in cells.keys().keys().iter().enumerate() {
            lookup.insert(key.keys().to_vec(), index);
        }
        keyed_lookup = Some((expected_dimensions, lookup));
    }
    for bar in &prepared.bars {
        let label = match bar.series_index {
            Some(series_index) => format!(
                "category {:?}, series {:?}",
                categories[bar.category_index], series[series_index]
            ),
            None => format!("category {:?}", categories[bar.category_index]),
        };
        let source_rows = bar
            .scientific
            .as_ref()
            .filter(|capture| !capture.slots.is_empty())
            .map(|capture| capture.slots.to_vec())
            .or_else(|| bar.first_row.map(|row| vec![row]))
            .ok_or_else(|| {
                error(format!(
                    "bar {role} for {label} requires source row membership"
                ))
            })?;
        let category_key = category_column
            .key_for_level(&categories[bar.category_index])
            .ok_or_else(|| error(format!("bar {role} category {label} has no original key")))?;
        let mut parts = Vec::new();
        parts.extend(facet_identity.0.iter().map(|(_, key)| key.clone()));
        parts.push(category_key);
        if let Some(series_index) = bar.series_index {
            let series_values = series_column
                .ok_or_else(|| error(format!("bar {role} for {label} has no series key domain")))?;
            let key = series_values
                .key_for_level(&series[series_index])
                .ok_or_else(|| error(format!("bar {role} series {label} has no original key")))?;
            parts.push(key);
        }
        rows.push(source_rows);
        keys.push(parts);
        labels.push(label);
    }
    if let Some((expected_dimensions, lookup)) = &keyed_lookup {
        for (index, parts) in keys.iter().enumerate() {
            if !lookup.contains_key(parts) {
                return Err(error(format!(
                    "bar {role} keyed table is missing the key for {} ({expected_dimensions} dimensions)",
                    labels[index]
                )));
            }
        }
    }
    if let Some(cells) = keyed {
        let rows_count = rows.len();
        let keys_count = keys.len();
        let _ = (cells, rows_count, keys_count);
    }
    Ok(ControlRows {
        rows,
        keys,
        labels,
        keyed_lookup,
    })
}

fn resolve_quantity<T>(
    quantity: &QuantityValues,
    role: &str,
    data: PlotData<'_, '_>,
    control: &ControlRows,
    mut convert: impl FnMut(AxisValue, Option<&Unit>, &str) -> Result<T>,
) -> Result<Vec<T>> {
    match quantity {
        QuantityValues::Scalar(value) => {
            let values = control
                .labels
                .iter()
                .map(|label| convert(value.clone(), None, label))
                .collect::<Result<Vec<_>>>()?;
            Ok(values)
        }
        QuantityValues::Vector(values) => {
            let mut out = Vec::with_capacity(control.rows.len());
            for (rows, label) in control.rows.iter().zip(&control.labels) {
                let mut selected = None;
                for &row in rows {
                    let slot = data.row_index(row);
                    let (value, unit) = axis_value_at(values, slot, role, label)?;
                    if let Some((existing, _)) = &selected {
                        if !raw_bits_eq(existing, &value) {
                            return Err(error(format!(
                                "bar {role} for {label} has conflicting values within one cell; supply one consistent value or a keyed entity table"
                            )));
                        }
                    } else {
                        selected = Some((value, unit));
                    }
                }
                let (value, unit) = selected
                    .ok_or_else(|| error(format!("bar {role} for {label} has no source row")))?;
                out.push(convert(value, unit, label)?);
            }
            Ok(out)
        }
        QuantityValues::Keyed(cells) => {
            let (_, lookup) = control
                .keyed_lookup
                .as_ref()
                .ok_or_else(|| error(format!("bar {role} keyed lookup is missing")))?;
            let mut out = Vec::with_capacity(control.keys.len());
            for (parts, label) in control.keys.iter().zip(&control.labels) {
                let row = lookup.get(parts).copied().ok_or_else(|| {
                    error(format!(
                        "bar {role} keyed table is missing the key for {label}"
                    ))
                })?;
                let (value, unit) = cell_value_at(cells.values(), row, role, label)?;
                out.push(convert(value, unit, label)?);
            }
            Ok(out)
        }
        QuantityValues::Matrix(values) => {
            let mut out = Vec::with_capacity(control.rows.len());
            for (rows, label) in control.rows.iter().zip(&control.labels) {
                let slot = rows
                    .first()
                    .map(|row| data.row_index(*row))
                    .ok_or_else(|| error(format!("bar {role} for {label} has no source row")))?;
                let value = array_value_at(values, slot, role, label)?;
                out.push(convert(value, None, label)?);
            }
            Ok(out)
        }
    }
}

fn convert_delta_unit(
    value: f64,
    from: Option<&Unit>,
    to: Option<&Unit>,
    role: &str,
) -> Result<f64> {
    let Some(from) = from else { return Ok(value) };
    let Some(to) = to else {
        return Err(error(format!(
            "bar {role} declares unit {} but the target axis has no matching source unit",
            from.expression()
        )));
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
    role: &str,
) -> Result<f64> {
    let Some(from) = from else { return Ok(value) };
    let Some(to) = to else {
        return Err(error(format!(
            "bar {role} declares unit {} but the value axis has no matching source unit",
            from.expression()
        )));
    };
    if from.same_representation(to) {
        return Ok(value);
    }
    from.converter_to(to)?.convert(value)
}

fn numeric_positive(value: &AxisValue, role: &str, label: &str) -> Result<f64> {
    let &AxisValue::Numeric(value) = value else {
        return Err(error(format!(
            "bar {role} for {label} requires a numeric value"
        )));
    };
    if !value.is_finite() || value <= 0.0 {
        return Err(error(format!(
            "bar {role} for {label} must be finite and greater than zero, got {value}"
        )));
    }
    Ok(value)
}

fn numeric_nonnegative(value: &AxisValue, role: &str, label: &str) -> Result<f64> {
    let &AxisValue::Numeric(value) = value else {
        return Err(error(format!(
            "bar {role} for {label} requires a numeric value"
        )));
    };
    if !value.is_finite() || value < 0.0 {
        return Err(error(format!(
            "bar {role} for {label} must be finite and nonnegative, got {value}"
        )));
    }
    Ok(value)
}

fn duration_positive(value: &AxisValue, role: &str, label: &str) -> Result<i128> {
    let &AxisValue::Duration(value) = value else {
        return Err(error(format!(
            "bar {role} for {label} requires an exact duration"
        )));
    };
    if value.nanoseconds() <= 0 {
        return Err(error(format!(
            "bar {role} for {label} duration must be greater than zero"
        )));
    }
    Ok(value.nanoseconds())
}

fn duration_nonnegative(value: &AxisValue, role: &str, label: &str) -> Result<i128> {
    let &AxisValue::Duration(value) = value else {
        return Err(error(format!(
            "bar {role} for {label} requires an exact duration"
        )));
    };
    if value.nanoseconds() < 0 {
        return Err(error(format!(
            "bar {role} for {label} duration must be nonnegative"
        )));
    }
    Ok(value.nanoseconds())
}

fn resolve_widths(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    control: &ControlRows,
    category_side: usize,
    declaration: Option<&MarkWidth>,
) -> Result<Vec<Option<ResolvedWidth>>> {
    let Some(declaration) = declaration else {
        return Ok(vec![None; control.rows.len()]);
    };
    let unit = declaration.get_unit();
    let axes = position_axis(chart, category_side)?;
    if matches!(unit, WidthUnit::Data | WidthUnit::Duration) {
        if !axes.native {
            return Err(error(format!(
                "bar {} width requires a measured or temporal position axis with native_scale enabled",
                unit.name()
            )));
        }
        match (unit, axes.kind) {
            (WidthUnit::Data, PositionKind::Numeric) | (WidthUnit::Duration, PositionKind::Temporal) => {}
            (WidthUnit::Data, _) => {
                return Err(error(
                    "bar data width requires a native numeric position axis; use duration for exact temporal widths",
                ))
            }
            (WidthUnit::Duration, _) => {
                return Err(error(
                    "bar duration width requires a native date, instant or duration position axis",
                ))
            }
            _ => {}
        }
    }
    let category_unit = axes.source_unit;
    let values = resolve_quantity(
        declaration.get_value(),
        &format!("{} width", unit.name()),
        data,
        control,
        |value, value_unit, label| match unit {
            WidthUnit::Slot => {
                let value = numeric_positive(&value, "slot width", label)?;
                Ok(ResolvedWidth::Slot(value))
            }
            WidthUnit::Px => {
                let value = numeric_positive(&value, "px width", label)?;
                Ok(ResolvedWidth::Px(value))
            }
            WidthUnit::Data => {
                let value = numeric_positive(&value, "data width", label)?;
                let value = convert_delta_unit(value, value_unit, category_unit, "data width")?;
                Ok(ResolvedWidth::Data(value))
            }
            WidthUnit::Duration => {
                let value = duration_positive(&value, "duration width", label)?;
                Ok(ResolvedWidth::Duration(value))
            }
        },
    )?;
    Ok(values.into_iter().map(Some).collect())
}

fn resolve_gaps(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    control: &ControlRows,
    category_side: usize,
) -> Result<Vec<Option<ResolvedGap>>> {
    let Some((unit, declaration)) = chart.bar_spacing_ref().get_gap() else {
        return Ok(vec![None; control.rows.len()]);
    };
    let axes = position_axis(chart, category_side)?;
    if matches!(unit, GapUnit::Data | GapUnit::Duration) {
        if !axes.native {
            return Err(error(format!(
                "bar {} gap requires a measured or temporal position axis with native_scale enabled",
                unit.name()
            )));
        }
        match (unit, axes.kind) {
            (GapUnit::Data, PositionKind::Numeric) | (GapUnit::Duration, PositionKind::Temporal) => {}
            (GapUnit::Data, _) => {
                return Err(error(
                    "bar data gap requires a native numeric position axis; use duration for temporal gaps",
                ))
            }
            (GapUnit::Duration, _) => {
                return Err(error(
                    "bar duration gap requires a native date, instant or duration position axis",
                ))
            }
            _ => {}
        }
    }
    let category_unit = axes.source_unit;
    let values = resolve_quantity(
        declaration,
        &format!("{} gap", unit.name()),
        data,
        control,
        |value, value_unit, label| match unit {
            GapUnit::Fraction => {
                let AxisValue::Numeric(value) = value else {
                    return Err(error(format!(
                        "bar fraction gap for {label} requires a numeric value"
                    )));
                };
                if !value.is_finite() || !(0.0..1.0).contains(&value) {
                    return Err(error(format!(
                        "bar fraction gap for {label} must be finite and in [0, 1), got {value}"
                    )));
                }
                Ok(ResolvedGap::Fraction(value))
            }
            GapUnit::Px => {
                let value = numeric_nonnegative(&value, "px gap", label)?;
                Ok(ResolvedGap::Px(value))
            }
            GapUnit::Data => {
                let value = numeric_nonnegative(&value, "data gap", label)?;
                let value = convert_delta_unit(value, value_unit, category_unit, "data gap")?;
                Ok(ResolvedGap::Data(value))
            }
            GapUnit::Duration => {
                let value = duration_nonnegative(&value, "duration gap", label)?;
                Ok(ResolvedGap::Duration(value))
            }
        },
    )?;
    Ok(values.into_iter().map(Some).collect())
}

fn value_axis_kind(chart: &PlotDescription) -> Result<Option<PositionKind>> {
    let Some(input) = chart.bar_input() else {
        return Ok(None);
    };
    Ok(match &input.source {
        BarSource::Heights { values, .. } => match values {
            AxisValues::Numeric(_) => Some(PositionKind::Numeric),
            AxisValues::Duration(_) => Some(PositionKind::Temporal),
            AxisValues::Date(_) | AxisValues::Instant(_) => {
                return Err(error(
                    "bar heights require a duration delta on a time value axis",
                ))
            }
            AxisValues::Category(_) | AxisValues::Keys(_) => {
                return Err(error("bar heights require numeric or duration values"))
            }
        },
        BarSource::Spans { start, end, .. } => {
            let start_kind = match start {
                AxisValues::Numeric(_) => PositionKind::Numeric,
                AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_) => {
                    PositionKind::Temporal
                }
                AxisValues::Category(_) | AxisValues::Keys(_) => {
                    return Err(error("bar spans require numeric or temporal endpoints"))
                }
            };
            let end_kind = match end {
                AxisValues::Numeric(_) => PositionKind::Numeric,
                AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_) => {
                    PositionKind::Temporal
                }
                AxisValues::Category(_) | AxisValues::Keys(_) => {
                    return Err(error("bar spans require numeric or temporal endpoints"))
                }
            };
            if start_kind != end_kind {
                return Err(error("bar spans require matching start and end axis kinds"));
            }
            Some(start_kind)
        }
        _ => Some(PositionKind::Numeric),
    })
}

fn baseline_kind_matches(kind: PositionKind, value: &AxisValue) -> bool {
    match kind {
        PositionKind::Numeric | PositionKind::Categorical => {
            matches!(value, AxisValue::Numeric(_))
        }
        PositionKind::Temporal => matches!(
            value,
            AxisValue::Date(_) | AxisValue::Instant(_) | AxisValue::Duration(_)
        ),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "constant, vector, matrix and keyed baselines share one resolution pass"
)]
fn resolve_baselines(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    control: &ControlRows,
    value_side: usize,
    declaration: Option<&Baseline>,
    value_kind: PositionKind,
) -> Result<Vec<ResolvedBaseline>> {
    let input = chart.bar_input();
    if input.is_some_and(BarInput::is_spans) && declaration.is_some() {
        return Err(error(
            "bar spans define both directed endpoints; baseline is not accepted",
        ));
    }
    let converter = chart.estimate_converter(value_side)?;
    let source_unit = chart.source_unit(value_side).cloned();
    let temporal = data.resolved_temporal_axis(value_side)?;
    let temporal = temporal.as_ref();
    let default_numeric = || -> Result<Vec<ResolvedBaseline>> {
        let target = converter.as_ref().map_or(Ok(0.0), |map| map.convert(0.0))?;
        Ok(vec![
            ResolvedBaseline::Numeric {
                source: 0.0,
                target,
            };
            control.labels.len()
        ])
    };
    let Some(declaration) = declaration else {
        return match value_kind {
            PositionKind::Numeric => default_numeric(),
            PositionKind::Temporal => {
                let kind = temporal.map(|axis| axis.kind);
                match kind {
                    Some(crate::coordinates::time::TemporalKind::Duration) => {
                        let display = temporal.map_or(Ok(0.0), |axis| axis.to_display(0))?;
                        Ok(vec![
                            ResolvedBaseline::Duration {
                                raw: 0,
                                display,
                            };
                            control.labels.len()
                        ])
                    }
                    Some(
                        crate::coordinates::time::TemporalKind::Date
                        | crate::coordinates::time::TemporalKind::Instant,
                    ) => Err(error(
                        "bar heights on a date or instant value axis require an explicit time baseline; a missing time start is not Unix epoch",
                    )),
                    None => Err(error("bar temporal value axis has no prepared temporal origin")),
                }
            }
            PositionKind::Categorical => Err(error("bar baseline requires a numeric value axis")),
        };
    };
    let convert =
        |value: AxisValue, value_unit: Option<&Unit>, label: &str| -> Result<ResolvedBaseline> {
            if !baseline_kind_matches(value_kind, &value) {
                return Err(error(format!(
                    "bar baseline for {label} does not match the value axis kind"
                )));
            }
            match value {
                AxisValue::Numeric(value) => {
                    if !value.is_finite() {
                        return Err(error(format!("bar baseline for {label} must be finite")));
                    }
                    let source =
                        convert_point_unit(value, value_unit, source_unit.as_ref(), "baseline")?;
                    let target = converter
                        .as_ref()
                        .map_or(Ok(source), |map| map.convert(source))?;
                    Ok(ResolvedBaseline::Numeric { source, target })
                }
                AxisValue::Date(value) => {
                    let axis = temporal.ok_or_else(|| {
                        error("bar date baseline requires a prepared temporal value axis")
                    })?;
                    let raw = i128::from(value.days_since_epoch());
                    Ok(ResolvedBaseline::Date {
                        raw,
                        display: axis.to_display(raw)?,
                    })
                }
                AxisValue::Instant(value) => {
                    let axis = temporal.ok_or_else(|| {
                        error("bar instant baseline requires a prepared temporal value axis")
                    })?;
                    let raw = value.unix_ns();
                    Ok(ResolvedBaseline::Instant {
                        raw,
                        display: axis.to_display(raw)?,
                    })
                }
                AxisValue::Duration(value) => {
                    let axis = temporal.ok_or_else(|| {
                        error("bar duration baseline requires a prepared temporal value axis")
                    })?;
                    let raw = value.nanoseconds();
                    Ok(ResolvedBaseline::Duration {
                        raw,
                        display: axis.to_display(raw)?,
                    })
                }
            }
        };
    if let Some(value) = declaration.get_constant() {
        let resolved = control
            .labels
            .iter()
            .map(|label| convert(value.clone(), None, label))
            .collect::<Result<Vec<_>>>()?;
        Ok(resolved)
    } else if let Some(values) = declaration.get_values() {
        resolve_quantity(values, "baseline", data, control, convert)
    } else {
        Err(error("bar baseline has no constant or values declaration"))
    }
}

fn validate_stacked_baseline(
    prepared: &PreparedBars,
    baselines: &[ResolvedBaseline],
    categories: &[String],
    series: &[String],
) -> Result<()> {
    let mut stacks: HashMap<usize, (ResolvedBaseline, Option<usize>)> = HashMap::new();
    let series_name = |index: Option<usize>| -> String {
        index
            .and_then(|index| series.get(index))
            .cloned()
            .unwrap_or_else(|| "<unqualified>".to_owned())
    };
    for (index, bar) in prepared.bars.iter().enumerate() {
        let baseline = baselines[index];
        if let Some((existing, first_series)) = stacks.get(&bar.category_index) {
            if existing != &baseline {
                let category = categories.get(bar.category_index).map_or_else(
                    || bar.category_index.to_string(),
                    |name| format!("{name:?}"),
                );
                return Err(error(format!(
                    "bar stacked category {category} has conflicting baseline values for series {:?} and {:?}; require one baseline per stack",
                    series_name(*first_series), series_name(bar.series_index)
                )));
            }
        } else {
            stacks.insert(bar.category_index, (baseline, bar.series_index));
        }
    }
    Ok(())
}

fn direct_row_index(
    data: PlotData<'_, '_>,
    bar: &PreparedBar,
    role: &str,
) -> Result<(usize, usize)> {
    let row = bar
        .first_row
        .ok_or_else(|| error(format!("bar {role} entity is missing its source row")))?;
    Ok((row, data.row_index(row)))
}

fn direct_interval(
    input: &BarInput,
    data: PlotData<'_, '_>,
    bar: &PreparedBar,
    end: f64,
    temporal: bool,
    target_unit: Option<&Unit>,
) -> Result<Option<(f64, f64)>> {
    let Some(spec) = input.error_spec() else {
        return Ok(None);
    };
    if temporal {
        return Err(error(
            "temporal bar records require temporal endpoints; numeric error bounds or offsets do not apply",
        ));
    }
    let (local, original) = direct_row_index(data, bar, "error")?;
    let value_at = |values: &crate::NumericValues, role: &str| -> Result<(f64, Option<Unit>)> {
        let value = values.get(original).ok_or_else(|| {
            error(format!(
                "bar {role} is missing row {original} for source row {local}"
            ))
        })?;
        let value = value
            .ok_or_else(|| error(format!("bar {role} contains null at source row {original}")))?;
        if !value.is_finite() {
            return Err(error(format!(
                "bar {role} contains non-finite value at source row {original}"
            )));
        }
        Ok((value, values.get_unit().cloned()))
    };
    match spec {
        BarErrorSpec::Bounds(bounds) => {
            let (lower, lower_unit) = value_at(bounds.lower(), "lower bound")?;
            let (upper, upper_unit) = value_at(bounds.upper(), "upper bound")?;
            let lower = convert_point_unit(
                lower,
                lower_unit.as_ref(),
                target_unit,
                &format!("lower bound at source row {original}"),
            )?;
            let upper = convert_point_unit(
                upper,
                upper_unit.as_ref(),
                target_unit,
                &format!("upper bound at source row {original}"),
            )?;
            if lower > upper {
                return Err(error(format!(
                    "bar bound at source row {original} requires lower <= upper; got {lower} > {upper}"
                )));
            }
            if lower > end || end > upper {
                return Err(error(format!(
                    "bar absolute bounds at source row {original} require lower <= entity endpoint <= upper; got {lower} <= {end} <= {upper}"
                )));
            }
            Ok(Some((lower, upper)))
        }
        BarErrorSpec::Offsets { minus, plus } => {
            let (minus, minus_unit) = value_at(minus, "error minus")?;
            let (plus, plus_unit) = value_at(plus, "error plus")?;
            let minus = convert_delta_unit(
                minus,
                minus_unit.as_ref(),
                target_unit,
                &format!("error minus at source row {original}"),
            )?;
            let plus = convert_delta_unit(
                plus,
                plus_unit.as_ref(),
                target_unit,
                &format!("error plus at source row {original}"),
            )?;
            if minus < 0.0 || plus < 0.0 {
                return Err(error(format!(
                    "bar relative errors at source row {original} must be nonnegative; got minus {minus}, plus {plus}"
                )));
            }
            let (lower, upper) = (end - minus, end + plus);
            if (minus > 0. && lower >= end) || (plus > 0. && upper <= end) {
                return Err(error(format!(
                    "bar error endpoint collapses to center at source row {original}"
                )));
            }
            Ok(Some((lower, upper)))
        }
    }
}

fn temporal_value_at(
    values: &AxisValues,
    index: usize,
    role: &str,
    label: &str,
) -> Result<(crate::coordinates::time::TemporalKind, i128, AxisValue)> {
    let (value, _) = axis_value_at(values, index, role, label)?;
    match value {
        AxisValue::Date(value) => Ok((
            crate::coordinates::time::TemporalKind::Date,
            i128::from(value.days_since_epoch()),
            AxisValue::Date(value),
        )),
        AxisValue::Instant(value) => Ok((
            crate::coordinates::time::TemporalKind::Instant,
            value.unix_ns(),
            AxisValue::Instant(value),
        )),
        AxisValue::Duration(value) => Ok((
            crate::coordinates::time::TemporalKind::Duration,
            value.nanoseconds(),
            AxisValue::Duration(value),
        )),
        AxisValue::Numeric(_) => Err(error(format!(
            "bar {role} for {label} requires exact temporal values"
        ))),
    }
}

fn value_target_unit(chart: &PlotDescription, value_side: usize) -> Option<Unit> {
    chart
        .estimate_unit(value_side)
        .cloned()
        .or_else(|| chart.source_unit(value_side).cloned())
}

#[expect(
    clippy::too_many_lines,
    clippy::single_match_else,
    reason = "numeric and exact temporal height endpoint finalization share one pass"
)]
fn finalize_heights(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    prepared: &mut PreparedBars,
    baselines: &[ResolvedBaseline],
    values: &AxisValues,
    value_side: usize,
) -> Result<()> {
    let temporal_axis = data.resolved_temporal_axis(value_side)?;
    let temporal_axis = temporal_axis.as_ref();
    let target_unit = value_target_unit(chart, value_side);
    let mut temporal = false;
    for (index, bar) in prepared.bars.iter_mut().enumerate() {
        let (local, original) = direct_row_index(data, bar, "height")?;
        let label = format!("bar height row {local}");
        match values {
            AxisValues::Numeric(_) => {
                let (value, value_unit) = axis_value_at(values, original, "height", &label)?;
                let AxisValue::Numeric(height) = value else {
                    unreachable!("numeric axis value")
                };
                let height = convert_delta_unit(
                    height,
                    value_unit,
                    target_unit.as_ref(),
                    &format!("height for source row {original}"),
                )?;
                let ResolvedBaseline::Numeric {
                    target: baseline, ..
                } = baselines[index]
                else {
                    return Err(error(
                        "bar heights require a numeric baseline on a numeric value axis",
                    ));
                };
                let start = baseline;
                let end = baseline + height;
                if !start.is_finite() || !end.is_finite() {
                    return Err(error(format!(
                        "bar height endpoint at source row {original} is not finite"
                    )));
                }
                let interval = direct_interval(
                    chart.bar_input().expect("direct input"),
                    data,
                    bar,
                    end,
                    false,
                    target_unit.as_ref(),
                )?;
                bar.start = start;
                bar.end = end;
                bar.segment = height;
                bar.nonzero = start.partial_cmp(&end) != Some(std::cmp::Ordering::Equal);
                bar.interval = interval;
                if let Some(scientific) = &mut bar.scientific {
                    scientific.value = end;
                }
            }
            _ => {
                temporal = true;
                let axis = temporal_axis.ok_or_else(|| {
                    error("bar temporal heights require a prepared temporal value axis")
                })?;
                let (value_kind, raw, _) = temporal_value_at(values, original, "height", &label)?;
                if value_kind != crate::coordinates::time::TemporalKind::Duration {
                    return Err(error("bar temporal heights require exact duration values"));
                }
                let baseline = baselines[index];
                if let Some(error_spec) = chart.bar_input().and_then(BarInput::error_spec) {
                    let _ = error_spec;
                    return Err(error(
                        "temporal bar heights do not accept numeric error bounds or offsets",
                    ));
                }
                let duration_unit = axis
                    .duration_unit
                    .or_else(|| match values {
                        AxisValues::Duration(values) => Some(values.unit()),
                        _ => None,
                    })
                    .unwrap_or(crate::data::DurationUnit::Nanosecond);
                let (end_display, start_display, endpoint, temporal_endpoints) =
                    match (axis.kind, baseline) {
                        (
                            crate::coordinates::time::TemporalKind::Instant,
                            ResolvedBaseline::Instant { raw: start, .. },
                        ) => {
                            let end = start.checked_add(raw).ok_or_else(|| {
                                error("bar instant height endpoint overflows exact nanoseconds")
                            })?;
                            let mut timestamp = crate::data::Timestamp::from_unix_ns(end)?;
                            if let Some(zone) = axis.default_zone.clone() {
                                timestamp = timestamp.with_zone(Some(zone))?;
                            }
                            (
                                axis.to_display(end)?,
                                axis.to_display(start)?,
                                Some(super::BarEndpoint::Instant(timestamp)),
                                super::TemporalBarEndpoints::Instant {
                                    start_ns: start,
                                    end_ns: end,
                                    zone: axis.default_zone.clone(),
                                },
                            )
                        }
                        (
                            crate::coordinates::time::TemporalKind::Duration,
                            ResolvedBaseline::Duration { raw: start, .. },
                        ) => {
                            let end = start.checked_add(raw).ok_or_else(|| {
                                error("bar duration height endpoint overflows exact nanoseconds")
                            })?;
                            (
                                axis.to_display(end)?,
                                axis.to_display(start)?,
                                Some(super::BarEndpoint::Duration(
                                    crate::data::Duration::from_nanos(end),
                                    duration_unit,
                                )),
                                super::TemporalBarEndpoints::Duration {
                                    start_ns: start,
                                    end_ns: end,
                                    unit: duration_unit,
                                },
                            )
                        }
                        (
                            crate::coordinates::time::TemporalKind::Date,
                            ResolvedBaseline::Date { raw: start, .. },
                        ) => {
                            let day_ns: i128 = 86_400_000_000_000;
                            let start_display = axis.to_display(start)?;
                            if raw % day_ns == 0 {
                                let days = raw / day_ns;
                                let end = start.checked_add(days).ok_or_else(|| {
                                    error("bar date height endpoint overflows exact days")
                                })?;
                                let day = i64::try_from(end).map_err(|_| {
                                    error("bar date height endpoint exceeds exact calendar range")
                                })?;
                                let end_date = crate::data::Date::from_days_since_epoch(day)?;
                                (
                                    axis.to_display(end)?,
                                    start_display,
                                    Some(super::BarEndpoint::Date(end_date)),
                                    super::TemporalBarEndpoints::Date {
                                        start_days: start,
                                        end_days: Some(end),
                                    },
                                )
                            } else {
                                use num_bigint::{BigInt, BigUint};
                                let offset = crate::numeric::binary::signed_ratio(
                                    BigInt::from(raw),
                                    BigUint::from(day_ns.unsigned_abs())
                                        * BigUint::from(axis.divisor),
                                )?;
                                (
                                    start_display + offset,
                                    start_display,
                                    None,
                                    super::TemporalBarEndpoints::Date {
                                        start_days: start,
                                        end_days: None,
                                    },
                                )
                            }
                        }
                        _ => {
                            return Err(error(
                                "bar temporal height baseline kind must match the value axis",
                            ))
                        }
                    };
                bar.start = start_display;
                bar.end = end_display;
                bar.segment = end_display - start_display;
                bar.temporal_segment =
                    Some((crate::data::Duration::from_nanos(raw), duration_unit));
                bar.temporal_endpoints = Some(temporal_endpoints);
                bar.nonzero =
                    start_display.partial_cmp(&end_display) != Some(std::cmp::Ordering::Equal);
                bar.interval = None;
                if let Some(scientific) = &mut bar.scientific {
                    scientific.value = end_display;
                    scientific.endpoint = endpoint;
                }
            }
        }
    }
    let _ = temporal;
    prepared.value_range = super::value_range(&prepared.bars)?;
    Ok(())
}

#[expect(
    clippy::single_match_else,
    clippy::too_many_lines,
    reason = "numeric and temporal span endpoint finalization share one pass"
)]
fn finalize_spans(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    prepared: &mut PreparedBars,
    start: &AxisValues,
    end: &AxisValues,
    value_side: usize,
) -> Result<()> {
    let temporal_axis = data.resolved_temporal_axis(value_side)?;
    let temporal_axis = temporal_axis.as_ref();
    let target_unit = value_target_unit(chart, value_side);
    for bar in &mut prepared.bars {
        let (local, original) = direct_row_index(data, bar, "span")?;
        let label = format!("bar span row {local}");
        match (start, end) {
            (AxisValues::Numeric(_), AxisValues::Numeric(_)) => {
                let (start_value, start_unit) =
                    axis_value_at(start, original, "span start", &label)?;
                let (end_value, end_unit) = axis_value_at(end, original, "span end", &label)?;
                let (AxisValue::Numeric(start_value), AxisValue::Numeric(end_value)) =
                    (start_value, end_value)
                else {
                    unreachable!("numeric span endpoints")
                };
                if !start_value.is_finite() || !end_value.is_finite() {
                    return Err(error(format!(
                        "bar span endpoints at source row {original} must be finite"
                    )));
                }
                let start_value = convert_point_unit(
                    start_value,
                    start_unit,
                    target_unit.as_ref(),
                    &format!("span start at source row {original}"),
                )?;
                let end_value = convert_point_unit(
                    end_value,
                    end_unit,
                    target_unit.as_ref(),
                    &format!("span end at source row {original}"),
                )?;
                let interval = direct_interval(
                    chart.bar_input().expect("direct input"),
                    data,
                    bar,
                    end_value,
                    false,
                    target_unit.as_ref(),
                )?;
                let needs_segment = chart.bar_labels_spec().is_some_and(|spec| {
                    spec.get_text().is_none()
                        && spec.get_value() == Some(crate::spec::BarLabelValue::Segment)
                });
                let segment = if needs_segment {
                    if let Some((AxisValues::Numeric(src_start), AxisValues::Numeric(src_end))) =
                        chart
                            .payload
                            .original_bar_input()
                            .and_then(BarInput::spans_values)
                    {
                        if let (Some(Some(s0)), Some(Some(e0))) =
                            (src_start.get(original), src_end.get(original))
                        {
                            let s_unit = src_start
                                .get_unit()
                                .or_else(|| chart.source_unit(value_side));
                            let e_unit =
                                src_end.get_unit().or_else(|| chart.source_unit(value_side));
                            let same_source = match (s_unit, e_unit) {
                                (Some(a), Some(b)) => a.same_representation(b),
                                (None, None) => true,
                                _ => false,
                            };
                            if same_source {
                                let raw_delta = e0 - s0;
                                if let (Some(from), Some(to)) = (s_unit, target_unit.as_ref()) {
                                    if raw_delta.is_finite() {
                                        if let (Ok(fd), Ok(td)) =
                                            (from.difference(), to.difference())
                                        {
                                            if let Ok(conv) = fd.converter_to(&td) {
                                                conv.convert(raw_delta)?
                                            } else {
                                                end_value - start_value
                                            }
                                        } else {
                                            end_value - start_value
                                        }
                                    } else {
                                        end_value - start_value
                                    }
                                } else {
                                    end_value - start_value
                                }
                            } else {
                                // Endpoints have different source representations: subtract only
                                // after both have been converted to the shared target unit.
                                end_value - start_value
                            }
                        } else {
                            end_value - start_value
                        }
                    } else {
                        end_value - start_value
                    }
                } else {
                    end_value - start_value
                };
                bar.start = start_value;
                bar.end = end_value;
                bar.segment = segment;
                bar.nonzero =
                    start_value.partial_cmp(&end_value) != Some(std::cmp::Ordering::Equal);
                bar.interval = interval;
                if let Some(scientific) = &mut bar.scientific {
                    scientific.value = end_value;
                }
            }
            _ => {
                let axis = temporal_axis.ok_or_else(|| {
                    error("bar temporal spans require a prepared temporal value axis")
                })?;
                let (start_kind, start_raw, start_value) =
                    temporal_value_at(start, original, "span start", &label)?;
                let (end_kind, end_raw, end_value) =
                    temporal_value_at(end, original, "span end", &label)?;
                if start_kind != end_kind || start_kind != axis.kind {
                    return Err(error(
                        "bar span start and end must share the value axis temporal kind",
                    ));
                }
                if let Some(error_spec) = chart.bar_input().and_then(BarInput::error_spec) {
                    let _ = error_spec;
                    return Err(error(
                        "temporal bar spans do not accept numeric error bounds or offsets",
                    ));
                }
                let duration_unit = axis
                    .duration_unit
                    .or_else(|| match end {
                        AxisValues::Duration(values) => Some(values.unit()),
                        _ => None,
                    })
                    .unwrap_or(crate::data::DurationUnit::Nanosecond);
                let start_zone = match &start_value {
                    AxisValue::Instant(ts) => ts.zone().cloned(),
                    _ => None,
                };
                let (endpoint, temporal_endpoints) = match end_value {
                    AxisValue::Date(value) => (
                        super::BarEndpoint::Date(value),
                        super::TemporalBarEndpoints::Date {
                            start_days: start_raw,
                            end_days: Some(end_raw),
                        },
                    ),
                    AxisValue::Instant(value) => {
                        let zone = value
                            .zone()
                            .cloned()
                            .or(start_zone)
                            .or_else(|| axis.default_zone.clone());
                        (
                            super::BarEndpoint::Instant(value),
                            super::TemporalBarEndpoints::Instant {
                                start_ns: start_raw,
                                end_ns: end_raw,
                                zone,
                            },
                        )
                    }
                    AxisValue::Duration(value) => (
                        super::BarEndpoint::Duration(value, duration_unit),
                        super::TemporalBarEndpoints::Duration {
                            start_ns: start_raw,
                            end_ns: end_raw,
                            unit: duration_unit,
                        },
                    ),
                    AxisValue::Numeric(_) => unreachable!("temporal span endpoint"),
                };
                bar.start = axis.to_display(start_raw)?;
                bar.end = axis.to_display(end_raw)?;
                bar.segment = bar.end - bar.start;
                let span_ns = match axis.kind {
                    crate::coordinates::time::TemporalKind::Date => end_raw
                        .checked_sub(start_raw)
                        .and_then(|days| days.checked_mul(86_400_000_000_000)),
                    crate::coordinates::time::TemporalKind::Instant
                    | crate::coordinates::time::TemporalKind::Duration => {
                        end_raw.checked_sub(start_raw)
                    }
                };
                bar.temporal_segment =
                    span_ns.map(|ns| (crate::data::Duration::from_nanos(ns), duration_unit));
                bar.temporal_endpoints = Some(temporal_endpoints);
                bar.nonzero = bar.start.partial_cmp(&bar.end) != Some(std::cmp::Ordering::Equal);
                bar.interval = None;
                if let Some(scientific) = &mut bar.scientific {
                    scientific.value = bar.end;
                    scientific.endpoint = Some(endpoint);
                }
            }
        }
    }
    prepared.value_range = super::value_range(&prepared.bars)?;
    Ok(())
}

pub(crate) struct ExtentContext<'a, 'p> {
    pub(crate) chart: &'a PlotDescription,
    pub(crate) data: PlotData<'a, 'p>,
    pub(crate) categories: &'a [String],
    pub(crate) series: &'a [String],
    pub(crate) category_column: &'a crate::CategoryValues,
    pub(crate) series_column: Option<&'a crate::CategoryValues>,
    pub(crate) facet_identity: &'a crate::stats::cell::FacetIdentity,
}

#[expect(
    clippy::too_many_lines,
    reason = "one preparation pass resolves all entity controls and endpoints"
)]
pub(crate) fn resolve(ctx: &ExtentContext<'_, '_>, prepared: &mut PreparedBars) -> Result<()> {
    let chart = ctx.chart;
    let mode = crate::plots::bar_data::mode(chart);
    let horizontal = matches!(
        chart.kind(),
        crate::plots::PlotKind::HorizontalBar | crate::plots::PlotKind::StackedHorizontalBar
    );
    let category_side = usize::from(horizontal);
    let value_side = 1 - category_side;
    if let (Some(matrix), Some(QuantityValues::Matrix(crate::data::ArrayValues::F64D2(base)))) = (
        chart.bar_input().and_then(BarInput::matrix),
        chart.bar_baseline_spec().and_then(Baseline::get_values),
    ) {
        matrix.check_shape("baseline", base)?;
    }
    let width_decl = chart.bar_width_spec().cloned();
    let keyed_width = width_decl
        .as_ref()
        .and_then(|width| width.get_value().get_keyed());
    let keyed_gap = chart
        .bar_spacing_ref()
        .get_gap()
        .and_then(|(_, value)| value.get_keyed());
    let keyed_baseline = chart
        .bar_baseline_spec()
        .and_then(Baseline::get_values)
        .and_then(QuantityValues::get_keyed);

    // Reuse one entity-key pass for whichever declaration actually needs it.
    let entity_control = |role: &str, keyed: Option<&CellValues>| -> Result<ControlRows> {
        control_rows(
            chart,
            ctx.data,
            prepared,
            ctx.categories,
            ctx.series,
            ctx.category_column,
            ctx.series_column,
            ctx.facet_identity,
            role,
            keyed,
        )
    };
    let widths = if width_decl.is_some() {
        let control = entity_control("width", keyed_width)?;
        resolve_widths(
            chart,
            ctx.data,
            &control,
            category_side,
            width_decl.as_ref(),
        )?
    } else {
        vec![None; prepared.bars.len()]
    };
    let gaps = if chart.bar_spacing_ref().get_gap().is_some() {
        let control = entity_control("gap", keyed_gap)?;
        resolve_gaps(chart, ctx.data, &control, category_side)?
    } else {
        vec![None; prepared.bars.len()]
    };
    let value_kind = value_axis_kind(chart)?.unwrap_or(PositionKind::Numeric);
    let baseline_control = if chart.bar_baseline_spec().is_some() {
        Some(entity_control("baseline", keyed_baseline)?)
    } else {
        None
    };
    let baselines = if chart.bar_input().is_some_and(BarInput::is_spans) {
        if chart.bar_baseline_spec().is_some() {
            return Err(error(
                "bar spans define both directed endpoints; baseline is not accepted",
            ));
        }
        Vec::new()
    } else {
        let control = baseline_control.unwrap_or_else(|| ControlRows {
            rows: Vec::new(),
            keys: Vec::new(),
            labels: vec![String::new(); prepared.bars.len()],
            keyed_lookup: None,
        });
        resolve_baselines(
            chart,
            ctx.data,
            &control,
            value_side,
            chart.bar_baseline_spec(),
            value_kind,
        )?
    };
    if mode == BarMode::Stacked {
        validate_stacked_baseline(prepared, &baselines, ctx.categories, ctx.series)?;
    }
    let value_scale = if value_side == 0 {
        chart.x_axis_spec().scale.clone()
    } else {
        chart.y_axis_spec().scale.clone()
    };
    for baseline in &baselines {
        if let ResolvedBaseline::Numeric { source, target } = *baseline {
            if value_scale.forward(target).is_err() {
                return Err(error(format!(
                    "bar baseline {source} (display {target}) is not valid on the value-axis scale {value_scale:?}; use a positive baseline or a linear axis"
                )));
            }
        }
    }
    let edited_width = crate::elements::primary_emit::resolve_bar_width_override(chart)
        .map(ResolvedWidth::AxisSlot);
    for (index, bar) in prepared.bars.iter_mut().enumerate() {
        bar.width = edited_width.or(widths[index]);
        bar.gap = gaps[index];
        bar.baseline = baselines.get(index).copied();
    }
    if let Some(input) = chart.bar_input() {
        match &input.source {
            BarSource::Heights { values, .. } => {
                finalize_heights(chart, ctx.data, prepared, &baselines, values, value_side)?;
            }
            BarSource::Spans { start, end, .. } => {
                finalize_spans(chart, ctx.data, prepared, start, end, value_side)?;
            }
            BarSource::Estimates { error: Some(_), .. } if input.matrix().is_some() => {
                let unit = value_target_unit(chart, value_side);
                for bar in &mut prepared.bars {
                    bar.interval =
                        direct_interval(input, ctx.data, bar, bar.end, false, unit.as_ref())?;
                }
            }
            BarSource::Samples { .. }
            | BarSource::Estimates { .. }
            | BarSource::Intervals { .. }
            | BarSource::Counts { .. } => {}
        }
    }
    Ok(())
}

/// Whether a bound per-entity control needs all contributing source rows.
pub(crate) fn needs_source_members(chart: &PlotDescription) -> bool {
    let quantity = |value: &QuantityValues| {
        matches!(value, QuantityValues::Vector(_) | QuantityValues::Matrix(_))
    };
    chart
        .bar_width_spec()
        .is_some_and(|width| quantity(width.get_value()))
        || chart
            .bar_spacing_ref()
            .get_gap()
            .is_some_and(|(_, value)| quantity(value))
        || chart
            .bar_baseline_spec()
            .and_then(Baseline::get_values)
            .is_some_and(quantity)
}
