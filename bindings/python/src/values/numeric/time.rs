//! Exact temporal tick policies, contextual formatting and revocable callback views.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, ThreadId};

use lichtung_plot as core;
use lichtung_plot::coordinates::{CalendarAmbiguous, CalendarNonexistent};
use lichtung_plot::formatting::{TimeFormat, TimeGranularity};
use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyMapping, PyMappingProxy, PyTuple};
use pyo3::{PyTraverseError, PyVisit};

use super::{callbacks, cleared, native_error, CallbackRoots};
use crate::values::data::{
    axis_value_object, date_object, temporal_date, temporal_duration, PyDuration, PyTimeZone,
};

fn parse_calendar_unit(unit: &str) -> PyResult<core::coordinates::CalendarUnit> {
    match unit {
        "year" => Ok(core::coordinates::CalendarUnit::Year),
        "quarter" => Ok(core::coordinates::CalendarUnit::Quarter),
        "month" => Ok(core::coordinates::CalendarUnit::Month),
        "week" => Ok(core::coordinates::CalendarUnit::Week),
        "day" => Ok(core::coordinates::CalendarUnit::Day),
        "hour" => Ok(core::coordinates::CalendarUnit::Hour),
        "minute" => Ok(core::coordinates::CalendarUnit::Minute),
        "second" => Ok(core::coordinates::CalendarUnit::Second),
        _ => Err(PyValueError::new_err(format!(
            "calendar unit must be 'year', 'quarter', 'month', 'week', 'day', 'hour', 'minute', or 'second'; got {unit:?}"
        ))),
    }
}

fn calendar_unit_name(unit: core::coordinates::CalendarUnit) -> &'static str {
    match unit {
        core::coordinates::CalendarUnit::Year => "year",
        core::coordinates::CalendarUnit::Quarter => "quarter",
        core::coordinates::CalendarUnit::Month => "month",
        core::coordinates::CalendarUnit::Week => "week",
        core::coordinates::CalendarUnit::Day => "day",
        core::coordinates::CalendarUnit::Hour => "hour",
        core::coordinates::CalendarUnit::Minute => "minute",
        core::coordinates::CalendarUnit::Second => "second",
    }
}

fn context_flag(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(value.cast::<PyBool>()?.is_true())
}

fn overrides(
    mapping: Option<&Bound<'_, PyMapping>>,
    slot: &str,
) -> PyResult<Vec<(TimeGranularity, String)>> {
    let Some(mapping) = mapping else {
        return Ok(Vec::new());
    };
    mapping
        .items()?
        .iter()
        .map(|item| {
            let (name, pattern) = item.extract::<(String, String)>().map_err(|_| {
                PyTypeError::new_err(format!(
                    "{slot} must map time granularity names to pattern strings"
                ))
            })?;
            Ok((
                TimeGranularity::parse(&name).map_err(native_error)?,
                pattern,
            ))
        })
        .collect()
}

fn read_overrides<'py>(
    py: Python<'py>,
    overrides: Option<&BTreeMap<TimeGranularity, String>>,
) -> PyResult<Option<Bound<'py, PyMappingProxy>>> {
    let Some(overrides) = overrides else {
        return Ok(None);
    };
    let result = PyDict::new(py);
    for (level, pattern) in overrides {
        result.set_item(level.as_str(), pattern)?;
    }
    Ok(Some(PyMappingProxy::new(py, result.as_mapping())))
}

#[pyclass(
    name = "TimeFormat",
    module = "lichtung_plot.formatting",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PyTimeFormat {
    native: TimeFormat,
}

#[pymethods]
impl PyTimeFormat {
    #[new]
    fn new(pattern: &str) -> PyResult<Self> {
        Ok(Self {
            native: TimeFormat::pattern(pattern).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn pattern(pattern: &str) -> PyResult<Self> {
        Self::new(pattern)
    }

    /// Format a complete temporal tick set, optionally sharing date and zone context.
    /// Overrides are strftime patterns keyed by formatting granularity.
    #[staticmethod]
    #[pyo3(signature = (*, locale=None, show_context=true, formats=None, zero_formats=None, context_formats=None))]
    fn concise(
        locale: Option<&str>,
        #[pyo3(from_py_with = context_flag)] show_context: bool,
        formats: Option<&Bound<'_, PyMapping>>,
        zero_formats: Option<&Bound<'_, PyMapping>>,
        context_formats: Option<&Bound<'_, PyMapping>>,
    ) -> PyResult<Self> {
        let mut native = TimeFormat::concise().show_context(show_context);
        if let Some(tag) = locale {
            native = native.locale(tag).map_err(native_error)?;
        }
        let native = native
            .formats(overrides(formats, "formats")?)
            .map_err(native_error)?
            .zero_formats(overrides(zero_formats, "zero_formats")?)
            .map_err(native_error)?
            .context_formats(overrides(context_formats, "context_formats")?)
            .map_err(native_error)?;
        Ok(Self { native })
    }

    fn get_pattern(&self) -> Option<&str> {
        self.native.get_pattern()
    }

    #[getter]
    fn is_concise(&self) -> bool {
        self.native.is_concise()
    }

    #[getter]
    fn locale(&self) -> Option<&str> {
        self.native.get_locale()
    }

    #[getter]
    fn show_context(&self) -> Option<bool> {
        self.native.get_show_context()
    }

    #[getter]
    fn formats<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyMappingProxy>>> {
        read_overrides(py, self.native.get_formats())
    }

    #[getter]
    fn zero_formats<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyMappingProxy>>> {
        read_overrides(py, self.native.get_zero_formats())
    }

    #[getter]
    fn context_formats<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Option<Bound<'py, PyMappingProxy>>> {
        read_overrides(py, self.native.get_context_formats())
    }
}

#[pyclass(name = "TimeTickContext", module = "lichtung_plot.coordinates")]
pub(crate) struct PyTimeTickContext {
    active: Arc<AtomicBool>,
    thread: ThreadId,
    axis: String,
    span_pixels: f64,
    display_zone: Option<core::data::TimeZone>,
    lower: core::coordinates::AxisValue,
    upper: core::coordinates::AxisValue,
    owner_shared: bool,
    layer_slot: core::elements::LayerSlot,
    owner_canvas: Option<(usize, usize)>,
}

impl PyTimeTickContext {
    pub(crate) fn new(
        view: &core::coordinates::TimeTickContext<'_>,
        active: Arc<AtomicBool>,
    ) -> Self {
        let axis = match view.axis() {
            core::coordinates::AxisRef::X => "x".to_owned(),
            core::coordinates::AxisRef::Y => "y".to_owned(),
            core::coordinates::AxisRef::Secondary { side, index } => {
                format!("{}:{index}", side.as_str())
            }
            core::coordinates::AxisRef::Floating(name) => format!("floating:{name}"),
            _ => "unknown".to_owned(),
        };
        let (lower, upper) = view.domain();
        let owner = view.owner();
        Self {
            active,
            thread: thread::current().id(),
            axis,
            span_pixels: view.span_pixels(),
            display_zone: view.display_zone().cloned(),
            lower: lower.clone(),
            upper: upper.clone(),
            owner_shared: owner.is_shared(),
            layer_slot: owner.layer_slot(),
            owner_canvas: owner.canvas_cell(),
        }
    }

    fn check(&self) -> PyResult<()> {
        if self.thread != thread::current().id() {
            return Err(PyRuntimeError::new_err(
                "time tick context belongs to another thread",
            ));
        }
        if !self.active.load(Ordering::Acquire) {
            return Err(PyRuntimeError::new_err(
                "callback context is no longer active in its originating operation",
            ));
        }
        Ok(())
    }
}

#[pymethods]
impl PyTimeTickContext {
    #[getter]
    fn axis(&self) -> PyResult<String> {
        self.check()?;
        Ok(self.axis.clone())
    }

    #[getter]
    fn span_pixels(&self) -> PyResult<f64> {
        self.check()?;
        Ok(self.span_pixels)
    }

    #[getter]
    fn display_zone(&self) -> PyResult<Option<PyTimeZone>> {
        self.check()?;
        Ok(self
            .display_zone
            .clone()
            .map(|native| PyTimeZone { native }))
    }

    #[getter]
    fn lower(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.check()?;
        axis_value_object(py, &self.lower)
    }

    #[getter]
    fn upper(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.check()?;
        axis_value_object(py, &self.upper)
    }

    #[getter]
    fn domain<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check()?;
        let lo = axis_value_object(py, &self.lower)?;
        let hi = axis_value_object(py, &self.upper)?;
        PyTuple::new(py, [lo, hi])
    }

    #[getter]
    fn is_shared(&self) -> PyResult<bool> {
        self.check()?;
        Ok(self.owner_shared)
    }

    #[getter]
    fn layer_slot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.check()?;
        crate::values::data::access::layer_slot_object(py, self.layer_slot)
    }

    #[getter]
    fn canvas_cell(&self) -> PyResult<Option<(usize, usize)>> {
        self.check()?;
        Ok(self.owner_canvas)
    }
}

#[pyclass(name = "TimeTicks", module = "lichtung_plot.coordinates", weakref)]
pub(crate) struct PyTimeTicks {
    native: Option<core::coordinates::TimeTicks>,
    roots: CallbackRoots,
}

impl PyTimeTicks {
    fn plain(native: core::coordinates::TimeTicks) -> Self {
        Self::from_parts(native, Vec::new())
    }

    pub(crate) fn from_parts(native: core::coordinates::TimeTicks, roots: CallbackRoots) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    fn live_native(&self, py: Python<'_>) -> PyResult<&core::coordinates::TimeTicks> {
        let native = self.native.as_ref().ok_or_else(cleared)?;
        callbacks::ensure_live(py, &self.roots)?;
        Ok(native)
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(core::coordinates::TimeTicks, CallbackRoots)> {
        let native = self.live_native(py)?;
        Ok((native.clone(), callbacks::clone_roots(py, &self.roots)?))
    }
}

fn apply_options(
    mut native: core::coordinates::TimeTicks,
    zone: Option<PyRef<'_, PyTimeZone>>,
    format: Option<&Bound<'_, PyAny>>,
) -> PyResult<core::coordinates::TimeTicks> {
    if let Some(zone) = zone {
        native = native.zone(zone.native.clone()).map_err(native_error)?;
    }
    if let Some(fmt) = format {
        let parsed = if let Ok(tf) = fmt.extract::<PyRef<'_, PyTimeFormat>>() {
            tf.native.clone()
        } else if let Ok(pattern) = fmt.extract::<String>() {
            TimeFormat::pattern(pattern).map_err(native_error)?
        } else {
            return Err(PyTypeError::new_err(
                "format must be a TimeFormat or pattern str",
            ));
        };
        native = native.format(parsed);
    }
    Ok(native)
}

#[pymethods]
impl PyTimeTicks {
    #[new]
    #[pyo3(signature = (*, zone=None, format=None))]
    fn new(
        zone: Option<PyRef<'_, PyTimeZone>>,
        format: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        Ok(Self::plain(apply_options(
            core::coordinates::TimeTicks::automatic(),
            zone,
            format,
        )?))
    }

    #[staticmethod]
    #[pyo3(signature = (*, zone=None, format=None))]
    fn automatic(
        zone: Option<PyRef<'_, PyTimeZone>>,
        format: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        Self::new(zone, format)
    }

    #[staticmethod]
    #[pyo3(signature = (unit, *, step=1, ambiguous="both", nonexistent=None, week_anchor=None, zone=None, format=None))]
    fn calendar(
        unit: &str,
        #[pyo3(from_py_with = crate::input::numeric_argument)] step: u32,
        ambiguous: &str,
        nonexistent: Option<&str>,
        week_anchor: Option<&Bound<'_, PyAny>>,
        zone: Option<PyRef<'_, PyTimeZone>>,
        format: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let unit = parse_calendar_unit(unit)?;
        let mut native = core::coordinates::TimeTicks::calendar(unit)
            .step(step)
            .and_then(|ticks| ticks.ambiguous(CalendarAmbiguous::parse(ambiguous)?))
            .map_err(native_error)?;
        if let Some(anchor) = week_anchor {
            native = native
                .week_anchor(temporal_date(anchor)?)
                .map_err(native_error)?;
        }
        if let Some(name) = nonexistent {
            native = native
                .nonexistent(CalendarNonexistent::parse(name).map_err(native_error)?)
                .map_err(native_error)?;
        }
        Ok(Self::plain(apply_options(native, zone, format)?))
    }

    #[staticmethod]
    #[pyo3(signature = (step, *, zone=None, format=None))]
    fn elapsed(
        step: &Bound<'_, PyAny>,
        zone: Option<PyRef<'_, PyTimeZone>>,
        format: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let duration = temporal_duration(step)?;
        let native = core::coordinates::TimeTicks::elapsed(duration).map_err(native_error)?;
        Ok(Self::plain(apply_options(native, zone, format)?))
    }

    #[staticmethod]
    #[pyo3(signature = (callback, *, zone=None, format=None))]
    fn function(
        py: Python<'_>,
        callback: &Bound<'_, PyAny>,
        zone: Option<PyRef<'_, PyTimeZone>>,
        format: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let (native, roots) = callbacks::time_tick_function(py, callback)?;
        let native = apply_options(native, zone, format)?;
        Ok(Self::from_parts(native, roots))
    }

    fn with_step(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] step: u32,
    ) -> PyResult<Self> {
        let (native, roots) = self.snapshot(py)?;
        Ok(Self {
            native: Some(native.step(step).map_err(native_error)?),
            roots,
        })
    }

    fn with_ambiguous(&self, py: Python<'_>, ambiguous: &str) -> PyResult<Self> {
        let (native, roots) = self.snapshot(py)?;
        let choice = CalendarAmbiguous::parse(ambiguous).map_err(native_error)?;
        Ok(Self::from_parts(
            native.ambiguous(choice).map_err(native_error)?,
            roots,
        ))
    }

    fn with_nonexistent(&self, py: Python<'_>, nonexistent: &str) -> PyResult<Self> {
        let (native, roots) = self.snapshot(py)?;
        let choice = CalendarNonexistent::parse(nonexistent).map_err(native_error)?;
        Ok(Self::from_parts(
            native.nonexistent(choice).map_err(native_error)?,
            roots,
        ))
    }

    fn with_week_anchor(slf: &Bound<'_, Self>, week_anchor: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots) = slf.try_borrow()?.snapshot(slf.py())?;
        Ok(Self::from_parts(
            native
                .week_anchor(temporal_date(week_anchor)?)
                .map_err(native_error)?,
            roots,
        ))
    }

    fn with_zone(&self, py: Python<'_>, zone: &PyTimeZone) -> PyResult<Self> {
        let (native, roots) = self.snapshot(py)?;
        Ok(Self {
            native: Some(native.zone(zone.native.clone()).map_err(native_error)?),
            roots,
        })
    }

    fn with_format(slf: &Bound<'_, Self>, format: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots) = slf.try_borrow()?.snapshot(slf.py())?;
        Ok(Self {
            native: Some(apply_options(native, None, Some(format))?),
            roots,
        })
    }

    #[getter]
    fn is_automatic(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.is_automatic())
    }

    #[getter]
    fn is_function(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.is_function())
    }

    #[getter]
    fn unit(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self
            .live_native(py)?
            .get_calendar_unit()
            .map(calendar_unit_name))
    }

    #[getter]
    fn step(&self, py: Python<'_>) -> PyResult<Option<u32>> {
        Ok(self.live_native(py)?.get_step())
    }

    #[getter]
    fn ambiguous(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self
            .live_native(py)?
            .get_ambiguous()
            .map(CalendarAmbiguous::as_str))
    }

    #[getter]
    fn nonexistent(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self
            .live_native(py)?
            .get_nonexistent()
            .map(CalendarNonexistent::as_str))
    }

    #[getter]
    fn week_anchor(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.live_native(py)?
            .get_week_anchor()
            .map(|d| date_object(py, d))
            .transpose()
    }

    #[getter]
    fn elapsed_step(&self, py: Python<'_>) -> PyResult<Option<PyDuration>> {
        Ok(self
            .live_native(py)?
            .get_elapsed()
            .map(|native| PyDuration { native }))
    }

    #[getter]
    fn zone(&self, py: Python<'_>) -> PyResult<Option<PyTimeZone>> {
        Ok(self
            .live_native(py)?
            .get_zone()
            .cloned()
            .map(|native| PyTimeZone { native }))
    }

    #[getter]
    fn format(&self, py: Python<'_>) -> PyResult<Option<PyTimeFormat>> {
        Ok(self
            .live_native(py)?
            .get_format()
            .cloned()
            .map(|native| PyTimeFormat { native }))
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) -> PyResult<()> {
        let retired = {
            let mut value = slf.try_borrow_mut()?;
            (value.native.take(), std::mem::take(&mut value.roots))
        };
        drop(retired);
        Ok(())
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyTimeFormat>()?;
    module.add_class::<PyTimeTickContext>()?;
    module.add_class::<PyTimeTicks>()
}
