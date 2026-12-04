//! Exact directional layout values and scalar theme shorthands.

use lichtung_plot as core;
use pyo3::prelude::*;

use super::{is_omitted, omitted, PyRelativeSpacing};
use crate::native_error;

fn relative(value: &Bound<'_, PyAny>) -> PyResult<core::layout::RelativeSpacing> {
    if let Ok(value) = value.extract::<PyRef<'_, PyRelativeSpacing>>() {
        Ok(value.native.clone())
    } else {
        core::layout::RelativeSpacing::new(crate::input::numeric_argument(value)?)
            .map_err(native_error)
    }
}

#[pyclass(
    name = "Length",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyLength {
    native: core::layout::Length,
}

#[pymethods]
impl PyLength {
    #[staticmethod]
    fn em(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::layout::Length::Em(relative(value)?),
        })
    }
    #[staticmethod]
    fn px(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::layout::Length::Px(relative(value)?),
        })
    }
    #[staticmethod]
    fn short_side(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::layout::Length::ShortSide(relative(value)?),
        })
    }
    #[getter]
    fn unit(&self) -> &'static str {
        match self.native.unit() {
            core::layout::LengthUnit::Em => "em",
            core::layout::LengthUnit::Px => "px",
            core::layout::LengthUnit::ShortSide => "short_side",
        }
    }
    #[getter]
    fn value(&self) -> PyRelativeSpacing {
        PyRelativeSpacing {
            native: self.native.value().clone(),
        }
    }
}

fn length(value: &Bound<'_, PyAny>) -> PyResult<core::layout::Length> {
    if let Ok(value) = value.extract::<PyRef<'_, PyLength>>() {
        Ok(value.native.clone())
    } else {
        Ok(core::layout::Length::Em(relative(value)?))
    }
}

fn edge(py: Python<'_>, value: Py<PyAny>) -> PyResult<core::layout::Length> {
    let value = value.into_bound(py);
    if is_omitted(&value) {
        core::layout::Length::em(0.0).map_err(native_error)
    } else {
        length(&value)
    }
}

#[pyclass(
    name = "Insets",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyInsets {
    pub(crate) native: core::layout::Insets,
}

#[pymethods]
impl PyInsets {
    #[new]
    #[pyo3(signature=(*,left=omitted(),right=omitted(),bottom=omitted(),top=omitted()),
        text_signature="(*, left=0, right=0, bottom=0, top=0)")]
    fn new(
        py: Python<'_>,
        left: Py<PyAny>,
        right: Py<PyAny>,
        bottom: Py<PyAny>,
        top: Py<PyAny>,
    ) -> PyResult<Self> {
        Ok(Self {
            native: core::layout::Insets::zero()
                .left(edge(py, left)?)
                .right(edge(py, right)?)
                .bottom(edge(py, bottom)?)
                .top(edge(py, top)?),
        })
    }
    #[staticmethod]
    fn all(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::layout::Insets::all(length(value)?),
        })
    }
    #[staticmethod]
    fn symmetric(horizontal: &Bound<'_, PyAny>, vertical: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::layout::Insets::symmetric(length(horizontal)?, length(vertical)?),
        })
    }
    #[getter]
    fn left(&self) -> PyLength {
        PyLength {
            native: self.native.get_left().clone(),
        }
    }
    #[getter]
    fn right(&self) -> PyLength {
        PyLength {
            native: self.native.get_right().clone(),
        }
    }
    #[getter]
    fn bottom(&self) -> PyLength {
        PyLength {
            native: self.native.get_bottom().clone(),
        }
    }
    #[getter]
    fn top(&self) -> PyLength {
        PyLength {
            native: self.native.get_top().clone(),
        }
    }
}

#[pyclass(
    name = "GridGap",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyGridGap {
    pub(crate) native: core::layout::GridGap,
}

#[pymethods]
impl PyGridGap {
    #[new]
    #[pyo3(signature=(*,row=omitted(),column=omitted()),text_signature="(*, row=0, column=0)")]
    fn new(py: Python<'_>, row: Py<PyAny>, column: Py<PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::layout::GridGap::zero()
                .row(edge(py, row)?)
                .column(edge(py, column)?),
        })
    }
    #[staticmethod]
    fn all(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::layout::GridGap::all(length(value)?),
        })
    }
    #[getter]
    fn row(&self) -> PyLength {
        PyLength {
            native: self.native.get_row().clone(),
        }
    }
    #[getter]
    fn column(&self) -> PyLength {
        PyLength {
            native: self.native.get_column().clone(),
        }
    }
}

pub(super) fn parse_insets(value: &Bound<'_, PyAny>) -> PyResult<core::layout::Insets> {
    if let Ok(value) = value.extract::<PyRef<'_, PyInsets>>() {
        Ok(value.native.clone())
    } else {
        Ok(core::layout::Insets::all(length(value)?))
    }
}

pub(super) fn parse_horizontal_insets(value: &Bound<'_, PyAny>) -> PyResult<core::layout::Insets> {
    if let Ok(value) = value.extract::<PyRef<'_, PyInsets>>() {
        Ok(value.native.clone())
    } else {
        let value = length(value)?;
        Ok(core::layout::Insets::zero()
            .left(value.clone())
            .right(value))
    }
}

pub(super) fn parse_grid_gap(value: &Bound<'_, PyAny>) -> PyResult<core::layout::GridGap> {
    if let Ok(value) = value.extract::<PyRef<'_, PyGridGap>>() {
        Ok(value.native.clone())
    } else {
        Ok(core::layout::GridGap::all(length(value)?))
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyLength>()?;
    module.add_class::<PyInsets>()?;
    module.add_class::<PyGridGap>()
}
