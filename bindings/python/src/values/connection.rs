//! Python parsing and readback for native connection templates.

use lichtung_plot as core;
use pyo3::exceptions::{PyMemoryError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyString, PyTuple};

pub(crate) fn extract(value: &Bound<'_, PyAny>) -> PyResult<core::plots::ConnectionTemplate> {
    if let Ok(name) = value.extract::<String>() {
        return name.parse().map_err(crate::native_error);
    }
    if value.is_instance_of::<PyBytes>() {
        return Err(PyTypeError::new_err(
            "connection must be a template name or a sequence of [u, v] coefficient rows, not bytes",
        ));
    }
    let rows = value.try_iter()?;
    let mut columns = Vec::new();
    for (row_index, row) in rows.enumerate() {
        let row = row?;
        if row.is_instance_of::<PyString>() || row.is_instance_of::<PyBytes>() {
            return Err(crate::data_error(format!(
                "connection template row {row_index}, x-axis and y-axis: expected a numeric pair"
            )));
        }
        let mut cells = row.try_iter().map_err(|error| {
            if error.is_instance_of::<PyTypeError>(row.py()) {
                crate::data_error(format!(
                    "connection template row {row_index}, x-axis and y-axis: expected a pair"
                ))
            } else {
                error
            }
        })?;
        let mut pair = [0.0_f64; 2];
        for (axis, target) in ["x", "y"].into_iter().zip(&mut pair) {
            let cell = cells.next().transpose()?.ok_or_else(|| {
                crate::data_error(format!(
                    "connection template row {row_index}: {axis}-axis column is missing"
                ))
            })?;
            if cell.is_instance_of::<PyBool>() {
                return Err(crate::data_error(format!(
                    "connection template row {row_index}, {axis}-axis: expected a finite number, not bool"
                )));
            }
            *target = cell.extract::<f64>().map_err(|error| {
                if error.is_instance_of::<PyTypeError>(cell.py()) {
                    crate::data_error(format!(
                        "connection template row {row_index}, {axis}-axis: expected a finite number"
                    ))
                } else {
                    error
                }
            })?;
        }
        if cells.next().transpose()?.is_some() {
            return Err(crate::data_error(format!(
                "connection template row {row_index}: extra column after x-axis and y-axis"
            )));
        }
        columns
            .try_reserve(1)
            .map_err(|err| PyMemoryError::new_err(err.to_string()))?;
        columns.push(pair);
    }
    core::plots::ConnectionTemplate::new(columns).map_err(crate::native_error)
}

pub(crate) fn to_object(
    py: Python<'_>,
    template: &core::plots::ConnectionTemplate,
) -> PyResult<Py<PyAny>> {
    if let Some(name) = template.name() {
        return Ok(PyString::new(py, name).into_any().unbind());
    }
    let rows = template.columns().expect("explicit template columns");
    let mut items = Vec::new();
    items
        .try_reserve_exact(rows.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for row in rows {
        items.push(PyTuple::new(py, *row)?);
    }
    Ok(PyTuple::new(py, items)?.into_any().unbind())
}
