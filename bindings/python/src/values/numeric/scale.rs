//! Continuous axis scales, open-interval axis breaks, and minor tick specifications.

use lichtung_plot as core;
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyString;
use pyo3::{PyTraverseError, PyVisit};

use super::{cleared, PyNumericFormat};
use crate::callbacks::{self, CallbackRoots};
use crate::native_error;

/// Immutable monotonic 1D axis scale with GC-visible roots for custom callbacks.
#[pyclass(name = "AxisScale", module = "lichtung_plot.coordinates", weakref)]
pub(crate) struct PyAxisScale {
    native: Option<core::coordinates::AxisScale>,
    roots: CallbackRoots,
}

impl PyAxisScale {
    fn plain(native: core::coordinates::AxisScale) -> Self {
        Self {
            native: Some(native),
            roots: Vec::new(),
        }
    }

    pub(crate) fn from_parts(native: core::coordinates::AxisScale, roots: CallbackRoots) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    fn live_native(&self, py: Python<'_>) -> PyResult<&core::coordinates::AxisScale> {
        let native = self.native.as_ref().ok_or_else(cleared)?;
        callbacks::ensure_live(py, &self.roots)?;
        Ok(native)
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(core::coordinates::AxisScale, CallbackRoots)> {
        let native = self.live_native(py)?;
        Ok((native.clone(), callbacks::clone_roots(py, &self.roots)?))
    }
}

pub(crate) fn extract_axis_scale(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
) -> PyResult<(core::coordinates::AxisScale, CallbackRoots)> {
    if value.is_instance_of::<PyString>() {
        let name = value.extract::<&str>()?;
        let scale = match name {
            "linear" => core::coordinates::AxisScale::Linear,
            "log10" => core::coordinates::AxisScale::Log10,
            "logit" => core::coordinates::AxisScale::Logit,
            _ => {
                return Err(PyValueError::new_err(format!(
                    "axis scale string must be 'linear', 'log10', or 'logit' (use AxisScale for parameterized scales); got {name:?}"
                )));
            }
        };
        return Ok((scale, Vec::new()));
    }
    if let Ok(scale) = value.extract::<PyRef<'_, PyAxisScale>>() {
        return scale.snapshot(py);
    }
    Err(PyTypeError::new_err(
        "axis scale must be 'linear', 'log10', 'logit', or an AxisScale instance",
    ))
}

#[pymethods]
impl PyAxisScale {
    #[staticmethod]
    fn linear() -> Self {
        Self::plain(core::coordinates::AxisScale::Linear)
    }

    #[staticmethod]
    fn log10() -> Self {
        Self::plain(core::coordinates::AxisScale::Log10)
    }

    #[staticmethod]
    fn log(#[pyo3(from_py_with = crate::input::numeric_argument)] base: f64) -> PyResult<Self> {
        core::coordinates::AxisScale::log(base)
            .map(Self::plain)
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (linthresh, *, linscale=1.0, base=10.0))]
    fn symlog(
        #[pyo3(from_py_with = crate::input::numeric_argument)] linthresh: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] linscale: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] base: f64,
    ) -> PyResult<Self> {
        core::coordinates::AxisScale::symlog(linthresh, linscale, base)
            .map(Self::plain)
            .map_err(native_error)
    }

    #[staticmethod]
    fn asinh(
        #[pyo3(from_py_with = crate::input::numeric_argument)] linear_width: f64,
    ) -> PyResult<Self> {
        core::coordinates::AxisScale::asinh(linear_width)
            .map(Self::plain)
            .map_err(native_error)
    }

    #[staticmethod]
    fn logit() -> Self {
        Self::plain(core::coordinates::AxisScale::Logit)
    }

    #[staticmethod]
    fn function(
        py: Python<'_>,
        forward: &Bound<'_, PyAny>,
        inverse: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let (native, roots) = callbacks::scale_functions(py, forward, inverse)?;
        Ok(Self::from_parts(native, roots))
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(self.live_native(py)?.kind_name())
    }

    #[getter]
    fn base(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match *self.live_native(py)? {
            core::coordinates::AxisScale::Log10 => Some(10.0),
            core::coordinates::AxisScale::Log { base }
            | core::coordinates::AxisScale::SymLog { base, .. } => Some(base),
            _ => None,
        })
    }

    #[getter]
    fn linthresh(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match *self.live_native(py)? {
            core::coordinates::AxisScale::SymLog { linthresh, .. } => Some(linthresh),
            _ => None,
        })
    }

    #[getter]
    fn linscale(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match *self.live_native(py)? {
            core::coordinates::AxisScale::SymLog { linscale, .. } => Some(linscale),
            _ => None,
        })
    }

    #[getter]
    fn linear_width(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match *self.live_native(py)? {
            core::coordinates::AxisScale::Asinh { linear_width } => Some(linear_width),
            _ => None,
        })
    }

    fn __eq__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        let Ok(other) = other.extract::<PyRef<'_, Self>>() else {
            return Ok(false);
        };
        Ok(self.live_native(py)? == other.live_native(py)?)
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(match *self.live_native(py)? {
            core::coordinates::AxisScale::Linear => "AxisScale.linear()".to_owned(),
            core::coordinates::AxisScale::Log10 => "AxisScale.log10()".to_owned(),
            core::coordinates::AxisScale::Log { base } => format!("AxisScale.log({base})"),
            core::coordinates::AxisScale::SymLog {
                linthresh,
                linscale,
                base,
            } => format!("AxisScale.symlog({linthresh}, linscale={linscale}, base={base})"),
            core::coordinates::AxisScale::Asinh { linear_width } => {
                format!("AxisScale.asinh({linear_width})")
            }
            core::coordinates::AxisScale::Logit => "AxisScale.logit()".to_owned(),
            core::coordinates::AxisScale::Function(_) => "AxisScale.function(...)".to_owned(),
            _ => "AxisScale(...)".to_owned(),
        })
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = if let Ok(mut inner) = slf.try_borrow_mut() {
            Some((inner.native.take(), std::mem::take(&mut inner.roots)))
        } else {
            None
        };
        drop(dropped);
    }
}

/// Strictly open finite interval `(lower, upper)` removed from a continuous axis.
#[pyclass(name = "AxisInterval", module = "lichtung_plot.coordinates", frozen)]
pub(crate) struct PyAxisInterval {
    pub(crate) native: core::coordinates::AxisInterval,
}

#[pymethods]
impl PyAxisInterval {
    #[staticmethod]
    fn open(
        #[pyo3(from_py_with = crate::input::numeric_argument)] lower: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] upper: f64,
    ) -> PyResult<Self> {
        core::coordinates::AxisInterval::open(lower, upper)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[getter]
    fn lower(&self) -> f64 {
        self.native.lower()
    }

    #[getter]
    fn upper(&self) -> f64 {
        self.native.upper()
    }

    fn contains_open(
        &self,
        #[pyo3(from_py_with = crate::input::numeric_argument)] value: f64,
    ) -> bool {
        self.native.contains_open(value)
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other
            .extract::<PyRef<'_, Self>>()
            .is_ok_and(|rhs| self.native == rhs.native)
    }

    fn __repr__(&self) -> String {
        format!(
            "AxisInterval.open({}, {})",
            self.native.lower(),
            self.native.upper()
        )
    }
}

/// Immutable minor-tick configuration with GC-visible format callback roots.
#[pyclass(name = "MinorTicks", module = "lichtung_plot.coordinates", weakref)]
pub(crate) struct PyMinorTicks {
    native: Option<core::coordinates::MinorTicks>,
    roots: CallbackRoots,
}

impl PyMinorTicks {
    fn plain(native: core::coordinates::MinorTicks) -> Self {
        Self {
            native: Some(native),
            roots: Vec::new(),
        }
    }

    pub(crate) fn from_parts(native: core::coordinates::MinorTicks, roots: CallbackRoots) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    fn live_native(&self, py: Python<'_>) -> PyResult<&core::coordinates::MinorTicks> {
        let native = self.native.as_ref().ok_or_else(cleared)?;
        callbacks::ensure_live(py, &self.roots)?;
        Ok(native)
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(core::coordinates::MinorTicks, CallbackRoots)> {
        let native = self.live_native(py)?;
        Ok((native.clone(), callbacks::clone_roots(py, &self.roots)?))
    }
}

#[pymethods]
impl PyMinorTicks {
    #[staticmethod]
    fn none() -> Self {
        Self::plain(core::coordinates::MinorTicks::none())
    }

    #[staticmethod]
    fn automatic() -> Self {
        Self::plain(core::coordinates::MinorTicks::automatic())
    }

    #[staticmethod]
    fn subdivisions(count: u32) -> PyResult<Self> {
        core::coordinates::MinorTicks::subdivisions(count)
            .map(Self::plain)
            .map_err(native_error)
    }

    #[staticmethod]
    fn log_subdivisions() -> Self {
        Self::plain(core::coordinates::MinorTicks::log_subdivisions())
    }

    #[staticmethod]
    fn positions(values: &Bound<'_, PyAny>) -> PyResult<Self> {
        let raw = callbacks::sequence_with_messages::<f64>(
            values,
            "minor tick positions must not be str",
            "minor tick positions must be an indexable sequence of finite floats",
        )?;
        core::coordinates::MinorTicks::positions(raw)
            .map(Self::plain)
            .map_err(native_error)
    }

    fn show_labels(&self, py: Python<'_>, visible: bool) -> PyResult<Self> {
        let (native, roots) = self.snapshot(py)?;
        Ok(Self::from_parts(native.show_labels(visible), roots))
    }

    fn format(&self, py: Python<'_>, format: Option<&PyNumericFormat>) -> PyResult<Self> {
        let native = self.live_native(py)?.clone();
        match format {
            Some(fmt) => {
                let (fmt_native, roots) = fmt.snapshot(py)?;
                Ok(Self::from_parts(native.format(Some(fmt_native)), roots))
            }
            None => Ok(Self::plain(native.format(None))),
        }
    }

    #[getter]
    fn is_enabled(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.is_enabled())
    }

    #[getter]
    fn labels_visible(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.labels_visible())
    }

    fn get_format(&self, py: Python<'_>) -> PyResult<Option<PyNumericFormat>> {
        let native = self.live_native(py)?;
        match native.get_format() {
            Some(fmt) => Ok(Some(PyNumericFormat::from_parts(
                fmt.clone(),
                callbacks::clone_roots(py, &self.roots)?,
            ))),
            None => Ok(None),
        }
    }

    fn __eq__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        let Ok(other) = other.extract::<PyRef<'_, Self>>() else {
            return Ok(false);
        };
        Ok(self.live_native(py)? == other.live_native(py)?)
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = if let Ok(mut inner) = slf.try_borrow_mut() {
            Some((inner.native.take(), std::mem::take(&mut inner.roots)))
        } else {
            None
        };
        drop(dropped);
    }
}

pub(crate) fn extract_aspect(value: &Bound<'_, PyAny>) -> PyResult<core::coordinates::Aspect> {
    if value.is_instance_of::<PyString>() {
        return match value.extract::<&str>()? {
            "auto" => Ok(core::coordinates::Aspect::Auto),
            "equal" => Ok(core::coordinates::Aspect::Equal),
            other => Err(PyValueError::new_err(format!(
                "aspect must be 'auto', 'equal', or a positive finite float; got {other:?}"
            ))),
        };
    }
    let ratio: f64 = crate::input::numeric_argument(value)?;
    core::coordinates::Aspect::ratio(ratio).map_err(native_error)
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyAxisScale>()?;
    module.add_class::<PyAxisInterval>()?;
    module.add_class::<PyMinorTicks>()
}
