//! Opaque authored text references with independently qualified native axes.

use lichtung_plot as core;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use super::text::PyDataCoordinate;
use crate::native_error;

#[pyclass(
    name = "TextCoordinate",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyTextCoordinate {
    pub(crate) native: core::text::TextCoordinate,
}

#[pymethods]
impl PyTextCoordinate {
    #[staticmethod]
    fn data(value: PyRef<'_, PyDataCoordinate>) -> Self {
        let native = value.native.clone();
        drop(value);
        Self {
            native: core::text::TextCoordinate::data(native),
        }
    }

    #[staticmethod]
    fn data_area_fraction(value: f64) -> PyResult<Self> {
        Ok(Self {
            native: core::text::TextCoordinate::data_area_fraction(value).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn figure_fraction(value: f64) -> PyResult<Self> {
        Ok(Self {
            native: core::text::TextCoordinate::figure_fraction(value).map_err(native_error)?,
        })
    }
}

#[pyclass(
    name = "TextPosition",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyTextPosition {
    pub(crate) native: core::text::TextPosition,
}

#[pymethods]
impl PyTextPosition {
    #[staticmethod]
    #[pyo3(signature = (*, x, y))]
    fn coordinates(x: PyRef<'_, PyTextCoordinate>, y: PyRef<'_, PyTextCoordinate>) -> Self {
        let horizontal = x.native.clone();
        let vertical = y.native.clone();
        drop(x);
        drop(y);
        Self {
            native: core::text::TextPosition::new(horizontal, vertical),
        }
    }

    /// Use finite fractions of a panel measured from its lower left.
    #[staticmethod]
    fn axes(
        #[pyo3(from_py_with = crate::input::numeric_argument)] x: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] y: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: core::text::TextPosition::axes(x, y).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn corner(value: &str) -> PyResult<Self> {
        Ok(Self {
            native: core::text::TextPosition::corner(Self::parse_corner(value)?),
        })
    }
}

impl PyTextPosition {
    pub(crate) fn parse_corner(value: &str) -> PyResult<core::coordinates::DataAreaCorner> {
        let corner = match value {
            "top_left" => core::coordinates::DataAreaCorner::TopLeft,
            "top_right" => core::coordinates::DataAreaCorner::TopRight,
            "bottom_left" => core::coordinates::DataAreaCorner::BottomLeft,
            "bottom_right" => core::coordinates::DataAreaCorner::BottomRight,
            _ => {
                return Err(PyValueError::new_err(
                    "corner must be 'top_left', 'top_right', 'bottom_left', or 'bottom_right'",
                ))
            }
        };
        Ok(corner)
    }
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<super::PyTextCoordinate>()?;
    m.add_class::<super::PyTextPosition>()
}
