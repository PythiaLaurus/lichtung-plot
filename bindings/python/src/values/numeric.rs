//! Complete native numeric policies, physical callback roots and owned results.

use lichtung_plot as core;
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

use super::{is_omitted, omitted, text_intent, PyText};
use crate::callbacks::{self, CallbackRoots};
use crate::native_error;

mod axis;
pub(crate) mod coords;
mod format;
mod labels;
mod locale;
mod precision;
mod prefixes;
pub(crate) mod scale;
mod ticks;
pub(crate) mod time;
mod unit;

pub(crate) use axis::{AxisRoots, PyAxis, PyGridLines, PyTicks};
pub(crate) use scale::{PyAxisInterval, PyMinorTicks};
pub(crate) use time::PyTimeTicks;

pub(crate) fn tick_policy_object(
    py: Python<'_>,
    policy: core::coordinates::AxisTickPolicy,
    roots: CallbackRoots,
) -> PyResult<Py<PyAny>> {
    use core::coordinates::AxisTickPolicy;
    match policy {
        AxisTickPolicy::Numeric(ticks) => {
            Ok(Py::new(py, PyTickGeneration::from_parts(ticks, roots))?.into_any())
        }
        AxisTickPolicy::Time(ticks) => {
            Ok(Py::new(py, PyTimeTicks::from_parts(ticks, roots))?.into_any())
        }
    }
}

fn cleared() -> PyErr {
    PyRuntimeError::new_err("numeric configuration has been cleared by garbage collection")
}

/// Python-immutable; only the GC clear slot can remove its retained native value.
#[pyclass(name = "NumericFormat", module = "lichtung_plot", weakref)]
pub(crate) struct PyNumericFormat {
    native: Option<core::NumericFormat>,
    roots: CallbackRoots,
}

impl PyNumericFormat {
    pub(crate) fn from_parts(native: core::NumericFormat, roots: CallbackRoots) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    fn live_native(&self, py: Python<'_>) -> PyResult<&core::NumericFormat> {
        let native = self.native.as_ref().ok_or_else(cleared)?;
        callbacks::ensure_live(py, &self.roots)?;
        Ok(native)
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(core::NumericFormat, CallbackRoots)> {
        let native = self.live_native(py)?;
        Ok((native.clone(), callbacks::clone_roots(py, &self.roots)?))
    }
}

/// Extract a `NumericFormat` or specifier `str` (parsed via `NumericFormat.from_specifier(...)`).
pub(crate) fn extract_numeric_format(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
) -> PyResult<(core::NumericFormat, CallbackRoots)> {
    if let Ok(fmt) = value.extract::<PyRef<'_, PyNumericFormat>>() {
        return fmt.snapshot(py);
    }
    if let Ok(specifier) = value.extract::<&str>() {
        let native = core::NumericFormat::from_specifier(specifier).map_err(native_error)?;
        return Ok((native, Vec::new()));
    }
    Err(pyo3::exceptions::PyTypeError::new_err(
        "format must be NumericFormat, a format specifier str, or None",
    ))
}

/// Extract an optional `NumericFormat | str | None`.
pub(crate) fn extract_optional_numeric_format(
    py: Python<'_>,
    value: Option<&Bound<'_, PyAny>>,
) -> PyResult<(Option<core::NumericFormat>, CallbackRoots)> {
    match value {
        None => Ok((None, Vec::new())),
        Some(obj) if obj.is_none() => Ok((None, Vec::new())),
        Some(obj) => {
            let (fmt, roots) = extract_numeric_format(py, obj)?;
            Ok((Some(fmt), roots))
        }
    }
}

#[pyclass(name = "TickGeneration", module = "lichtung_plot.coordinates", weakref)]
pub(crate) struct PyTickGeneration {
    native: Option<core::coordinates::TickGeneration>,
    roots: CallbackRoots,
}

impl PyTickGeneration {
    fn plain(native: core::coordinates::TickGeneration) -> Self {
        Self::from_parts(native, Vec::new())
    }

    pub(crate) fn from_parts(
        native: core::coordinates::TickGeneration,
        roots: CallbackRoots,
    ) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    fn live_native(&self, py: Python<'_>) -> PyResult<&core::coordinates::TickGeneration> {
        let native = self.native.as_ref().ok_or_else(cleared)?;
        callbacks::ensure_live(py, &self.roots)?;
        Ok(native)
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(core::coordinates::TickGeneration, CallbackRoots)> {
        let native = self.live_native(py)?;
        Ok((native.clone(), callbacks::clone_roots(py, &self.roots)?))
    }
}

#[pyclass(name = "TickPositions", module = "lichtung_plot.coordinates", frozen)]
pub(crate) struct PyTickPositions {
    pub(crate) native: core::coordinates::TickPositions,
}

#[pymethods]
impl PyTickPositions {
    #[staticmethod]
    fn data(values: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::coordinates::TickPositions::Data(callbacks::sequence(values)?),
        })
    }

    #[staticmethod]
    fn log10_exponents(values: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::coordinates::TickPositions::Log10Exponents(callbacks::sequence(values)?),
        })
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.native {
            core::coordinates::TickPositions::Data(_) => "data",
            core::coordinates::TickPositions::Log10Exponents(_) => "log10_exponents",
        }
    }

    #[getter]
    fn positions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        match &self.native {
            core::coordinates::TickPositions::Data(values)
            | core::coordinates::TickPositions::Log10Exponents(values) => PyTuple::new(py, values),
        }
    }

    #[pyo3(signature = (*, positions=omitted()),
        text_signature = "($self, *, positions=...)")]
    fn copy_with(&self, py: Python<'_>, positions: Py<PyAny>) -> PyResult<Self> {
        let positions = &positions.into_bound(py);
        if is_omitted(positions) {
            return Ok(Self {
                native: self.native.clone(),
            });
        }
        let values = callbacks::sequence(positions)?;
        Ok(Self {
            native: match self.native {
                core::coordinates::TickPositions::Data(_) => {
                    core::coordinates::TickPositions::Data(values)
                }
                core::coordinates::TickPositions::Log10Exponents(_) => {
                    core::coordinates::TickPositions::Log10Exponents(values)
                }
            },
        })
    }
}

#[pyclass(name = "NumericLabels", module = "lichtung_plot.formatting", frozen)]
pub(crate) struct PyNumericLabels {
    pub(crate) native: core::formatting::NumericLabels,
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    precision::register(module)?;
    locale::register(module)?;
    prefixes::register(module)?;
    unit::register(module)?;
    module.add_class::<PyNumericFormat>()?;
    module.add_class::<PyTickGeneration>()?;
    module.add_class::<PyTickPositions>()?;
    module.add_class::<PyNumericLabels>()?;
    axis::register(module)?;
    coords::register(module)?;
    scale::register(module)?;
    time::register(module)
}
