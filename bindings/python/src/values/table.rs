//! Immutable native table cells and lossless Python scalar conversion.

use lichtung_plot::plots::{Cell, CellValue};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyFloat, PyInt, PyString};

use super::data::source::PyDataSourceInfo;
use super::{data, PyInsets, PyText};

/// Exact scalar conversion for table cells. No implicit str/float/int
/// conversion of arbitrary Python objects is performed.
pub(crate) fn cell_value_from_python(value: &Bound<'_, PyAny>) -> PyResult<CellValue> {
    if value.is_none() {
        return Ok(CellValue::Missing);
    }
    if value.is_instance_of::<PyBool>() {
        return Ok(CellValue::Boolean(value.extract::<bool>()?));
    }
    if value.is_instance_of::<PyInt>() {
        return Ok(CellValue::Integer(data::exact_integer(value)?));
    }
    if value.is_instance_of::<PyFloat>() {
        return Ok(CellValue::Float(value.extract::<f64>()?));
    }
    if value.is_instance_of::<PyString>() {
        return Ok(CellValue::Text(value.extract::<String>()?));
    }
    Err(PyTypeError::new_err(
        "table cell values must be bool, int, float, str, None, or Cell",
    ))
}

pub(crate) fn cell_value_object(py: Python<'_>, value: &CellValue) -> PyResult<Py<PyAny>> {
    Ok(match value {
        CellValue::Missing => py.None(),
        CellValue::Boolean(value) => PyBool::new(py, *value).to_owned().into_any().unbind(),
        CellValue::Integer(value) => data::integer_object(py, value)?,
        CellValue::Float(value) => PyFloat::new(py, *value).into_any().unbind(),
        CellValue::Text(value) => PyString::new(py, value).into_any().unbind(),
        _ => return Err(PyTypeError::new_err("unsupported native table cell value")),
    })
}

pub(crate) fn cell_from_python(value: &Bound<'_, PyAny>) -> PyResult<Cell> {
    if let Ok(cell) = value.extract::<PyRef<'_, PyCell>>() {
        return Ok(cell.native.clone());
    }
    Ok(Cell::new(cell_value_from_python(value)?))
}

pub(crate) fn cells_from_python(value: &Bound<'_, PyAny>, role: &str) -> PyResult<Vec<Cell>> {
    // Snapshot all actual sequence entries before any conversion runs Python.
    let entries = crate::input::entries(value, role)?;
    entries
        .iter()
        .map(|entry| cell_from_python(entry))
        .collect()
}

fn span_argument(value: &Bound<'_, PyAny>, name: &str) -> PyResult<usize> {
    crate::input::numeric_argument::<usize>(value).map_err(|error| {
        if error.is_instance_of::<PyTypeError>(value.py()) {
            PyTypeError::new_err(format!("{name} must be a positive integer span"))
        } else {
            error
        }
    })
}

#[pyclass(
    name = "Cell",
    module = "lichtung_plot.plots",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyCell {
    pub(crate) native: Cell,
}

impl PyCell {
    pub(crate) fn from_native(native: Cell) -> Self {
        Self { native }
    }
}

#[pymethods]
impl PyCell {
    #[new]
    #[pyo3(
        signature = (value, *, display=None, row_span=None, column_span=None, padding=None),
        text_signature = "(value, *, display=None, row_span=1, column_span=1, padding=None)"
    )]
    fn new(
        value: &Bound<'_, PyAny>,
        display: Option<&Bound<'_, PyAny>>,
        row_span: Option<&Bound<'_, PyAny>>,
        column_span: Option<&Bound<'_, PyAny>>,
        padding: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut native = Cell::new(cell_value_from_python(value)?);
        if let Some(display) = display.filter(|value| !value.is_none()) {
            native = native.display(super::text_value(display)?);
        }
        let rows = match row_span.filter(|value| !value.is_none()) {
            Some(value) => span_argument(value, "row_span")?,
            None => 1,
        };
        let columns = match column_span.filter(|value| !value.is_none()) {
            Some(value) => span_argument(value, "column_span")?,
            None => 1,
        };
        native = native.span(rows, columns).map_err(crate::native_error)?;
        if let Some(padding) = padding.filter(|value| !value.is_none()) {
            native = native.padding(super::theme::parse_insets(padding)?);
        }
        Ok(Self { native })
    }

    #[staticmethod]
    fn missing() -> Self {
        Self {
            native: Cell::missing(),
        }
    }

    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        cell_value_object(py, self.native.value())
    }

    #[getter]
    fn display(&self) -> Option<PyText> {
        self.native.get_display().map(PyText::from)
    }

    #[getter]
    fn display_text(&self) -> PyText {
        PyText::from(&self.native.display_text())
    }

    #[getter]
    fn row_span(&self) -> usize {
        self.native.get_span().0
    }

    #[getter]
    fn column_span(&self) -> usize {
        self.native.get_span().1
    }

    #[getter]
    fn padding(&self) -> Option<PyInsets> {
        self.native
            .get_padding()
            .cloned()
            .map(|native| PyInsets { native })
    }

    #[getter]
    fn source(&self) -> PyDataSourceInfo {
        PyDataSourceInfo {
            native: self.native.source().clone(),
        }
    }

    fn get_span(&self) -> (usize, usize) {
        self.native.get_span()
    }

    fn with_value(&self, value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self
                .native
                .clone()
                .with_value(cell_value_from_python(value)?),
        })
    }

    fn with_display(&self, text: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.clone().display(super::text_value(text)?),
        })
    }

    fn span(&self, row_span: &Bound<'_, PyAny>, column_span: &Bound<'_, PyAny>) -> PyResult<Self> {
        let rows = span_argument(row_span, "row_span")?;
        let columns = span_argument(column_span, "column_span")?;
        Ok(Self {
            native: self
                .native
                .clone()
                .span(rows, columns)
                .map_err(crate::native_error)?,
        })
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyCell>()
}
