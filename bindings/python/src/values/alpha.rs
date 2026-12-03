//! Owned native opacity bindings, without source lookups or retained callbacks.

use lichtung_plot::scales::{AlphaEncoding, AlphaSemantics, AlphaValues};
use pyo3::prelude::*;
use pyo3::types::PyTuple;

#[pyclass(
    name = "AlphaValues",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyAlphaValues {
    native: AlphaValues,
}

#[pymethods]
impl PyAlphaValues {
    #[new]
    fn new(name: &str, values: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: AlphaValues::new(
                name,
                crate::input::entries(values, "alpha coefficients")?
                    .iter()
                    .map(crate::input::alpha_number)
                    .collect::<PyResult<Vec<_>>>()?,
            )
            .map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn name(&self) -> &str {
        self.native.name()
    }

    fn __len__(&self) -> usize {
        self.native.len()
    }

    #[getter]
    fn values<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.values().iter().copied())
    }

    #[getter]
    fn semantics(&self) -> &'static str {
        match self.native.semantics() {
            AlphaSemantics::Undeclared => "undeclared",
            AlphaSemantics::Continuous => "continuous",
            AlphaSemantics::Categorical => "categorical",
            AlphaSemantics::Threshold => "threshold",
        }
    }

    fn get(&self, index: usize) -> Option<f64> {
        self.native.get(index)
    }

    fn select(&self, indices: Vec<usize>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.select(indices).map_err(crate::native_error)?,
        })
    }
}

#[pyclass(
    name = "_AlphaEncoding",
    module = "lichtung_plot._native",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyAlphaEncoding {
    pub(crate) native: AlphaEncoding,
}

#[pymethods]
impl PyAlphaEncoding {
    #[staticmethod]
    fn theme() -> Self {
        Self {
            native: AlphaEncoding::theme(),
        }
    }

    #[staticmethod]
    fn fixed(alpha: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: AlphaEncoding::fixed(crate::input::alpha_number(alpha)?)
                .map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn observations(values: PyRef<'_, PyAlphaValues>) -> Self {
        let native = values.native.clone();
        drop(values);
        Self {
            native: AlphaEncoding::observations(native),
        }
    }

    #[staticmethod]
    fn single(values: PyRef<'_, PyAlphaValues>) -> PyResult<Self> {
        let native = values.native.clone();
        drop(values);
        Ok(Self {
            native: AlphaEncoding::single(native).map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn values(&self) -> Option<PyAlphaValues> {
        self.native
            .values()
            .cloned()
            .map(|native| PyAlphaValues { native })
    }

    fn get_fixed(&self) -> Option<f64> {
        self.native.get_fixed()
    }

    fn get_observations(&self) -> Option<PyAlphaValues> {
        self.native
            .get_observations()
            .cloned()
            .map(|native| PyAlphaValues { native })
    }

    fn get_single(&self) -> Option<PyAlphaValues> {
        self.native
            .get_single()
            .cloned()
            .map(|native| PyAlphaValues { native })
    }

    fn is_theme(&self) -> bool {
        self.native.is_theme()
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyAlphaValues>()?;
    module.add_class::<PyAlphaEncoding>()
}
