//! PyArrow owns the C ABI import and release callbacks. No imported buffer,
//! capsule or Python scalar escapes a binding call.
use super::array::{self, Dtype, Scratch};
use lichtung_plot::data::{
    AxisValues, Duration, DurationUnit, DurationValues, TimeValues, Timestamp,
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyDict, PyTuple},
};

pub(super) fn is_vector(v: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(super::instance(v, "pyarrow", "Array")? || super::instance(v, "pyarrow", "ChunkedArray")?)
}
pub(super) fn is_table(v: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(super::instance(v, "pyarrow", "Table")? || super::instance(v, "pyarrow", "RecordBatch")?)
}

fn module(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    let pa = PyModule::import(py, "pyarrow")?;
    super::external::version(&pa, "22.0.0")?;
    Ok(pa)
}

fn import<'py>(value: &Bound<'py, PyAny>, table: bool) -> PyResult<Bound<'py, PyAny>> {
    let pa = module(value.py())?;
    let imported = if super::instance(value, "pyarrow", "RecordBatch")?
        || super::instance(value, "pyarrow", "Array")?
    {
        let pair = value
            .call_method0("__arrow_c_array__")?
            .cast_into::<PyTuple>()?;
        pa.getattr(if table { "RecordBatch" } else { "Array" })?
            .call_method1("_import_from_c_capsule", pair)?
    } else {
        let stream = value.call_method0("__arrow_c_stream__")?;
        let imported = pa
            .getattr(if table {
                "RecordBatchReader"
            } else {
                "ChunkedArray"
            })?
            .call_method1("_import_from_c_capsule", (stream,))?;
        if table {
            imported.call_method0("read_all")?
        } else {
            imported
        }
    };
    let kwargs = PyDict::new(value.py());
    kwargs.set_item("full", true)?;
    imported.call_method("validate", (), Some(&kwargs))?;
    Ok(imported)
}

pub(super) fn dtype(dtype: &Bound<'_, PyAny>) -> PyResult<Option<Dtype>> {
    let types = module(dtype.py())?.getattr("types")?;
    let dtype = if types.call_method1("is_dictionary", (dtype,))?.is_truthy()? {
        dtype.getattr("value_type")?
    } else {
        dtype.clone()
    };
    super::pandas::arrow_dtype(&dtype)
}

fn snapshot(array: &Bound<'_, PyAny>) -> PyResult<Scratch> {
    let kind = dtype(&array.getattr("type")?)?
        .ok_or_else(|| PyTypeError::new_err("unsupported Arrow logical type"))?;
    // Resolve offsets, validity and each chunk's dictionary before typed copy.
    let values = super::entries(&array.call_method0("to_pylist")?, "Arrow array")?;
    let missing = values.iter().map(PyAnyMethods::is_none).collect::<Vec<_>>();
    array::boxed(&values, &missing, (array.len()?, 1), kind)
}

pub(super) fn vector(value: &Bound<'_, PyAny>) -> PyResult<Scratch> {
    snapshot(&import(value, false)?)
}

pub(super) fn field<'py>(table: &Bound<'py, PyAny>, index: usize) -> PyResult<Bound<'py, PyAny>> {
    table.getattr("schema")?.call_method1("field", (index,))
}

fn selected<'py>(table: &Bound<'py, PyAny>, index: usize) -> PyResult<Bound<'py, PyAny>> {
    let projection = table.call_method1("select", (vec![index],))?;
    let imported = import(&projection, true)?;
    let kwargs = PyDict::new(table.py());
    kwargs.set_item("check_metadata", true)?;
    if !imported
        .getattr("schema")?
        .call_method("equals", (projection.getattr("schema")?,), Some(&kwargs))?
        .is_truthy()?
    {
        return Err(crate::data_error(
            "Arrow export changed the selected field metadata",
        ));
    }
    imported.call_method1("column", (0,))
}

pub(super) fn column(table: &Bound<'_, PyAny>, index: usize) -> PyResult<Scratch> {
    snapshot(&selected(table, index)?)
}

pub(super) fn temporal(
    table: &Bound<'_, PyAny>,
    index: usize,
    name: &str,
) -> PyResult<Option<AxisValues>> {
    let dtype = field(table, index)?.getattr("type")?;
    temporal_values(&dtype, name, || selected(table, index))
}

pub(super) fn temporal_vector(
    value: &Bound<'_, PyAny>,
    name: &str,
) -> PyResult<Option<AxisValues>> {
    temporal_values(&value.getattr("type")?, name, || import(value, false))
}

fn temporal_values<'py>(
    dtype: &Bound<'py, PyAny>,
    name: &str,
    read: impl FnOnce() -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Option<AxisValues>> {
    let types = module(dtype.py())?.getattr("types")?;
    let instant = types.call_method1("is_timestamp", (dtype,))?.is_truthy()?;
    if !instant && !types.call_method1("is_duration", (dtype,))?.is_truthy()? {
        return Ok(None);
    }
    let unit = match dtype.getattr("unit")?.extract::<String>()?.as_str() {
        "ns" => DurationUnit::Nanosecond,
        "us" => DurationUnit::Microsecond,
        "ms" => DurationUnit::Millisecond,
        "s" => DurationUnit::Second,
        _ => return Err(PyTypeError::new_err("unsupported Arrow time unit")),
    };
    let ticks = read()?
        .call_method1("cast", (module(dtype.py())?.call_method0("int64")?,))?
        .call_method0("to_pylist")?
        .extract::<Vec<Option<i64>>>()?;
    let durations = ticks
        .into_iter()
        .map(|v| {
            v.map(|n| Duration::from_units(i128::from(n), unit))
                .transpose()
        })
        .collect::<lichtung_plot::Result<Vec<_>>>()
        .map_err(crate::native_error)?;
    if !instant {
        return Ok(Some(AxisValues::Duration(
            DurationValues::nullable(name, unit, durations).map_err(crate::native_error)?,
        )));
    }
    let zone = dtype
        .getattr("tz")?
        .extract::<Option<String>>()?
        .ok_or_else(|| PyTypeError::new_err("naive Arrow timestamp requires a timezone"))?;
    let zone = super::columns::parse_tz_name(&zone)?;
    let values = durations
        .into_iter()
        .map(|v| {
            v.map(|d| Timestamp::from_unix_ns(d.nanoseconds())?.with_zone(Some(zone.clone())))
                .transpose()
        })
        .collect::<lichtung_plot::Result<Vec<_>>>()
        .map_err(crate::native_error)?;
    Ok(Some(AxisValues::Instant(
        TimeValues::nullable(name, values).map_err(crate::native_error)?,
    )))
}
