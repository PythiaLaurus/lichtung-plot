//! Native table rows and exact named-column captures.

use lichtung_plot::{
    data::{Date, Duration, ExactInteger, LocalTimestamp, RawKey, Timestamp},
    kind,
    plots::{CellValue, TableColumn, TimeOfDay},
    Plot,
};
use polars_core::prelude::DataType;
use pyo3::exceptions::{PyMemoryError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyModule};

use super::array::{self, Role, Scratch};
use super::binding::Source;
use super::{pandas, Config, Origin, Prepared};

fn reserve<T>(values: &mut Vec<T>, length: usize) -> PyResult<()> {
    values
        .try_reserve_exact(length)
        .map_err(|error| PyMemoryError::new_err(error.to_string()))
}

/// Snapshot all row entries before converting any scalar, then construct the
/// exact native rectangular table.
pub(crate) fn rows(value: &Bound<'_, PyAny>) -> PyResult<Plot<kind::Table>> {
    let raw_rows = super::entries(value, "table rows")?;
    let mut snapshots = Vec::new();
    reserve(&mut snapshots, raw_rows.len())?;
    for (index, row) in raw_rows.iter().enumerate() {
        snapshots.push(super::entries(row, &format!("table row {index}"))?);
    }
    let mut rows = Vec::new();
    reserve(&mut rows, snapshots.len())?;
    for row in &snapshots {
        let mut cells = Vec::new();
        reserve(&mut cells, row.len())?;
        for item in row {
            cells.push(crate::values::table::cell_from_python(item)?);
        }
        rows.push(cells);
    }
    Plot::table(rows).map_err(crate::native_error)
}

fn key_label(py: Python<'_>, key: &RawKey) -> String {
    crate::values::data::key_object(py, key)
        .ok()
        .and_then(|object| object.bind(py).str().ok())
        .and_then(|text| text.extract::<String>().ok())
        .unwrap_or_else(|| format!("{key:?}"))
}

fn unsupported_column(py: Python<'_>, key: &RawKey, dtype: &str) -> PyErr {
    crate::data_error(format!(
        "table column {}: unsupported dtype {dtype}",
        key_label(py, key)
    ))
}

// Preserve exceptions raised by Python code. Only annotate conversion
// errors produced by the bridge itself with the field and logical dtype.
fn column_error(py: Python<'_>, key: &RawKey, dtype: &str, error: PyErr) -> PyErr {
    if error.traceback(py).is_none()
        && (error.is_instance_of::<PyTypeError>(py) || error.is_instance_of::<PyValueError>(py))
    {
        crate::data_error(format!(
            "table column {}: unsupported dtype {dtype}: {}",
            key_label(py, key),
            error.value(py)
        ))
    } else {
        error
    }
}

fn nan_float(value: &Bound<'_, PyAny>) -> PyResult<Option<f64>> {
    if value.is_instance_of::<pyo3::types::PyFloat>()
        || crate::input::instance(value, "numpy", "floating")?
    {
        let number = value.extract::<f64>()?;
        if number.is_nan() {
            return Ok(Some(number));
        }
    }
    Ok(None)
}

fn temporal_unit(dtype: &str) -> Option<String> {
    let start = dtype.find('[')?;
    let inside = &dtype[start + 1..];
    let token = inside.split([',', ']']).next()?.trim();
    match token {
        "ns" | "us" | "ms" | "s" | "m" | "h" | "D" | "W" => Some(if token == "D" {
            "d".to_owned()
        } else if token == "W" {
            "w".to_owned()
        } else {
            token.to_owned()
        }),
        _ => None,
    }
}

fn scratch_values(scratch: &Scratch, category: bool) -> Vec<CellValue> {
    macro_rules! integer {
        ($array:expr) => {
            $array
                .column(0)
                .iter()
                .map(|value| match value {
                    None => CellValue::Missing,
                    Some(value) => CellValue::Integer(ExactInteger::from(*value)),
                })
                .collect()
        };
    }
    macro_rules! text {
        ($array:expr) => {
            $array
                .column(0)
                .iter()
                .map(|value| match value {
                    None => CellValue::Missing,
                    Some(value) if category => CellValue::Category(RawKey::String(value.clone())),
                    Some(value) => CellValue::Text(value.clone()),
                })
                .collect()
        };
    }
    match scratch {
        Scratch::Measured(values, _) => scratch_values(values, category),
        Scratch::I8(values) => integer!(values),
        Scratch::I16(values) => integer!(values),
        Scratch::I32(values) => integer!(values),
        Scratch::I64(values) => integer!(values),
        Scratch::I128(values) => integer!(values),
        Scratch::U8(values) => integer!(values),
        Scratch::U16(values) => integer!(values),
        Scratch::U32(values) => integer!(values),
        Scratch::U64(values) => integer!(values),
        Scratch::U128(values) => integer!(values),
        Scratch::F32(values) => values
            .column(0)
            .iter()
            .map(|value| {
                value.map_or(CellValue::Missing, |value| {
                    CellValue::Float(f64::from(value))
                })
            })
            .collect(),
        Scratch::F64(values) => values
            .column(0)
            .iter()
            .map(|value| value.map_or(CellValue::Missing, CellValue::Float))
            .collect(),
        Scratch::Bool(values) => values
            .column(0)
            .iter()
            .map(|value| value.map_or(CellValue::Missing, CellValue::Boolean))
            .collect(),
        Scratch::String(values) => text!(values),
    }
}

fn object_values(
    py: Python<'_>,
    series: &Bound<'_, PyAny>,
    rows: usize,
    category: bool,
    key: &RawKey,
    dtype_str: &str,
) -> PyResult<Vec<CellValue>> {
    let pd = PyModule::import(py, "pandas")?;
    let np = PyModule::import(py, "numpy")?;
    let array = series.getattr("array")?;
    let mask = array.call_method0("isna")?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("dtype", np.getattr("object_")?)?;
    kwargs.set_item("copy", true)?;
    if category {
        kwargs.set_item("na_value", pd.getattr("NA")?)?;
    }
    let payload = array.call_method("to_numpy", (), Some(&kwargs))?;
    let payload = array::list_payload(&payload)?;
    let missing = array::missing(&mask, &[rows])?;
    if payload.len() != rows || missing.len() != rows {
        return Err(crate::data_error("pandas table column length changed"));
    }
    let mut values = Vec::new();
    reserve(&mut values, rows)?;
    for (value, missing) in payload.iter().zip(missing) {
        if missing {
            if !category {
                if let Some(number) = nan_float(value)? {
                    values.push(CellValue::Float(number));
                    continue;
                }
            }
            values.push(CellValue::Missing);
        } else if category {
            let key = crate::values::data::capture_key(value)
                .map_err(|error| column_error(py, key, dtype_str, error))?;
            values.push(CellValue::Category(key));
        } else {
            let cell = crate::values::table::cell_value_from_python(value)
                .map_err(|error| column_error(py, key, dtype_str, error))?;
            values.push(cell);
        }
    }
    Ok(values)
}

enum SourceUnit {
    Label(String),
    Resolved(lichtung_plot::units::Unit),
    Time(lichtung_plot::data::CfTimeReference),
}

type CapturedColumn = (Vec<CellValue>, String, Option<SourceUnit>);

fn pandas_column(
    py: Python<'_>,
    series: &Bound<'_, PyAny>,
    key: &RawKey,
) -> PyResult<CapturedColumn> {
    let rows = series.len()?;
    let dtype = series.getattr("dtype")?;
    let dtype_str: String = dtype.str()?.extract()?;
    let pd = PyModule::import(py, "pandas")?;
    let np = PyModule::import(py, "numpy")?;
    let category = dtype.get_type().is(&pd.getattr("CategoricalDtype")?);
    let api_types = pd.getattr("api")?.getattr("types")?;
    let datetime = api_types
        .call_method1("is_datetime64_any_dtype", (&dtype,))?
        .extract::<bool>()?;
    let timedelta = api_types
        .call_method1("is_timedelta64_dtype", (&dtype,))?
        .extract::<bool>()?;
    let values;
    let mut unit = None;
    if category {
        values = object_values(py, series, rows, true, key, &dtype_str)?;
    } else if datetime || timedelta {
        let mut out = Vec::new();
        reserve(&mut out, rows)?;
        for item in series.try_iter()? {
            let item = item?;
            if pd.call_method1("isna", (&item,))?.extract::<bool>()? {
                out.push(CellValue::Missing);
                continue;
            }
            match crate::values::data::capture_key(&item)? {
                RawKey::Instant(value) => out.push(CellValue::Instant(value)),
                RawKey::LocalTimestamp(value) => {
                    out.push(CellValue::LocalTimestamp(value));
                }
                RawKey::Duration(value) => out.push(CellValue::Duration(value)),
                _ => return Err(unsupported_column(py, key, &dtype_str)),
            }
        }
        values = out;
        unit = temporal_unit(&dtype_str).map(SourceUnit::Label);
    } else if dtype.is_instance(&np.getattr("dtype")?)? {
        let kind: String = dtype.getattr("kind")?.extract()?;
        match kind.as_str() {
            "i" | "u" | "f" | "b" | "U" => {
                if pandas::logical_dtype(&dtype)?.is_none() {
                    return Err(unsupported_column(py, key, &dtype_str));
                }
                let scratch = pandas::series_values(series, Role::Numeric)?;
                values = scratch_values(&scratch, false);
            }
            "O" => {
                values = object_values(py, series, rows, false, key, &dtype_str)?;
            }
            _ => return Err(unsupported_column(py, key, &dtype_str)),
        }
    } else if pandas::logical_dtype(&dtype)?.is_some() {
        let scratch = pandas::series_values(series, Role::Numeric)?;
        unit = scratch.unit().cloned().map(SourceUnit::Resolved);
        values = scratch_values(&scratch, false);
    } else {
        return Err(unsupported_column(py, key, &dtype_str));
    }
    if values.len() != rows || series.len()? != rows || !series.getattr("dtype")?.eq(&dtype)? {
        return Err(crate::data_error(
            "pandas table column changed during preparation",
        ));
    }
    Ok((values, dtype_str, unit))
}

fn polars_dtype_is(py: Python<'_>, dtype: &Bound<'_, PyAny>, name: &str) -> PyResult<bool> {
    let pl = PyModule::import(py, "polars")?;
    let class = pl.getattr(name)?;
    Ok(dtype.eq(&class)? || dtype.is_instance(&class)?)
}

fn physical_list(series: &Bound<'_, PyAny>) -> PyResult<Vec<Option<Py<PyAny>>>> {
    let physical = series.call_method0("to_physical")?;
    let list = physical.call_method0("to_list")?.cast_into::<PyList>()?;
    list.iter()
        .map(|item| {
            if item.is_none() {
                Ok(None)
            } else {
                Ok(Some(item.unbind()))
            }
        })
        .collect::<PyResult<Vec<_>>>()
}

fn local_from_ns(ns: i128) -> lichtung_plot::Result<LocalTimestamp> {
    const DAY_NS: i128 = 86_400_000_000_000;
    let days = i64::try_from(ns.div_euclid(DAY_NS))
        .map_err(|_| lichtung_plot::Error::Data("local timestamp day overflow".into()))?;
    let date = Date::from_days_since_epoch(days)?;
    let remaining = ns.rem_euclid(DAY_NS);
    let seconds = u64::try_from(remaining / 1_000_000_000)
        .map_err(|_| lichtung_plot::Error::Data("local timestamp overflow".into()))?;
    let nanos = u32::try_from(remaining % 1_000_000_000)
        .map_err(|_| lichtung_plot::Error::Data("local timestamp overflow".into()))?;
    let hour = u8::try_from(seconds / 3600)
        .map_err(|_| lichtung_plot::Error::Data("local timestamp overflow".into()))?;
    let minute = u8::try_from(seconds / 60 % 60)
        .map_err(|_| lichtung_plot::Error::Data("local timestamp overflow".into()))?;
    let second = u8::try_from(seconds % 60)
        .map_err(|_| lichtung_plot::Error::Data("local timestamp overflow".into()))?;
    LocalTimestamp::new(date, hour, minute, second, nanos)
}

#[expect(
    clippy::too_many_lines,
    reason = "one exhaustive Polars dtype and exact scalar bridge"
)]
fn polars_column(
    py: Python<'_>,
    series: &Bound<'_, PyAny>,
    key: &RawKey,
) -> PyResult<CapturedColumn> {
    let rows = series.len()?;
    let dtype = series.getattr("dtype")?;
    let dtype_str: String = dtype.str()?.extract()?;
    let values;
    let mut unit = None;
    if polars_dtype_is(py, &dtype, "Duration")? {
        let unit_str: String = dtype.getattr("time_unit")?.extract()?;
        let multiplier: i128 = match unit_str.as_str() {
            "ns" => 1,
            "us" => 1_000,
            "ms" => 1_000_000,
            _ => return Err(unsupported_column(py, key, &dtype_str)),
        };
        let raw = physical_list(series)?;
        let mut out = Vec::new();
        reserve(&mut out, rows)?;
        for item in raw {
            match item {
                None => out.push(CellValue::Missing),
                Some(item) => {
                    let item = item.bind(py);
                    if !item.is_instance_of::<pyo3::types::PyInt>() {
                        return Err(unsupported_column(py, key, &dtype_str));
                    }
                    let ticks: i64 = item.extract()?;
                    let ns = i128::from(ticks)
                        .checked_mul(multiplier)
                        .ok_or_else(|| crate::data_error("Polars duration overflow"))?;
                    out.push(CellValue::Duration(Duration::from_nanos(ns)));
                }
            }
        }
        values = out;
        unit = Some(SourceUnit::Label(unit_str));
    } else if polars_dtype_is(py, &dtype, "Datetime")? {
        let unit_str: String = dtype.getattr("time_unit")?.extract()?;
        let multiplier: i128 = match unit_str.as_str() {
            "ns" => 1,
            "us" => 1_000,
            "ms" => 1_000_000,
            _ => return Err(unsupported_column(py, key, &dtype_str)),
        };
        let zone = dtype.getattr("time_zone")?;
        let zone = if zone.is_none() {
            None
        } else {
            let name: String = zone.extract()?;
            Some(super::columns::parse_tz_name(&name)?)
        };
        let raw = physical_list(series)?;
        let mut out = Vec::new();
        reserve(&mut out, rows)?;
        for item in raw {
            match item {
                None => out.push(CellValue::Missing),
                Some(item) => {
                    let item = item.bind(py);
                    if !item.is_instance_of::<pyo3::types::PyInt>() {
                        return Err(unsupported_column(py, key, &dtype_str));
                    }
                    let ticks: i64 = item.extract()?;
                    let ns = i128::from(ticks)
                        .checked_mul(multiplier)
                        .ok_or_else(|| crate::data_error("Polars datetime overflow"))?;
                    if let Some(zone) = &zone {
                        let timestamp = Timestamp::from_unix_ns(ns)
                            .and_then(|value| value.with_zone(Some(zone.clone())))
                            .map_err(crate::native_error)?;
                        out.push(CellValue::Instant(timestamp));
                    } else {
                        out.push(CellValue::LocalTimestamp(
                            local_from_ns(ns).map_err(crate::native_error)?,
                        ));
                    }
                }
            }
        }
        values = out;
        unit = Some(SourceUnit::Label(unit_str));
    } else if polars_dtype_is(py, &dtype, "Date")? {
        let raw = physical_list(series)?;
        let mut out = Vec::new();
        reserve(&mut out, rows)?;
        for item in raw {
            match item {
                None => out.push(CellValue::Missing),
                Some(item) => {
                    let item = item.bind(py);
                    if !item.is_instance_of::<pyo3::types::PyInt>() {
                        return Err(unsupported_column(py, key, &dtype_str));
                    }
                    let days: i64 = item.extract()?;
                    out.push(CellValue::Date(
                        Date::from_days_since_epoch(days).map_err(crate::native_error)?,
                    ));
                }
            }
        }
        values = out;
    } else if polars_dtype_is(py, &dtype, "Time")? {
        let raw = physical_list(series)?;
        let mut out = Vec::new();
        reserve(&mut out, rows)?;
        for item in raw {
            match item {
                None => out.push(CellValue::Missing),
                Some(item) => {
                    let item = item.bind(py);
                    if !item.is_instance_of::<pyo3::types::PyInt>() {
                        return Err(unsupported_column(py, key, &dtype_str));
                    }
                    let nanos: i64 = item.extract()?;
                    let nanos = u64::try_from(nanos)
                        .map_err(|_| crate::data_error("Polars time of day is negative"))?;
                    out.push(CellValue::Time(
                        TimeOfDay::from_nanos(nanos).map_err(crate::native_error)?,
                    ));
                }
            }
        }
        values = out;
    } else if polars_dtype_is(py, &dtype, "Decimal")? {
        let scale: i32 = dtype.getattr("scale")?.extract()?;
        let raw = physical_list(series)?;
        let mut out = Vec::new();
        reserve(&mut out, rows)?;
        for item in raw {
            match item {
                None => out.push(CellValue::Missing),
                Some(item) => {
                    let item = item.bind(py);
                    out.push(CellValue::Decimal {
                        coefficient: crate::values::data::exact_integer(item)?,
                        scale,
                    });
                }
            }
        }
        values = out;
    } else {
        let column = super::polars::import_series(series, "table").map_err(|error| {
            if error.traceback(py).is_none() && error.is_instance_of::<PyTypeError>(py) {
                unsupported_column(py, key, &dtype_str)
            } else {
                error
            }
        })?;
        let category = matches!(
            column.dtype(),
            DataType::Categorical(..) | DataType::Enum(..)
        );
        let scratch = array::from_polars(&column, Role::Numeric)?;
        values = scratch_values(&scratch, category);
    }
    if values.len() != rows || series.len()? != rows || !series.getattr("dtype")?.eq(&dtype)? {
        return Err(crate::data_error(
            "Polars table column changed during preparation",
        ));
    }
    Ok((values, dtype_str, unit))
}

fn numpy_temporal_column(
    py: Python<'_>,
    data: &Bound<'_, PyAny>,
    index: usize,
    key: &RawKey,
    dtype: &Bound<'_, PyAny>,
    dtype_str: &str,
    datetime: bool,
) -> PyResult<CapturedColumn> {
    let np = PyModule::import(py, "numpy")?;
    let info = np.call_method1("datetime_data", (dtype,))?;
    let unit: String = info.get_item(0)?.extract()?;
    let step: i128 = info.get_item(1)?.extract()?;
    let order: String = dtype.getattr("byteorder")?.extract()?;
    let column = array::single_column(data, index)?;
    let view = column.call_method1("view", (format!("{order}i8"),))?;
    let (Scratch::I64(ints), 2) = array::numpy(&view)? else {
        return Err(unsupported_column(py, key, dtype_str));
    };
    let mut values = Vec::new();
    reserve(&mut values, ints.shape()[0])?;
    if datetime {
        let (date_unit, multiplier, unit_name): (bool, i128, &str) = match unit.as_str() {
            "W" => (true, 7, "w"),
            "D" => (true, 1, "d"),
            "h" => (false, 3_600_000_000_000, "h"),
            "m" => (false, 60_000_000_000, "m"),
            "s" => (false, 1_000_000_000, "s"),
            "ms" => (false, 1_000_000, "ms"),
            "us" => (false, 1_000, "us"),
            "ns" => (false, 1, "ns"),
            _ => return Err(unsupported_column(py, key, dtype_str)),
        };
        for raw in ints.column(0) {
            let Some(raw) = raw.filter(|&value| value != i64::MIN) else {
                values.push(CellValue::Missing);
                continue;
            };
            let ticks = i128::from(raw)
                .checked_mul(step)
                .ok_or_else(|| crate::data_error("NumPy datetime64 overflow"))?;
            if date_unit {
                let days = ticks
                    .checked_mul(multiplier)
                    .and_then(|value| i64::try_from(value).ok())
                    .ok_or_else(|| crate::data_error("NumPy datetime64 day overflow"))?;
                values.push(CellValue::Date(
                    Date::from_days_since_epoch(days).map_err(crate::native_error)?,
                ));
            } else {
                let ns = ticks
                    .checked_mul(multiplier)
                    .ok_or_else(|| crate::data_error("NumPy datetime64 overflow"))?;
                values.push(CellValue::LocalTimestamp(
                    local_from_ns(ns).map_err(crate::native_error)?,
                ));
            }
        }
        Ok((
            values,
            dtype_str.to_owned(),
            Some(SourceUnit::Label(unit_name.to_owned())),
        ))
    } else {
        let multiplier: i128 = match unit.as_str() {
            "W" => 604_800_000_000_000,
            "D" => 86_400_000_000_000,
            "h" => 3_600_000_000_000,
            "m" => 60_000_000_000,
            "s" => 1_000_000_000,
            "ms" => 1_000_000,
            "us" => 1_000,
            "ns" => 1,
            _ => return Err(unsupported_column(py, key, dtype_str)),
        };
        let unit_name = match unit.as_str() {
            "W" => "w",
            "D" => "d",
            other => other,
        };
        for raw in ints.column(0) {
            let Some(raw) = raw.filter(|&value| value != i64::MIN) else {
                values.push(CellValue::Missing);
                continue;
            };
            let ns = i128::from(raw)
                .checked_mul(step)
                .and_then(|value| value.checked_mul(multiplier))
                .ok_or_else(|| crate::data_error("NumPy timedelta64 overflow"))?;
            values.push(CellValue::Duration(Duration::from_nanos(ns)));
        }
        Ok((
            values,
            dtype_str.to_owned(),
            Some(SourceUnit::Label(unit_name.to_owned())),
        ))
    }
}

fn numpy_column(
    py: Python<'_>,
    data: &Bound<'_, PyAny>,
    source: &Source<'_>,
    index: usize,
    key: &RawKey,
) -> PyResult<CapturedColumn> {
    let dtype = data.getattr("dtype")?;
    let dtype_str: String = source.numpy_dtype_string()?;
    let kind = dtype.getattr("kind")?.extract::<String>()?;
    if kind == "M" || kind == "m" {
        return numpy_temporal_column(py, data, index, key, &dtype, &dtype_str, kind == "M");
    }
    if array::dtype(&dtype)?.is_none() {
        return Err(unsupported_column(py, key, &dtype_str));
    }
    let scratch = source.numpy_column(index, Role::Numeric)?;
    Ok((scratch_values(&scratch, false), dtype_str, None))
}

/// Read one field without assigning its source. The recipe resolver and the
/// direct constructor each attach their own actual selection afterwards.
pub(super) fn column(
    py: Python<'_>,
    source: &Source<'_>,
    index: usize,
    key: Option<&RawKey>,
) -> PyResult<TableColumn> {
    let fallback = RawKey::from(index);
    let label = key.unwrap_or(&fallback);
    let captured = match source {
        Source::External(table) => {
            if let Some(axis) = table.temporal(index)? {
                return temporal_column(index, key, axis, &table.dtype(index)?);
            }
            let values = table.column(index)?;
            (
                scratch_values(&values, false),
                table.dtype(index)?.str()?.extract()?,
                values.unit().cloned().map(SourceUnit::Resolved),
            )
        }
        Source::Pandas(table) => pandas_column(py, &table.selected_series(index)?, label)?,
        Source::Polars { .. } => {
            polars_column(py, source.polars_series_object(index)?.bind(py), label)?
        }
        Source::Numpy { object, .. } => numpy_column(py, object, source, index, label)?,
    };
    if captured.0.len() != source.shape().0 {
        return Err(crate::data_error(
            "table column length differs from source rows",
        ));
    }
    typed_column(index, key, captured)
}

fn typed_column(
    index: usize,
    key: Option<&RawKey>,
    (values, dtype, unit): CapturedColumn,
) -> PyResult<TableColumn> {
    let column = match key {
        Some(key) => TableColumn::new(key.clone(), values),
        None => TableColumn::unnamed(index, values),
    }
    .map_err(crate::native_error)?
    .with_dtype(dtype);
    match unit {
        Some(SourceUnit::Label(label)) => Ok(column.with_unit(label)),
        Some(SourceUnit::Resolved(unit)) => column
            .with_measurement_unit(unit)
            .map_err(crate::native_error),
        Some(SourceUnit::Time(reference)) => column
            .with_cf_reference(reference)
            .map_err(crate::native_error),
        None => Ok(column),
    }
}

/// Recipes take values only: presentation and source are installed by the
/// native declaration. A NumPy scalar needs its dtype even for one value
/// (in particular, `.item()` can turn nanosecond timestamps into integers).
pub(super) fn recipe_value(value: &Bound<'_, PyAny>) -> PyResult<CellValue> {
    if let Ok(cell) = value.cast::<crate::values::table::PyCell>() {
        return Ok(cell.get().native.value().clone());
    }
    if super::instance(value, "numpy", "generic")? {
        let view = value.call_method1("reshape", ((1, 1),))?;
        let source = Source::new(&view)?;
        if source.shape() != (1, 1) {
            return Err(crate::data_error("NumPy scalar must contain one value"));
        }
        let (mut values, _, _) =
            numpy_column(value.py(), &view, &source, 0, &RawKey::from(0usize))?;
        return values
            .pop()
            .ok_or_else(|| crate::data_error("missing NumPy scalar"));
    }
    crate::values::table::cell_value_from_python(value)
}

/// Direct vectors have no parent table. Their authored key and optional
/// header come from the recipe, independently of a Series name.
pub(super) fn vector(value: &Bound<'_, PyAny>) -> PyResult<TableColumn> {
    let py = value.py();
    if super::quantity::is_vector(value)? {
        let values = super::quantity::vector(value)?;
        return typed_column(
            0,
            None,
            (
                scratch_values(&values, false),
                value.getattr("dtype")?.str()?.extract()?,
                values.unit().cloned().map(SourceUnit::Resolved),
            ),
        );
    }
    if super::instance(value, "numpy", "ndarray")? {
        let view = value.call_method1("reshape", ((value.len()?, 1),))?;
        return column(py, &Source::new(&view)?, 0, None);
    }
    if super::arrow::is_vector(value)? {
        if let Some(axis) = super::arrow::temporal_vector(value, "value")? {
            return temporal_column(0, None, axis, &value.getattr("type")?);
        }
        let values = super::arrow::vector(value)?;
        return typed_column(
            0,
            None,
            (
                scratch_values(&values, false),
                value.getattr("type")?.str()?.extract()?,
                None,
            ),
        );
    }
    let name = value.getattr("name")?;
    let key = if name.is_none() {
        RawKey::from(0usize)
    } else {
        crate::values::data::capture_key(&name)?
    };
    let captured = if super::instance(value, "pandas", "Series")? {
        pandas_column(py, value, &key)?
    } else {
        polars_column(py, value, &key)?
    };
    typed_column(0, None, captured)
}

/// Capture ordered named or unnamed columns from a table-like source.
pub(crate) fn columns(
    py: Python<'_>,
    data: &Bound<'_, PyAny>,
    requested: Option<&Bound<'_, PyAny>>,
) -> PyResult<Prepared<kind::Table>> {
    let (source, mut roots) = super::families::context(Some(data))?;
    let source = source.ok_or_else(|| {
        PyTypeError::new_err("data must be a NumPy, pandas or eager Polars table")
    })?;
    let selected = source.table_selection(requested)?;
    let mut aliases = Vec::new();
    let (_, origin) = source.capture_selection(&selected, &mut roots, &mut aliases)?;
    let keys = origin.selected_keys();
    let mut table_columns = Vec::new();
    reserve(&mut table_columns, selected.indices.len())?;
    for (ordinal, &index) in selected.indices.iter().enumerate() {
        let key = keys.map(|keys| &keys[ordinal]);
        let column = column(py, &source, index, key)?
            .with_source_field(origin.clone(), ordinal)
            .map_err(crate::native_error)?;
        table_columns.push(column);
    }
    source.verify()?;
    let native = Plot::table_columns(table_columns).map_err(crate::native_error)?;
    let config = Config {
        native,
        origin: Origin::Core,
    };
    Ok(Prepared {
        config: super::binding::defaults(config, &roots, aliases),
        roots,
    })
}

fn temporal_column(
    index: usize,
    key: Option<&RawKey>,
    axis: lichtung_plot::data::AxisValues,
    dtype: &Bound<'_, PyAny>,
) -> PyResult<TableColumn> {
    use lichtung_plot::data::AxisValues;
    let reference = axis.get_instant().and_then(|t| t.cf_reference()).cloned();
    let values = match axis {
        AxisValues::Instant(times) => times
            .iter()
            .map(|v| v.cloned().map_or(CellValue::Missing, CellValue::Instant))
            .collect(),
        AxisValues::Duration(times) => times
            .iter()
            .map(|v| v.map_or(CellValue::Missing, CellValue::Duration))
            .collect(),
        _ => return Err(PyTypeError::new_err("unsupported temporal field")),
    };
    typed_column(
        index,
        key,
        (
            values,
            dtype.str()?.extract()?,
            Some(if let Some(cf) = reference {
                SourceUnit::Time(cf)
            } else if dtype.hasattr("unit")? {
                SourceUnit::Label(dtype.getattr("unit")?.extract()?)
            } else {
                SourceUnit::Label("ns".to_owned())
            }),
        ),
    )
}
