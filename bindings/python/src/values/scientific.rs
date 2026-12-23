//! Complete native statistical policies, without retained Python input context.

use lichtung_plot as core;
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyFloat, PyString, PyTuple};

use super::{is_omitted, omitted};
use crate::callbacks::{sample, CallbackHolder, CallbackRoots};
use crate::native_error;

macro_rules! scalar_policy {
    ($wrapper:ident, $name:literal, $native:ident, $factory:ident,
        $field:ident, $reader:ident, $default:tt, $copy_signature:literal) => {
        #[pyclass(name = $name, module = "lichtung_plot.stats", frozen, skip_from_py_object)]
        #[derive(Clone)]
        pub(crate) struct $wrapper {
            pub(crate) native: core::stats::$native,
        }

        #[pymethods]
        impl $wrapper {
            #[new]
            #[pyo3(signature = (*, $field = $default))]
            fn new($field: f64) -> PyResult<Self> {
                Ok(Self {
                    native: core::stats::ErrorBar::$factory()
                        .$field($field)
                        .map_err(native_error)?,
                })
            }

            #[getter]
            fn $field(&self) -> f64 {
                self.native.$reader()
            }

            #[pyo3(signature = (*, $field = omitted()), text_signature = $copy_signature)]
            fn copy_with(&self, py: Python<'_>, $field: Py<PyAny>) -> PyResult<Self> {
                let $field = &$field.into_bound(py);
                let native = if is_omitted($field) {
                    self.native
                } else {
                    self.native
                        .$field($field.extract()?)
                        .map_err(native_error)?
                };
                Ok(Self { native })
            }
        }
    };
}

scalar_policy!(
    PyStandardDeviation,
    "StandardDeviation",
    StandardDeviation,
    standard_deviation,
    scale,
    get_scale,
    1.0,
    "($self, *, scale=...)"
);
scalar_policy!(
    PyStandardError,
    "StandardError",
    StandardError,
    standard_error,
    scale,
    get_scale,
    1.0,
    "($self, *, scale=...)"
);
scalar_policy!(
    PyPercentileInterval,
    "PercentileInterval",
    PercentileInterval,
    percentile_interval,
    level,
    get_level,
    0.95,
    "($self, *, level=...)"
);

#[pyclass(
    name = "Bootstrap",
    module = "lichtung_plot.stats",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyBootstrap {
    pub(crate) native: core::stats::Bootstrap,
}

#[pymethods]
impl PyBootstrap {
    #[new]
    #[pyo3(signature = (*, resamples = 1000, seed = 0, units = None, data = None))]
    fn new(
        resamples: usize,
        seed: u64,
        units: Option<&Bound<'_, PyAny>>,
        data: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut native = core::stats::Bootstrap::new()
            .resamples(resamples)
            .map_err(native_error)?
            .seed(seed);
        if let Some(units) = units {
            native = native.units(crate::input::bootstrap_units(data, units)?);
        }
        Ok(Self { native })
    }

    #[getter]
    fn resamples(&self) -> usize {
        self.native.get_resamples()
    }

    #[getter]
    fn seed(&self) -> u64 {
        self.native.get_seed()
    }

    #[getter]
    fn _sampling_units(&self) -> Option<super::data::PyCategoryValues> {
        self.native
            .get_units()
            .cloned()
            .map(|native| super::data::PyCategoryValues { native })
    }

    #[pyo3(signature = (*, resamples = omitted(), seed = omitted(), units = omitted(), data = None),
        text_signature = "($self, *, resamples=..., seed=..., units=..., data=None)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        resamples: Py<PyAny>,
        seed: Py<PyAny>,
        units: Py<PyAny>,
        data: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let resamples = &resamples.into_bound(py);
        let seed = &seed.into_bound(py);
        let units = &units.into_bound(py);
        let mut native = if units.is_none() {
            // There is deliberately no units reader or Python-side units mirror.
            core::stats::Bootstrap::new()
                .resamples(self.native.get_resamples())
                .map_err(native_error)?
                .seed(self.native.get_seed())
        } else {
            self.native.clone()
        };
        if !is_omitted(resamples) {
            native = native
                .resamples(resamples.extract()?)
                .map_err(native_error)?;
        }
        if !is_omitted(seed) {
            native = native.seed(seed.extract()?);
        }
        if !is_omitted(units) && !units.is_none() {
            native = native.units(crate::input::bootstrap_units(data, units)?);
        }
        Ok(Self { native })
    }
}

#[pyclass(
    name = "ConfidenceInterval",
    module = "lichtung_plot.stats",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyConfidenceInterval {
    pub(crate) native: core::stats::ConfidenceInterval,
}

fn interval_bootstrap(
    native: core::stats::ConfidenceInterval,
    bootstrap: &Bound<'_, PyAny>,
) -> PyResult<core::stats::ConfidenceInterval> {
    if is_omitted(bootstrap) {
        Ok(native)
    } else if bootstrap.is_none() {
        Ok(native.student_t())
    } else {
        let incoming = bootstrap.extract::<PyRef<'_, PyBootstrap>>()?;
        let snapshot = incoming.native.clone();
        drop(incoming);
        Ok(native.bootstrap(snapshot))
    }
}

#[pymethods]
impl PyConfidenceInterval {
    #[new]
    #[pyo3(signature = (*, level = 0.95, bootstrap = omitted()),
        text_signature = "(*, level=0.95, bootstrap=...)")]
    fn new(py: Python<'_>, level: f64, bootstrap: Py<PyAny>) -> PyResult<Self> {
        let bootstrap = &bootstrap.into_bound(py);
        let native = core::stats::ErrorBar::confidence_interval()
            .level(level)
            .map_err(native_error)?;
        Ok(Self {
            native: interval_bootstrap(native, bootstrap)?,
        })
    }

    #[getter]
    fn level(&self) -> f64 {
        self.native.get_level()
    }

    #[getter]
    fn bootstrap(&self) -> Option<PyBootstrap> {
        self.native
            .get_bootstrap()
            .cloned()
            .map(|native| PyBootstrap { native })
    }

    #[pyo3(signature = (*, level = omitted(), bootstrap = omitted()),
        text_signature = "($self, *, level=..., bootstrap=...)")]
    fn copy_with(&self, py: Python<'_>, level: Py<PyAny>, bootstrap: Py<PyAny>) -> PyResult<Self> {
        let level = &level.into_bound(py);
        let bootstrap = &bootstrap.into_bound(py);
        let mut native = self.native.clone();
        if !is_omitted(level) {
            native = native.level(level.extract()?).map_err(native_error)?;
        }
        Ok(Self {
            native: interval_bootstrap(native, bootstrap)?,
        })
    }
}

#[pyclass(
    name = "Bandwidth",
    module = "lichtung_plot.stats",
    eq,
    skip_from_py_object
)]
pub(crate) struct PyBandwidth {
    native: core::stats::Bandwidth,
    roots: CallbackRoots,
}

impl PartialEq for PyBandwidth {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
    }
}

impl PyBandwidth {
    pub(crate) fn from_native(
        py: Python<'_>,
        native: &core::stats::Bandwidth,
        roots: &[Py<CallbackHolder>],
    ) -> PyResult<Self> {
        Ok(Self {
            native: native.clone(),
            roots: crate::callbacks::clone_live_roots(py, roots)?,
        })
    }

    fn custom(callback: &Bound<'_, PyAny>, factor: bool) -> PyResult<Self> {
        let (native, roots) = sample::bandwidth_function(callback, factor)?;
        Ok(Self { native, roots })
    }
}

#[pymethods]
impl PyBandwidth {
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

    /// Select an absolute width in sample units from the observations.
    #[staticmethod]
    fn function(callback: &Bound<'_, PyAny>) -> PyResult<Self> {
        Self::custom(callback, false)
    }

    /// Multiply the sample standard deviation by a positive callback result.
    #[staticmethod]
    fn factor_function(callback: &Bound<'_, PyAny>) -> PyResult<Self> {
        Self::custom(callback, true)
    }

    /// The callable used by a custom policy.
    #[getter]
    fn callback(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match self.native {
            core::stats::Bandwidth::Function(_) | core::stats::Bandwidth::FactorFunction(_) => {
                function_value(py, &self.roots).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// Scott's bandwidth rule using the sample standard deviation.
    #[staticmethod]
    fn scott() -> Self {
        Self {
            roots: Vec::new(),
            native: core::stats::Bandwidth::Scott,
        }
    }

    /// Silverman's bandwidth rule using the sample standard deviation.
    #[staticmethod]
    fn silverman() -> Self {
        Self {
            roots: Vec::new(),
            native: core::stats::Bandwidth::Silverman,
        }
    }

    /// Explicit positive bandwidth in the original measurement unit.
    #[staticmethod]
    fn absolute(#[pyo3(from_py_with = crate::input::numeric_argument)] h: f64) -> PyResult<Self> {
        if !h.is_finite() || h <= 0.0 {
            return Err(crate::data_error(
                "absolute bandwidth must be positive and finite",
            ));
        }
        Ok(Self {
            roots: Vec::new(),
            native: core::stats::Bandwidth::Absolute(h),
        })
    }

    /// Selected bandwidth rule.
    #[getter]
    fn kind(&self) -> PyResult<&'static str> {
        match self.native {
            core::stats::Bandwidth::Scott => Ok("scott"),
            core::stats::Bandwidth::Silverman => Ok("silverman"),
            core::stats::Bandwidth::Absolute(_) => Ok("absolute"),
            core::stats::Bandwidth::Function(_) => Ok("function"),
            core::stats::Bandwidth::FactorFunction(_) => Ok("factor_function"),
            _ => Err(PyTypeError::new_err("unsupported native bandwidth policy")),
        }
    }

    /// Explicit absolute width, absent for automatic rules.
    #[getter]
    fn h(&self) -> PyResult<Option<f64>> {
        match self.native {
            core::stats::Bandwidth::Absolute(h) => Ok(Some(h)),
            core::stats::Bandwidth::Scott
            | core::stats::Bandwidth::Silverman
            | core::stats::Bandwidth::Function(_)
            | core::stats::Bandwidth::FactorFunction(_) => Ok(None),
            _ => Err(PyTypeError::new_err("unsupported native bandwidth policy")),
        }
    }
}

/// Capture a reusable width policy without evaluating it.
pub(crate) fn bandwidth(
    value: &Bound<'_, PyAny>,
) -> PyResult<(core::stats::Bandwidth, CallbackRoots)> {
    if let Ok(b) = value.extract::<PyRef<'_, PyBandwidth>>() {
        return Ok((
            b.native.clone(),
            crate::callbacks::clone_live_roots(value.py(), &b.roots)?,
        ));
    }
    if value.is_callable() {
        return sample::bandwidth_function(value, false);
    }
    let native = if let Ok(name) = value.extract::<&str>() {
        match name {
            "scott"=>core::stats::Bandwidth::Scott,
            "silverman"=>core::stats::Bandwidth::Silverman,
            _=>return Err(PyValueError::new_err("bandwidth must be 'scott', 'silverman', Bandwidth, a callable or a positive number")),
        }
    } else {
        core::stats::Bandwidth::Absolute(crate::input::numeric_argument::<f64>(value)?)
    };
    Ok((native, Vec::new()))
}

/// Return the public Python Kernel enum value for one native kernel.
pub(crate) fn kernel_object(py: Python<'_>, kernel: core::stats::Kernel) -> PyResult<Py<PyAny>> {
    let name = match kernel {
        core::stats::Kernel::Gaussian => "gaussian",
        core::stats::Kernel::Epanechnikov => "epanechnikov",
        core::stats::Kernel::Triangular => "triangular",
        core::stats::Kernel::Uniform => "uniform",
        _ => return Err(PyTypeError::new_err("unsupported native density kernel")),
    };
    super::data::enum_member(py, "lichtung_plot.stats", "Kernel", name)
}

/// Snapshot one complete sample-only policy before its consumer borrows an owner.
pub(crate) fn error_bar(
    value: &Bound<'_, PyAny>,
) -> PyResult<(core::stats::ErrorBar, CallbackRoots)> {
    if value.is_callable() {
        return sample::interval_function(value);
    }
    Ok((builtin_error_bar(value)?, Vec::new()))
}

fn builtin_error_bar(value: &Bound<'_, PyAny>) -> PyResult<core::stats::ErrorBar> {
    if let Ok(value) = value.extract::<PyRef<'_, PyStandardDeviation>>() {
        let native = value.native;
        drop(value);
        return Ok(native.into());
    }
    if let Ok(value) = value.extract::<PyRef<'_, PyStandardError>>() {
        let native = value.native;
        drop(value);
        return Ok(native.into());
    }
    if let Ok(value) = value.extract::<PyRef<'_, PyPercentileInterval>>() {
        let native = value.native;
        drop(value);
        return Ok(native.into());
    }
    if let Ok(value) = value.extract::<PyRef<'_, PyConfidenceInterval>>() {
        let native = value.native.clone();
        drop(value);
        return Ok(native.into());
    }
    if value.is_instance_of::<PyString>() && value.extract::<&str>()? == "hidden" {
        return Ok(core::stats::ErrorBar::hidden());
    }
    Err(PyTypeError::new_err(
        "error_bar must be StandardDeviation, StandardError, PercentileInterval, ConfidenceInterval, a callable, or 'hidden'",
    ))
}

pub(crate) fn summary(value: &Bound<'_, PyAny>) -> PyResult<(core::stats::Summary, CallbackRoots)> {
    if value.is_callable() {
        return sample::summary_function(value);
    }
    Ok((builtin_summary(value)?, Vec::new()))
}

fn builtin_summary(value: &Bound<'_, PyAny>) -> PyResult<core::stats::Summary> {
    if let Ok(name) = value.extract::<&str>() {
        return match name {
            "mean" => Ok(core::stats::Summary::Mean),
            "median" => Ok(core::stats::Summary::Median),
            "sum" => Ok(core::stats::Summary::Sum),
            _ => Err(PyValueError::new_err(
                "statistic must be 'mean', 'median', 'sum', ('quantile', q), or a callable",
            )),
        };
    }
    let wrapper = value.cast::<PyTuple>().map_err(|_| {
        PyTypeError::new_err(
            "statistic must be 'mean', 'median', 'sum', ('quantile', q), or a callable",
        )
    })?;
    if wrapper.len() != 2 {
        return Err(PyValueError::new_err(
            "statistic tuple must have exactly 2 elements ('quantile', q)",
        ));
    }
    let name: String = wrapper.get_item(0)?.extract()?;
    if name != "quantile" {
        return Err(PyValueError::new_err(
            "statistic tuple must be ('quantile', q)",
        ));
    }
    let q: f64 = crate::input::numeric_argument(&wrapper.get_item(1)?)?;
    if !q.is_finite() || !(0.0..=1.0).contains(&q) {
        return Err(crate::native_error(core::Error::Data(
            format!("statistic quantile must be finite and in [0, 1], got {q}").into(),
        )));
    }
    Ok(core::stats::Summary::Quantile(q))
}

fn function_value(py: Python<'_>, roots: &[Py<CallbackHolder>]) -> PyResult<Py<PyAny>> {
    let [holder] = roots else {
        return Err(pyo3::exceptions::PyRuntimeError::new_err(
            "sample callback is unavailable",
        ));
    };
    holder.try_borrow(py)?.callable(py)
}

pub(crate) fn error_bar_value(
    py: Python<'_>,
    policy: &core::stats::ErrorBar,
    roots: &[Py<CallbackHolder>],
) -> PyResult<Py<PyAny>> {
    use core::stats::ErrorBarKind as K;
    Ok(match policy.kind() {
        K::Hidden => PyString::new(py, "hidden").into_any().unbind(),
        K::StandardDeviation(v) => Py::new(py, PyStandardDeviation { native: *v })?.into_any(),
        K::StandardError(v) => Py::new(py, PyStandardError { native: *v })?.into_any(),
        K::PercentileInterval(v) => Py::new(py, PyPercentileInterval { native: *v })?.into_any(),
        K::ConfidenceInterval(v) => {
            Py::new(py, PyConfidenceInterval { native: v.clone() })?.into_any()
        }
        K::Function(_) => function_value(py, roots)?,
        _ => {
            return Err(PyTypeError::new_err(
                "unsupported native sample error policy",
            ))
        }
    })
}

/// Project one configured native summary statistic back to its Python spelling.
pub(crate) fn summary_value(
    py: Python<'_>,
    summary: &core::stats::Summary,
    roots: &[Py<CallbackHolder>],
) -> PyResult<Py<PyAny>> {
    Ok(match summary {
        core::stats::Summary::Function(_) => function_value(py, roots)?,
        core::stats::Summary::Mean => PyString::new(py, "mean").into_any().unbind(),
        core::stats::Summary::Median => PyString::new(py, "median").into_any().unbind(),
        core::stats::Summary::Sum => PyString::new(py, "sum").into_any().unbind(),
        core::stats::Summary::Quantile(q) => PyTuple::new(
            py,
            [
                PyString::new(py, "quantile").into_any(),
                PyFloat::new(py, *q).into_any(),
            ],
        )?
        .into_any()
        .unbind(),
    })
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyBandwidth>()?;
    m.add_class::<super::PyStandardDeviation>()?;
    m.add_class::<super::PyStandardError>()?;
    m.add_class::<super::PyPercentileInterval>()?;
    m.add_class::<super::PyBootstrap>()?;
    m.add_class::<super::PyConfidenceInterval>()
}
