//! Immutable native grid-track sizing declarations.

use lichtung_plot::layout::TrackSize as NativeTrackSize;
use pyo3::prelude::*;

#[pyclass(
    frozen,
    eq,
    name = "TrackSize",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyTrackSize {
    pub(crate) native: NativeTrackSize,
}

#[pymethods]
impl PyTrackSize {
    #[staticmethod]
    fn natural() -> Self {
        Self {
            native: NativeTrackSize::natural(),
        }
    }

    #[staticmethod]
    fn fixed(#[pyo3(from_py_with = crate::input::numeric_argument)] css_px: f64) -> PyResult<Self> {
        Ok(Self {
            native: NativeTrackSize::fixed(css_px).map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn weight(#[pyo3(from_py_with = crate::input::numeric_argument)] w: f64) -> PyResult<Self> {
        Ok(Self {
            native: NativeTrackSize::weight(w).map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn minmax(
        #[pyo3(from_py_with = crate::input::numeric_argument)] min_px: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] max_px: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: NativeTrackSize::minmax(min_px, max_px).map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn aspect(
        #[pyo3(from_py_with = crate::input::numeric_argument)] opposite_index: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width_per_height: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: NativeTrackSize::aspect(opposite_index, width_per_height)
                .map_err(crate::native_error)?,
        })
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyTrackSize>()
}
