//! Python bindings for a native summary declaration and its interval policy.
use crate::{
    callbacks::{self, CallbackRoots},
    input::numeric_argument,
    native_error,
    values::{self, units::extract_unit},
};
use lichtung_plot::stats::{DisplayInterval, ErrorBarKind, IntervalMethod, Stat, Summary};
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::PyTuple,
};

#[pyclass(name = "DisplayInterval", module = "lichtung_plot.stats", weakref)]
pub(crate) struct PyDisplayInterval {
    pub(crate) native: DisplayInterval,
    pub(crate) roots: CallbackRoots,
}

impl PyDisplayInterval {
    fn builtin(native: DisplayInterval) -> PyResult<Self> {
        native.validate().map_err(native_error)?;
        Ok(Self {
            native,
            roots: Vec::new(),
        })
    }

    pub(crate) fn extract(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        if value.is_none() {
            return Self::builtin(DisplayInterval::None);
        }
        if let Ok(interval) = value.cast::<Self>() {
            let this = interval.try_borrow()?;
            return Ok(Self {
                native: this.native.clone(),
                roots: callbacks::clone_live_roots(value.py(), &this.roots)?,
            });
        }
        if value.is_callable() {
            return Self::function(value);
        }
        match value.extract::<&str>()? {
            "none" => Self::builtin(DisplayInterval::None),
            "sd" => Self::builtin(DisplayInterval::SD(1.)),
            "se" => Self::builtin(DisplayInterval::SE(1.)),
            "bootstrap" => Self::bootstrap(0.95, 1000, 0),
            _ => Err(PyValueError::new_err(
                "expected 'none', 'sd', 'se', 'bootstrap', a DisplayInterval, a callable or None",
            )),
        }
    }

    pub(crate) fn from_native_and_roots(
        py: Python<'_>,
        native: &DisplayInterval,
        roots: &[Py<callbacks::CallbackHolder>],
    ) -> PyResult<Option<Self>> {
        if matches!(native, DisplayInterval::None) {
            return Ok(None);
        }
        let cloned_roots = if matches!(native, DisplayInterval::Function(_)) {
            callbacks::clone_live_roots(py, roots)?
        } else {
            Vec::new()
        };
        Ok(Some(Self {
            native: native.clone(),
            roots: cloned_roots,
        }))
    }
}

pub(super) fn method_name(method: IntervalMethod) -> &'static str {
    match method {
        IntervalMethod::Quantile => "quantile",
        IntervalMethod::Hdi => "hdi",
        _ => unreachable!("known interval method"),
    }
}

#[pymethods]
impl PyDisplayInterval {
    #[staticmethod]
    #[pyo3(signature=(scale=1.0))]
    fn sd(#[pyo3(from_py_with = numeric_argument)] scale: f64) -> PyResult<Self> {
        Self::builtin(DisplayInterval::SD(scale))
    }
    #[staticmethod]
    #[pyo3(signature=(scale=1.0))]
    fn se(#[pyo3(from_py_with = numeric_argument)] scale: f64) -> PyResult<Self> {
        Self::builtin(DisplayInterval::SE(scale))
    }
    #[staticmethod]
    fn percentile(lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>) -> PyResult<Self> {
        Self::builtin(DisplayInterval::Percentile(
            numeric_argument(lower)?,
            numeric_argument(upper)?,
        ))
    }
    #[staticmethod]
    #[pyo3(signature=(*,level=0.95,resamples=1000,seed=0))]
    fn bootstrap(
        #[pyo3(from_py_with = numeric_argument)] level: f64,
        #[pyo3(from_py_with = numeric_argument)] resamples: usize,
        #[pyo3(from_py_with = numeric_argument)] seed: u64,
    ) -> PyResult<Self> {
        Self::builtin(DisplayInterval::Bootstrap {
            level,
            resamples,
            seed,
        })
    }
    #[staticmethod]
    #[pyo3(signature=(levels,*,method="quantile"))]
    fn levels(levels: &Bound<'_, PyAny>, method: &str) -> PyResult<Self> {
        let method = match method {
            "quantile" => IntervalMethod::Quantile,
            "hdi" => IntervalMethod::Hdi,
            _ => {
                return Err(PyValueError::new_err(
                    "interval method must be 'quantile' or 'hdi'",
                ))
            }
        };
        let levels = levels
            .try_iter()?
            .map(|v| numeric_argument(&v?))
            .collect::<PyResult<Vec<_>>>()?;
        Self::builtin(DisplayInterval::levels(levels, method).map_err(native_error)?)
    }
    #[staticmethod]
    fn function(callback: &Bound<'_, PyAny>) -> PyResult<Self> {
        if !callback.is_callable() {
            return Err(PyTypeError::new_err("expected a callable interval"));
        }
        let (policy, roots) = callbacks::sample::interval_function(callback)?;
        let ErrorBarKind::Function(f) = policy.kind() else {
            unreachable!("function policy")
        };
        Ok(Self {
            native: DisplayInterval::Function(f.clone()),
            roots,
        })
    }
    #[getter]
    fn kind(&self) -> &'static str {
        match &self.native {
            DisplayInterval::SD(_) => "sd",
            DisplayInterval::SE(_) => "se",
            DisplayInterval::Percentile(..) => "percentile",
            DisplayInterval::Bootstrap { .. } => "bootstrap",
            DisplayInterval::Function(_) => "function",
            DisplayInterval::Levels(_) => "levels",
            _ => unreachable!("known summary interval"),
        }
    }
    #[getter]
    fn method(&self) -> Option<&'static str> {
        if let DisplayInterval::Levels(spec) = &self.native {
            return Some(method_name(spec.method()));
        }
        None
    }
    fn get_levels<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match &self.native {
            DisplayInterval::Levels(spec) => PyTuple::new(py, spec.levels()).map(Some),
            _ => Ok(None),
        }
    }
    #[getter]
    fn callback(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.roots
            .first()
            .map(|root| root.try_borrow(py)?.callable(py))
            .transpose()
    }
    #[getter]
    fn scale(&self) -> Option<f64> {
        match self.native {
            DisplayInterval::SD(x) | DisplayInterval::SE(x) => Some(x),
            _ => None,
        }
    }
    #[getter]
    fn percentiles(&self) -> Option<(f64, f64)> {
        match self.native {
            DisplayInterval::Percentile(a, b) => Some((a, b)),
            _ => None,
        }
    }
    #[getter]
    fn level(&self) -> Option<f64> {
        match self.native {
            DisplayInterval::Bootstrap { level, .. } => Some(level),
            _ => None,
        }
    }
    #[getter]
    fn resamples(&self) -> Option<usize> {
        match self.native {
            DisplayInterval::Bootstrap { resamples, .. } => Some(resamples),
            _ => None,
        }
    }
    #[getter]
    fn seed(&self) -> Option<u64> {
        match self.native {
            DisplayInterval::Bootstrap { seed, .. } => Some(seed),
            _ => None,
        }
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 traversal requires an owned visitor"
    )]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }
    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = slf
            .try_borrow_mut()
            .ok()
            .map(|mut this| std::mem::take(&mut this.roots));
        drop(dropped);
    }
}

pub(super) fn summary(
    statistic: Option<&Bound<'_, PyAny>>,
    interval: Option<&Bound<'_, PyAny>>,
    missing: &str,
    output_unit: Option<&Bound<'_, PyAny>>,
) -> PyResult<super::function::PyStat> {
    let (center, mut roots) = statistic
        .map(values::summary)
        .transpose()?
        .unwrap_or((Summary::Mean, Vec::new()));
    let mut stat = Stat::summary(center);
    if let Some(v) = interval {
        let policy = PyDisplayInterval::extract(v)?;
        stat = stat.interval(policy.native);
        roots.extend(policy.roots);
    }
    if let Some(unit) = output_unit {
        stat = stat
            .output_unit(extract_unit(unit)?)
            .map_err(native_error)?;
    }
    match missing {
        "omit_null" => stat = stat.omit_null(),
        "error" => {}
        _ => {
            return Err(PyValueError::new_err(
                "missing must be 'error' or 'omit_null'",
            ))
        }
    }
    stat.validate().map_err(native_error)?;
    Ok(super::function::PyStat {
        native: stat.into(),
        roots,
    })
}

pub(super) fn interval_snapshot(
    py: Python<'_>,
    stat: &super::function::PyStat,
) -> PyResult<Option<PyDisplayInterval>> {
    let Some(native) = stat.native.get_interval() else {
        return Ok(None);
    };
    if matches!(native, DisplayInterval::None) {
        return Ok(None);
    }
    let roots = if matches!(native, DisplayInterval::Function(_)) {
        let i = usize::from(matches!(
            stat.native.get_statistic(),
            Some(Summary::Function(_))
        ));
        callbacks::clone_live_roots(py, &stat.roots[i..])?
    } else {
        Vec::new()
    };
    Ok(Some(PyDisplayInterval {
        native: native.clone(),
        roots,
    }))
}
