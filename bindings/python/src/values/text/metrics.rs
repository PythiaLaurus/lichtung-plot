//! Read-only local geometry selected by the native paragraph planner.

use crate::values::layout_report::PyRect;
use lichtung_plot::{TextLineMetrics, TextMetrics};
use pyo3::{prelude::*, types::PyTuple};

/// One line in the aligned block's local CSS coordinates.
#[pyclass(
    name = "TextLineMetrics",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(super) struct PyTextLineMetrics {
    native: TextLineMetrics,
}

#[pymethods]
impl PyTextLineMetrics {
    #[getter]
    fn advance(&self) -> f64 {
        self.native.advance()
    }
    #[getter]
    fn logical_bounds(&self) -> PyRect {
        PyRect {
            native: self.native.logical_bounds(),
        }
    }
    #[getter]
    fn ink_bounds(&self) -> Option<PyRect> {
        self.native.ink_bounds().map(|native| PyRect { native })
    }
    #[getter]
    fn baseline(&self) -> f64 {
        self.native.baseline()
    }
}

/// Local geometry of the selected text after wrapping, fitting and abbreviation.
#[pyclass(
    name = "TextMetrics",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(super) struct PyTextMetrics {
    pub(super) native: TextMetrics,
}

#[pymethods]
impl PyTextMetrics {
    #[getter]
    fn lines<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .lines()
                .iter()
                .copied()
                .map(|native| PyTextLineMetrics { native }),
        )
    }
    #[getter]
    fn line_count(&self) -> usize {
        self.native.line_count()
    }
    #[getter]
    fn is_hidden(&self) -> bool {
        self.native.is_hidden()
    }
    #[getter]
    fn logical_bounds(&self) -> PyRect {
        PyRect {
            native: self.native.logical_bounds(),
        }
    }
    #[getter]
    fn ink_bounds(&self) -> Option<PyRect> {
        self.native.ink_bounds().map(|native| PyRect { native })
    }
    #[getter]
    fn width(&self) -> f64 {
        self.native.width()
    }
    #[getter]
    fn height(&self) -> f64 {
        self.native.height()
    }
    #[getter]
    fn first_baseline(&self) -> Option<f64> {
        self.native.first_baseline()
    }
    #[getter]
    fn last_baseline(&self) -> Option<f64> {
        self.native.last_baseline()
    }
    #[getter]
    fn font_size(&self) -> f64 {
        self.native.font_size()
    }
}
