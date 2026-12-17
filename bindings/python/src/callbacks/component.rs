//! Scoped Python component layouts, native plans, fit misses and contexts.

use std::sync::Weak;

use lichtung_plot as core;
use pyo3::exceptions::{
    PyAttributeError, PyMemoryError, PyRuntimeError, PyTypeError, PyValueError,
};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes, PyString, PyTuple};

use super::gc::{self, CallbackCell, CallbackHolder};
use super::operation::{CallbackKind, CallbackSite};
use super::scope::{
    self, ComponentIntrinsicReply, ComponentIntrinsicRequest, ComponentMeasureReply,
    ComponentMeasureRequest, ContextKey,
};
use crate::input::numeric_argument;
use crate::values::layout_report::{PyInkExtent, PyRect};

fn invalid_reply() -> PyErr {
    PyRuntimeError::new_err("native component layout context returned an incompatible reply")
}

fn extract_pair(value: &Bound<'_, PyAny>, label: &str) -> PyResult<(f64, f64)> {
    if value.is_instance_of::<PyString>()
        || value.is_instance_of::<PyBytes>()
        || value.is_instance_of::<PyByteArray>()
    {
        return Err(PyTypeError::new_err(format!(
            "{label} must be a 2-element numeric pair"
        )));
    }
    let mut iter = value.try_iter()?;
    let Some(first) = iter.next() else {
        return Err(PyValueError::new_err(format!(
            "{label} requires exactly two numbers; got 0"
        )));
    };
    let first = first?;
    let Some(second) = iter.next() else {
        return Err(PyValueError::new_err(format!(
            "{label} requires exactly two numbers; got 1"
        )));
    };
    let second = second?;
    if let Some(extra) = iter.next() {
        let _ = extra?;
        return Err(PyValueError::new_err(format!(
            "{label} requires exactly two numbers"
        )));
    }
    Ok((numeric_argument(&first)?, numeric_argument(&second)?))
}

fn outcome_object(py: Python<'_>, outcome: core::layout::ComponentOutcome) -> PyResult<Py<PyAny>> {
    match outcome {
        core::layout::ComponentOutcome::Measured(native) => {
            Ok(Py::new(py, PyComponentPlan { native })?.into_any())
        }
        core::layout::ComponentOutcome::Miss(native) => {
            Ok(Py::new(py, PyComponentFitMiss { native })?.into_any())
        }
    }
}

fn miss_from_outcome(outcome: core::layout::ComponentOutcome) -> PyResult<PyComponentFitMiss> {
    match outcome {
        core::layout::ComponentOutcome::Miss(native) => Ok(PyComponentFitMiss { native }),
        core::layout::ComponentOutcome::Measured(_) => Err(invalid_reply()),
    }
}

#[pyclass(
    name = "Requirements",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PyRequirements {
    pub(crate) native: core::layout::Requirements,
}

#[pymethods]
impl PyRequirements {
    #[new]
    #[pyo3(signature = (hard, preferred, width_dependent = false))]
    fn new(
        hard: &Bound<'_, PyAny>,
        preferred: &Bound<'_, PyAny>,
        width_dependent: bool,
    ) -> PyResult<Self> {
        let hard = extract_pair(hard, "hard")?;
        let preferred = extract_pair(preferred, "preferred")?;
        let native = core::layout::Requirements::new(hard, preferred, width_dependent)
            .map_err(crate::native_error)?;
        Ok(Self { native })
    }

    #[getter]
    fn hard(&self) -> (f64, f64) {
        self.native.hard
    }

    #[getter]
    fn preferred(&self) -> (f64, f64) {
        self.native.preferred
    }

    #[getter]
    fn width_dependent(&self) -> bool {
        self.native.width_dependent
    }
}

#[pyclass(
    name = "Constraints",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PyConstraints {
    pub(crate) native: core::layout::Constraints,
}

#[pymethods]
impl PyConstraints {
    #[new]
    #[pyo3(signature = (min_width = 0.0, max_width = None, min_height = 0.0, max_height = None))]
    fn new(
        #[pyo3(from_py_with = numeric_argument)] min_width: f64,
        #[pyo3(from_py_with = numeric_argument)] max_width: Option<f64>,
        #[pyo3(from_py_with = numeric_argument)] min_height: f64,
        #[pyo3(from_py_with = numeric_argument)] max_height: Option<f64>,
    ) -> PyResult<Self> {
        let native = core::layout::Constraints::new(min_width, max_width, min_height, max_height)
            .map_err(crate::native_error)?;
        Ok(Self { native })
    }

    #[getter]
    fn min_width(&self) -> f64 {
        self.native.min_width
    }

    #[getter]
    fn max_width(&self) -> Option<f64> {
        self.native.max_width
    }

    #[getter]
    fn min_height(&self) -> f64 {
        self.native.min_height
    }

    #[getter]
    fn max_height(&self) -> Option<f64> {
        self.native.max_height
    }
}

#[pyclass(
    name = "ComponentPlan",
    module = "lichtung_plot.layout",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyComponentPlan {
    pub(crate) native: core::layout::ComponentPlan,
}

#[pymethods]
impl PyComponentPlan {
    #[getter]
    fn size(&self) -> (f64, f64) {
        self.native.size()
    }

    #[getter]
    fn baseline(&self) -> Option<f64> {
        self.native.baseline()
    }

    #[getter]
    fn ink(&self) -> PyInkExtent {
        PyInkExtent {
            native: self.native.ink(),
        }
    }

    #[getter]
    fn clips<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .clips()
                .iter()
                .copied()
                .map(|native| PyRect { native }),
        )
    }
}

#[pyclass(
    name = "ComponentPlacement",
    module = "lichtung_plot.layout",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyComponentPlacement {
    pub(crate) native: core::layout::ComponentPlacement,
    key: ContextKey,
    index: usize,
}

#[pyclass(
    name = "ComponentFitMiss",
    module = "lichtung_plot.layout",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyComponentFitMiss {
    pub(crate) native: core::layout::ComponentFitMiss,
}

#[pymethods]
impl PyComponentFitMiss {
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        crate::errors::fit_object(py, self.native.kind())
    }

    #[getter]
    fn address(&self, py: Python<'_>) -> PyResult<Py<PyTuple>> {
        crate::errors::address_segments(py, self.native.address())
    }

    #[getter]
    fn message(&self) -> &str {
        self.native.message()
    }
}

#[pyclass(
    name = "ComponentIntrinsicContext",
    module = "lichtung_plot.layout",
    frozen
)]
pub(crate) struct PyComponentIntrinsicContext {
    key: ContextKey,
}

impl PyComponentIntrinsicContext {
    fn new(key: ContextKey) -> Self {
        Self { key }
    }
}

#[pymethods]
impl PyComponentIntrinsicContext {
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        let ComponentIntrinsicReply::Len(count) = self
            .key
            .call_component_intrinsic(py, ComponentIntrinsicRequest::Len)?
        else {
            return Err(invalid_reply());
        };
        Ok(count)
    }

    fn child(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] index: usize,
    ) -> PyResult<PyRequirements> {
        let ComponentIntrinsicReply::Requirements(native) = self
            .key
            .call_component_intrinsic(py, ComponentIntrinsicRequest::Child(index))?
        else {
            return Err(invalid_reply());
        };
        Ok(PyRequirements { native })
    }
}

#[pyclass(
    name = "ComponentMeasureContext",
    module = "lichtung_plot.layout",
    frozen
)]
pub(crate) struct PyComponentMeasureContext {
    key: ContextKey,
}

impl PyComponentMeasureContext {
    fn new(key: ContextKey) -> Self {
        Self { key }
    }
}

#[pymethods]
impl PyComponentMeasureContext {
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        let ComponentMeasureReply::Len(count) = self
            .key
            .call_component_measure(py, ComponentMeasureRequest::Len)?
        else {
            return Err(invalid_reply());
        };
        Ok(count)
    }

    fn child(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] index: usize,
    ) -> PyResult<PyRequirements> {
        let ComponentMeasureReply::Requirements(native) = self
            .key
            .call_component_measure(py, ComponentMeasureRequest::Child(index))?
        else {
            return Err(invalid_reply());
        };
        Ok(PyRequirements { native })
    }

    fn measure_child(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] index: usize,
        constraints: &PyConstraints,
    ) -> PyResult<Py<PyAny>> {
        let ComponentMeasureReply::Outcome(outcome) = self.key.call_component_measure(
            py,
            ComponentMeasureRequest::MeasureChild(index, constraints.native),
        )?
        else {
            return Err(invalid_reply());
        };
        outcome_object(py, outcome)
    }

    fn place(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] index: usize,
        position: &Bound<'_, PyAny>,
    ) -> PyResult<PyComponentPlacement> {
        self.key.check(py)?;
        let position = extract_pair(position, "position")?;
        let ComponentMeasureReply::Placement(native) = self
            .key
            .call_component_measure(py, ComponentMeasureRequest::Place(index, position))?
        else {
            return Err(invalid_reply());
        };
        Ok(PyComponentPlacement {
            native,
            key: self.key.clone(),
            index,
        })
    }

    fn miss(
        &self,
        py: Python<'_>,
        kind: &Bound<'_, PyAny>,
        message: String,
    ) -> PyResult<PyComponentFitMiss> {
        self.key.check(py)?;
        let kind = crate::errors::parse_fit_kind(kind)?;
        let ComponentMeasureReply::Outcome(outcome) = self
            .key
            .call_component_measure(py, ComponentMeasureRequest::Miss(kind, message))?
        else {
            return Err(invalid_reply());
        };
        miss_from_outcome(outcome)
    }

    fn miss_child(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] index: usize,
        kind: &Bound<'_, PyAny>,
        message: String,
    ) -> PyResult<PyComponentFitMiss> {
        self.key.check(py)?;
        let kind = crate::errors::parse_fit_kind(kind)?;
        let ComponentMeasureReply::Outcome(outcome) = self
            .key
            .call_component_measure(py, ComponentMeasureRequest::MissChild(index, kind, message))?
        else {
            return Err(invalid_reply());
        };
        miss_from_outcome(outcome)
    }

    /// Pre-check a candidate size without building a plan; returns `None` or a fit miss, or raises `DataError`.
    fn check_size(
        &self,
        py: Python<'_>,
        size: &Bound<'_, PyAny>,
    ) -> PyResult<Option<PyComponentFitMiss>> {
        self.key.check(py)?;
        let size = extract_pair(size, "size")?;
        let ComponentMeasureReply::SizeChecked { miss, .. } = self
            .key
            .call_component_measure(py, ComponentMeasureRequest::CheckSize(size))?
        else {
            return Err(invalid_reply());
        };
        Ok(miss.map(|native| PyComponentFitMiss { native }))
    }

    fn finish(
        &self,
        py: Python<'_>,
        size: &Bound<'_, PyAny>,
        placements: &Bound<'_, PyAny>,
    ) -> PyResult<Py<PyAny>> {
        self.key.check(py)?;
        let size = extract_pair(size, "size")?;
        // Run native size/constraint validation before consuming placements,
        // releasing the exclusive borrow before any Python iteration runs.
        let ComponentMeasureReply::SizeChecked { count, miss } = self
            .key
            .call_component_measure(py, ComponentMeasureRequest::CheckSize(size))?
        else {
            return Err(invalid_reply());
        };
        if let Some(native) = miss {
            return Ok(Py::new(py, PyComponentFitMiss { native })?.into_any());
        }
        if placements.is_instance_of::<PyString>()
            || placements.is_instance_of::<PyBytes>()
            || placements.is_instance_of::<PyByteArray>()
        {
            return Err(PyTypeError::new_err(
                "placements must be an iterable of ComponentPlacement, not str or bytes",
            ));
        }
        let iter = placements.try_iter()?;
        let mut seen = Vec::new();
        seen.try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        seen.resize(count, false);
        let mut collected = Vec::new();
        for item in iter {
            let item = item?;
            let placement = item
                .extract::<PyRef<'_, PyComponentPlacement>>()
                .map_err(|_| {
                    PyTypeError::new_err("placements must yield ComponentPlacement values")
                })?;
            let foreign = !self.key.same_identity(&placement.key);
            let index = placement.index;
            collected
                .try_reserve(1)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            collected.push(placement.native.clone());
            // Stop advancing immediately on any extra, foreign-context, out-of-range
            // or duplicate placement and hand off to native finish for final diagnosis.
            if collected.len() > count
                || foreign
                || index >= count
                || std::mem::replace(&mut seen[index], true)
            {
                break;
            }
        }
        let ComponentMeasureReply::Outcome(outcome) = self
            .key
            .call_component_measure(py, ComponentMeasureRequest::Finish(size, &collected))?
        else {
            return Err(invalid_reply());
        };
        outcome_object(py, outcome)
    }
}

#[pyclass(
    name = "BadgeLayout",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PyBadgeLayout;

#[pymethods]
impl PyBadgeLayout {
    #[new]
    const fn new() -> Self {
        Self
    }

    #[expect(
        clippy::unused_self,
        clippy::trivially_copy_pass_by_ref,
        reason = "PyO3 instance method implements the ComponentLayout protocol"
    )]
    fn intrinsic(
        &self,
        py: Python<'_>,
        ctx: &PyComponentIntrinsicContext,
    ) -> PyResult<PyRequirements> {
        let ComponentIntrinsicReply::Requirements(native) = ctx
            .key
            .call_component_intrinsic(py, ComponentIntrinsicRequest::Badge)?
        else {
            return Err(invalid_reply());
        };
        Ok(PyRequirements { native })
    }

    #[expect(
        clippy::unused_self,
        clippy::trivially_copy_pass_by_ref,
        reason = "PyO3 instance method implements the ComponentLayout protocol"
    )]
    fn measure(
        &self,
        py: Python<'_>,
        ctx: &PyComponentMeasureContext,
        constraints: &PyConstraints,
    ) -> PyResult<Py<PyAny>> {
        let ComponentMeasureReply::Outcome(outcome) = ctx
            .key
            .call_component_measure(py, ComponentMeasureRequest::Badge(constraints.native))?
        else {
            return Err(invalid_reply());
        };
        outcome_object(py, outcome)
    }
}

struct PyComponentLayout {
    target: Weak<CallbackCell>,
}

impl core::layout::ComponentLayout for PyComponentLayout {
    fn intrinsic(
        &self,
        ctx: &mut core::layout::ComponentIntrinsicContext<'_>,
    ) -> core::Result<core::layout::Requirements> {
        super::invoke(
            &self.target,
            CallbackKind::ComponentLayout,
            CallbackSite::component_layout("intrinsic"),
            |py, object| {
                scope::with_component_intrinsic_context(ctx, |key| {
                    key.check(py)?;
                    let context = Py::new(py, PyComponentIntrinsicContext::new(key))?;
                    let returned = object.call_method1("intrinsic", (context,))?;
                    let requirements =
                        returned
                            .extract::<PyRef<'_, PyRequirements>>()
                            .map_err(|_| {
                                PyTypeError::new_err(
                                    "ComponentLayout.intrinsic must return Requirements",
                                )
                            })?;
                    Ok(requirements.native)
                })
            },
        )
    }

    fn measure(
        &self,
        ctx: &mut core::layout::ComponentMeasureContext<'_>,
        constraints: core::layout::Constraints,
    ) -> core::Result<core::layout::ComponentOutcome> {
        super::invoke(
            &self.target,
            CallbackKind::ComponentLayout,
            CallbackSite::component_layout("measure"),
            |py, object| {
                scope::with_component_measure_context(ctx, |key| {
                    key.check(py)?;
                    let context = Py::new(py, PyComponentMeasureContext::new(key))?;
                    let py_constraints = Py::new(
                        py,
                        PyConstraints {
                            native: constraints,
                        },
                    )?;
                    let returned = object.call_method1("measure", (context, py_constraints))?;
                    if let Ok(plan) = returned.extract::<PyRef<'_, PyComponentPlan>>() {
                        return Ok(core::layout::ComponentOutcome::Measured(
                            plan.native.clone(),
                        ));
                    }
                    if let Ok(miss) = returned.extract::<PyRef<'_, PyComponentFitMiss>>() {
                        return Ok(core::layout::ComponentOutcome::Miss(miss.native.clone()));
                    }
                    Err(PyTypeError::new_err(
                        "ComponentLayout.measure must return ComponentPlan or ComponentFitMiss",
                    ))
                })
            },
        )
    }
}

fn require_callable_method(object: &Bound<'_, PyAny>, name: &str) -> PyResult<()> {
    let method = match object.getattr(name) {
        Ok(method) => method,
        Err(error) if error.is_instance_of::<PyAttributeError>(object.py()) => {
            return Err(PyTypeError::new_err(
                "component layout must provide callable intrinsic and measure methods",
            ));
        }
        Err(error) => return Err(error),
    };
    if !method.is_callable() {
        return Err(PyTypeError::new_err(
            "component layout must provide callable intrinsic and measure methods",
        ));
    }
    Ok(())
}

pub(super) fn layout_root(
    py: Python<'_>,
    element: &core::Element,
) -> PyResult<Option<Py<CallbackHolder>>> {
    element
        .get_layout()
        .and_then(|layout| (layout as &dyn std::any::Any).downcast_ref::<PyComponentLayout>())
        .map(|layout| gc::pin_holder(py, &layout.target))
        .transpose()
}

pub(crate) fn attach_component_layout(
    py: Python<'_>,
    element: core::Element,
    layout: &Bound<'_, PyAny>,
) -> PyResult<(core::Element, Option<Py<CallbackHolder>>)> {
    if layout.is_instance_of::<PyBadgeLayout>() {
        let updated = element
            .layout(core::layout::BadgeLayout)
            .map_err(crate::native_error)?;
        return Ok((updated, None));
    }
    require_callable_method(layout, "intrinsic")?;
    require_callable_method(layout, "measure")?;
    let (target, holder) = gc::recoverable_holder(py, layout)?;
    let updated = element
        .layout(PyComponentLayout { target })
        .map_err(crate::native_error)?;
    Ok((updated, Some(holder)))
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyRequirements>()?;
    module.add_class::<PyConstraints>()?;
    module.add_class::<PyComponentPlan>()?;
    module.add_class::<PyComponentPlacement>()?;
    module.add_class::<PyComponentFitMiss>()?;
    module.add_class::<PyComponentIntrinsicContext>()?;
    module.add_class::<PyComponentMeasureContext>()?;
    module.add_class::<PyBadgeLayout>()
}
