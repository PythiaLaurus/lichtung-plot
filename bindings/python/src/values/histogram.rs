//! Owned readback of supplied histogram components.

use super::data::PyNumericValues;
use lichtung_plot::plots::{HistogramBinsData, HistogramGeometry, HistogramKde, HistogramRugData};
use pyo3::prelude::*;

#[pyclass(
    name = "HistogramBinsData",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
struct PyHistogramBinsData {
    native: HistogramBinsData,
}

#[pymethods]
impl PyHistogramBinsData {
    #[getter]
    fn bin_lower(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.bin_lower().clone(),
        }
    }

    #[getter]
    fn bin_upper(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.bin_upper().clone(),
        }
    }

    #[getter]
    fn bin_height(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.bin_height().clone(),
        }
    }

    #[getter]
    fn bin_stat(&self) -> &'static str {
        self.native.bin_stat().name()
    }
}

#[pyclass(
    name = "HistogramKde",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
struct PyHistogramKde {
    native: HistogramKde,
}

#[pymethods]
impl PyHistogramKde {
    fn get_precomputed(&self) -> Option<(PyNumericValues, PyNumericValues)> {
        self.native.get_precomputed().map(|(x, y)| {
            (
                PyNumericValues { native: x.clone() },
                PyNumericValues { native: y.clone() },
            )
        })
    }
}

#[pyclass(
    name = "HistogramRugData",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
struct PyHistogramRugData {
    native: HistogramRugData,
}

#[pymethods]
impl PyHistogramRugData {
    #[getter]
    fn rug_x(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.rug_x().clone(),
        }
    }

    #[getter]
    fn rug_baseline(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.rug_baseline().clone(),
        }
    }

    #[getter]
    fn rug_top(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.rug_top().clone(),
        }
    }
}

#[pyclass(
    name = "HistogramGeometry",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyHistogramGeometry {
    pub(crate) native: HistogramGeometry,
}

#[pymethods]
impl PyHistogramGeometry {
    #[getter]
    fn value_dimension(&self) -> &str {
        self.native.get_value_dimension()
    }

    #[getter]
    fn height_dimension(&self) -> &str {
        self.native.get_height_dimension()
    }

    fn get_bins(&self) -> PyHistogramBinsData {
        PyHistogramBinsData {
            native: self.native.get_bins().clone(),
        }
    }

    fn get_kde(&self) -> Option<PyHistogramKde> {
        self.native
            .get_kde()
            .cloned()
            .map(|native| PyHistogramKde { native })
    }

    fn get_rug(&self) -> Option<PyHistogramRugData> {
        self.native
            .get_rug()
            .cloned()
            .map(|native| PyHistogramRugData { native })
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyHistogramBinsData>()?;
    module.add_class::<PyHistogramKde>()?;
    module.add_class::<PyHistogramRugData>()?;
    module.add_class::<PyHistogramGeometry>()
}
