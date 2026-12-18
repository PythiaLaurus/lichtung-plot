//! Immutable native table cells and lossless Python scalar conversion.

mod style;

use lichtung_plot::elements::{CellHit, CellRole};
use lichtung_plot::plots::{Cell, CellStyle, CellValue};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyFloat, PyInt, PyString};

use super::data::source::PyDataSourceInfo;
use super::{data, is_omitted, omitted, PyInsets, PyText};

pub(crate) use style::PyCellStyle;
use style::StyleParts;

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

pub(crate) fn style_from_python(value: &Bound<'_, PyAny>) -> PyResult<CellStyle> {
    if let Ok(style) = value.extract::<PyRef<'_, PyCellStyle>>() {
        Ok(style.native.clone())
    } else {
        Err(PyTypeError::new_err("style must be a CellStyle"))
    }
}

fn span_argument(value: &Bound<'_, PyAny>) -> PyResult<usize> {
    crate::input::numeric_argument::<usize>(value)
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
        signature = (value, *, display=None, style=None, row_span=None, column_span=None, padding=None),
        text_signature = "(value, *, display=None, style=None, row_span=1, column_span=1, padding=None)"
    )]
    fn new(
        value: &Bound<'_, PyAny>,
        display: Option<&Bound<'_, PyAny>>,
        style: Option<&Bound<'_, PyAny>>,
        row_span: Option<&Bound<'_, PyAny>>,
        column_span: Option<&Bound<'_, PyAny>>,
        padding: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut native = Cell::new(cell_value_from_python(value)?);
        if let Some(display) = display.filter(|value| !value.is_none()) {
            native = native.display(super::text_value(display)?);
        }
        if let Some(style) = style.filter(|value| !value.is_none()) {
            native = native.style(style_from_python(style)?);
        }
        let rows = match row_span.filter(|value| !value.is_none()) {
            Some(value) => span_argument(value)?,
            None => 1,
        };
        let columns = match column_span.filter(|value| !value.is_none()) {
            Some(value) => span_argument(value)?,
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
    fn style(&self) -> Option<PyCellStyle> {
        self.native
            .get_style()
            .cloned()
            .map(PyCellStyle::from_native)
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
        let rows = span_argument(row_span)?;
        let columns = span_argument(column_span)?;
        Ok(Self {
            native: self
                .native
                .clone()
                .span(rows, columns)
                .map_err(crate::native_error)?,
        })
    }

    #[pyo3(
        signature = (*, value=omitted(), display=omitted(), style=omitted(), row_span=omitted(),
            column_span=omitted(), padding=omitted()),
        text_signature = "($self, *, value=..., display=..., style=..., row_span=..., column_span=..., padding=...)"
    )]
    #[expect(
        clippy::too_many_arguments,
        reason = "each cell property independently preserves omission and explicit None"
    )]
    fn copy_with(
        &self,
        py: Python<'_>,
        value: Py<PyAny>,
        display: Py<PyAny>,
        style: Py<PyAny>,
        row_span: Py<PyAny>,
        column_span: Py<PyAny>,
        padding: Py<PyAny>,
    ) -> PyResult<Self> {
        let value = &value.into_bound(py);
        let display = &display.into_bound(py);
        let style = &style.into_bound(py);
        let row_span = &row_span.into_bound(py);
        let column_span = &column_span.into_bound(py);
        let padding = &padding.into_bound(py);

        let new_value = if is_omitted(value) {
            None
        } else {
            Some(cell_value_from_python(value)?)
        };
        let next_display: Option<Option<lichtung_plot::Text>> = if is_omitted(display) {
            None
        } else if display.is_none() {
            Some(None)
        } else {
            Some(Some(super::text_value(display)?))
        };
        let style_arg = if is_omitted(style) {
            None
        } else if style.is_none() {
            Some(None)
        } else {
            Some(Some(style_from_python(style)?))
        };
        let padding_arg = if is_omitted(padding) {
            None
        } else if padding.is_none() {
            Some(None)
        } else {
            Some(Some(super::theme::parse_insets(padding)?))
        };
        let (current_rows, current_columns) = self.native.get_span();
        let rows = if is_omitted(row_span) {
            current_rows
        } else if row_span.is_none() {
            1
        } else {
            span_argument(row_span)?
        };
        let columns = if is_omitted(column_span) {
            current_columns
        } else if column_span.is_none() {
            1
        } else {
            span_argument(column_span)?
        };

        let mut native = if let Some(new_value) = new_value {
            self.native.clone().with_value(new_value)
        } else {
            self.native.clone()
        };
        match next_display {
            Some(Some(text)) => native = native.display(text),
            Some(None) => native = native.clear_display(),
            None => {}
        }
        match style_arg {
            Some(None) => {
                native = native.clear_style();
                if let Some(Some(padding)) = padding_arg {
                    native = native.padding(padding);
                }
            }
            Some(Some(style)) => {
                let mut parts = StyleParts::from_native(Some(&style));
                if let Some(padding) = padding_arg {
                    parts.padding = padding;
                }
                native = native.style(parts.build());
            }
            None => {
                if let Some(padding) = padding_arg {
                    let mut parts = StyleParts::from_native(native.get_style());
                    if padding.is_some() || parts.padding.is_some() {
                        parts.padding = padding;
                        if parts.is_default() {
                            native = native.clear_style();
                        } else {
                            native = native.style(parts.build());
                        }
                    }
                }
            }
        }
        native = native.span(rows, columns).map_err(crate::native_error)?;
        Ok(Self { native })
    }
}

fn cell_role_name(role: CellRole) -> PyResult<&'static str> {
    match role {
        CellRole::Body => Ok("body"),
        CellRole::RowHeader => Ok("row_header"),
        CellRole::ColumnHeader => Ok("column_header"),
        _ => Err(PyTypeError::new_err("unsupported native table cell role")),
    }
}

/// Native table-cell hit identity, role, exact cell snapshot and original source.
#[pyclass(
    name = "CellHit",
    module = "lichtung_plot.elements",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyCellHit {
    native: CellHit,
}

impl PyCellHit {
    pub(crate) fn from_native(native: CellHit) -> Self {
        Self { native }
    }
}

#[pymethods]
impl PyCellHit {
    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        data::enum_member(
            py,
            "lichtung_plot.elements",
            "CellRole",
            cell_role_name(self.native.role())?,
        )
    }

    #[getter]
    fn row_slot(&self) -> Option<usize> {
        self.native.row_slot()
    }

    #[getter]
    fn column_slot(&self) -> Option<usize> {
        self.native.column_slot()
    }

    #[getter]
    fn row_id(&self) -> Option<usize> {
        self.native.row_id()
    }

    #[getter]
    fn column_key(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .column_key()
            .map(|key| data::key_object(py, key))
            .transpose()
    }

    #[getter]
    fn cell(&self) -> PyCell {
        PyCell::from_native(self.native.cell().clone())
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyCell>()?;
    module.add_class::<PyCellStyle>()?;
    module.add_class::<PyCellHit>()
}
