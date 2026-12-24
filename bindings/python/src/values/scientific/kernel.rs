//! Reusable kernel declarations. Python references belong only to GC holders.
use crate::callbacks::{clone_live_roots, sample, CallbackHolder, CallbackRoots};
use lichtung_plot::stats::{Kernel, KernelFunction};
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;

#[pyclass(
    name = "KernelFunction",
    module = "lichtung_plot.stats",
    eq,
    skip_from_py_object
)]
pub(crate) struct PyKernelFunction {
    native: std::sync::Arc<KernelFunction>,
    roots: CallbackRoots,
}

impl PartialEq for PyKernelFunction {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
    }
}

impl PyKernelFunction {
    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<(Kernel, CallbackRoots)> {
        Ok((
            Kernel::Function(self.native.clone()),
            clone_live_roots(py, &self.roots)?,
        ))
    }
    fn callback(&self, py: Python<'_>, index: usize) -> PyResult<Py<PyAny>> {
        self.roots
            .get(index)
            .ok_or_else(|| PyRuntimeError::new_err("kernel function is unavailable"))?
            .try_borrow(py)?
            .callable(py)
    }
}

#[pymethods]
impl PyKernelFunction {
    #[new]
    #[pyo3(signature = (shape, *, support=None, integral=None, cdf=None,
        atol=1e-11, rtol=1e-9, max_evals=16_384))]
    fn new(
        shape: &Bound<'_, PyAny>,
        support: Option<&Bound<'_, PyAny>>,
        integral: Option<&Bound<'_, PyAny>>,
        cdf: Option<&Bound<'_, PyAny>>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] atol: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] rtol: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] max_evals: usize,
    ) -> PyResult<Self> {
        use crate::input::numeric_argument;
        let mut roots = Vec::new();
        let mut native = Kernel::function(sample::kernel_function(shape, "shape", &mut roots)?)
            .tolerance(atol, rtol)
            .max_evals(max_evals);
        if let Some(bounds) = support {
            let (lo, hi) = bounds.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
            native = native.support((numeric_argument(&lo)?, numeric_argument(&hi)?));
        }
        if let Some(v) = integral {
            native = native.integral(numeric_argument(v)?);
        }
        if let Some(cdf) = cdf {
            native = native.cdf(sample::kernel_function(cdf, "CDF", &mut roots)?);
        }
        native.validate().map_err(crate::native_error)?;
        let native = std::sync::Arc::new(native);
        sample::bind_kernel(shape.py(), &native, &roots)?;
        Ok(Self { native, roots })
    }
    #[getter]
    fn shape(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.callback(py, 0)
    }
    #[getter]
    fn cdf(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .has_cdf()
            .then(|| self.callback(py, 1))
            .transpose()
    }
    #[getter]
    fn support(&self) -> Option<(f64, f64)> {
        self.native.get_support()
    }
    #[getter]
    fn integral(&self) -> Option<f64> {
        self.native.get_integral()
    }
    #[getter]
    fn atol(&self) -> f64 {
        self.native.get_tolerance().0
    }
    #[getter]
    fn rtol(&self) -> f64 {
        self.native.get_tolerance().1
    }
    #[getter]
    fn max_evals(&self) -> usize {
        self.native.get_max_evals()
    }
    #[expect(clippy::needless_pass_by_value, reason = "PyO3 traversal signature")]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }
    fn __clear__(slf: &Bound<'_, Self>) {
        let retired = slf
            .try_borrow_mut()
            .ok()
            .map(|mut this| std::mem::take(&mut this.roots));
        drop(retired);
    }
}

pub(crate) fn kernel_config(
    py: Python<'_>,
    kernel: &Kernel,
    roots: &[Py<CallbackHolder>],
) -> PyResult<Py<PyAny>> {
    if let Kernel::Function(native) = kernel {
        let declaration = PyKernelFunction {
            native: native.clone(),
            roots: clone_live_roots(py, roots)?,
        };
        return Ok(Py::new(py, declaration)?.into_any());
    }
    super::kernel_object(py, kernel)
}
