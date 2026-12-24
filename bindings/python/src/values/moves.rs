//! Ordered observation placement backed by the core's immutable declarations.
use crate::{
    callbacks::{self, CallbackRoots},
    input::numeric_argument,
    native_error,
};
use lichtung_plot::plots::{
    Position, PositionAxis, PositionKind, PositionOffset, PositionSpace, Positions,
};
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::PyTuple,
};

use super::data::{temporal_duration, PyDuration};

#[pyclass(
    name = "PositionOffset",
    module = "lichtung_plot.plots",
    frozen,
    skip_from_py_object,
    eq
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyPositionOffset(pub(crate) PositionOffset);

#[pymethods]
impl PyPositionOffset {
    #[staticmethod]
    fn slot(#[pyo3(from_py_with=numeric_argument)] value: f64) -> Self {
        Self(PositionOffset::Slot(value))
    }
    #[staticmethod]
    fn data(#[pyo3(from_py_with=numeric_argument)] value: f64) -> Self {
        Self(PositionOffset::Data(value))
    }
    #[staticmethod]
    fn px(#[pyo3(from_py_with=numeric_argument)] value: f64) -> Self {
        Self(PositionOffset::Px(value))
    }
    #[staticmethod]
    fn duration(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self(PositionOffset::Duration(temporal_duration(value)?)))
    }
    #[getter]
    fn space(&self) -> &'static str {
        match self.0 {
            PositionOffset::Slot(_) => "slot",
            PositionOffset::Data(_) => "data",
            PositionOffset::Duration(_) => "duration",
            PositionOffset::Px(_) => "px",
        }
    }
    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.0 {
            PositionOffset::Slot(v) | PositionOffset::Data(v) | PositionOffset::Px(v) => {
                Ok(v.into_pyobject(py)?.into_any().unbind())
            }
            PositionOffset::Duration(native) => Ok(Py::new(py, PyDuration { native })?.into_any()),
        }
    }
}

fn offset(value: &Bound<'_, PyAny>) -> PyResult<PositionOffset> {
    if let Ok(offset) = value.extract::<PyRef<'_, PyPositionOffset>>() {
        return Ok(offset.0);
    }
    if value.is_instance_of::<PyDuration>()
        || crate::input::instance(value, "datetime", "timedelta")?
    {
        return Ok(PositionOffset::Duration(temporal_duration(value)?));
    }
    numeric_argument(value).map(PositionOffset::Data)
}

#[pyclass(name = "Position", module = "lichtung_plot.plots", weakref, eq)]
pub(crate) struct PyPosition(pub(crate) Positions, pub(crate) CallbackRoots);

impl PartialEq for PyPosition {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl PyPosition {
    fn new(
        mut step: Position,
        x: Option<&Bound<'_, PyAny>>,
        y: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        if let Some(v) = x {
            step = step.x(offset(v)?);
        }
        if let Some(v) = y {
            step = step.y(offset(v)?);
        }
        step.validate().map_err(native_error)?;
        Ok(Self(step.into(), Vec::new()))
    }

    fn grouped(
        mut step: Position,
        x: Option<&Bound<'_, PyAny>>,
        y: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        by: Option<&Bound<'_, PyAny>>,
        compact: bool,
    ) -> PyResult<Self> {
        if let Some(width) = width {
            if x.is_some() || y.is_some() {
                return Err(PyTypeError::new_err(
                    "specify one of width, x or y for dodge",
                ));
            }
            step = step.width(numeric_argument(width)?);
        }
        if let Some(by) = by {
            step = step
                .by(super::data::access::group_dimensions(by)?)
                .map_err(native_error)?;
        }
        Self::new(step.compact(compact), x, y)
    }

    fn single(&self) -> PyResult<&Position> {
        match self.0.steps() {
            [one] => Ok(one),
            _ => Err(PyTypeError::new_err(
                "inspect the individual position steps",
            )),
        }
    }
}

#[pymethods]
impl PyPosition {
    #[staticmethod]
    fn stack() -> Self {
        Self(Position::stack().into(), Vec::new())
    }

    #[staticmethod]
    fn fill() -> Self {
        Self(Position::fill().into(), Vec::new())
    }

    #[staticmethod]
    fn identity() -> Self {
        Self(Position::identity().into(), Vec::new())
    }

    #[staticmethod]
    #[pyo3(signature=(*,x=None,y=None,width=None,seed=0))]
    fn jitter(
        x: Option<&Bound<'_, PyAny>>,
        y: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        #[pyo3(from_py_with=numeric_argument)] seed: u64,
    ) -> PyResult<Self> {
        let mut step = Position::jitter().seed(seed);
        if let Some(width) = width {
            if x.is_some() {
                return Err(PyTypeError::new_err("specify either width or x for jitter"));
            }
            step = step.width(numeric_argument(width)?);
        }
        Self::new(step, x, y)
    }

    #[staticmethod]
    #[pyo3(signature=(*,x=None,y=None))]
    fn nudge(x: Option<&Bound<'_, PyAny>>, y: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        Self::new(Position::nudge(), x, y)
    }

    #[staticmethod]
    #[pyo3(signature=(axis="x"))]
    fn swarm(axis: &str) -> PyResult<Self> {
        let axis = match axis {
            "x" => PositionAxis::X,
            "y" => PositionAxis::Y,
            other => {
                return Err(PyValueError::new_err(format!(
                    "position swarm axis must be 'x' or 'y', got {other:?}"
                )))
            }
        };
        let step = Position::swarm().axis(axis);
        step.validate().map_err(native_error)?;
        Ok(Self(step.into(), Vec::new()))
    }

    #[staticmethod]
    #[pyo3(signature=(*,x=None,y=None,width=None,by=None,compact=false))]
    fn dodge(
        x: Option<&Bound<'_, PyAny>>,
        y: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        by: Option<&Bound<'_, PyAny>>,
        compact: bool,
    ) -> PyResult<Self> {
        Self::grouped(Position::dodge(), x, y, width, by, compact)
    }

    #[staticmethod]
    #[pyo3(signature=(*,x=None,y=None,width=None,by=None,compact=false,jitter_fraction=0.2,seed=0))]
    fn jitter_dodge(
        x: Option<&Bound<'_, PyAny>>,
        y: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        by: Option<&Bound<'_, PyAny>>,
        compact: bool,
        #[pyo3(from_py_with=numeric_argument)] jitter_fraction: f64,
        #[pyo3(from_py_with=numeric_argument)] seed: u64,
    ) -> PyResult<Self> {
        let step = Position::jitter_dodge()
            .seed(seed)
            .jitter_fraction(jitter_fraction);
        Self::grouped(step, x, y, width, by, compact)
    }

    #[staticmethod]
    #[pyo3(signature=(function, *, space))]
    fn function(function: &Bound<'_, PyAny>, space: &str) -> PyResult<Self> {
        let mode = match space {
            "data" => PositionSpace::Data,
            "css_px" => PositionSpace::CssPx,
            _ => {
                return Err(PyValueError::new_err(
                    "position space must be 'data' or 'css_px'",
                ))
            }
        };
        let (step, roots) = callbacks::position::function(mode, function)?;
        Ok(Self(step.into(), roots))
    }

    #[getter]
    fn space(&self) -> PyResult<Option<&'static str>> {
        Ok(self
            .single()?
            .get_space()
            .map(callbacks::position::space_name))
    }

    fn get_function(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        if self.single()?.kind() != PositionKind::Function {
            return Ok(None);
        }
        let root = self.1.first().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err("position callback is no longer active")
        })?;
        root.try_borrow(py)?.callable(py).map(Some)
    }

    fn then(&self, py: Python<'_>, next: &Self) -> PyResult<Self> {
        let mut roots = callbacks::clone_live_roots(py, &self.1)?;
        roots.extend(callbacks::clone_live_roots(py, &next.1)?);
        Ok(Self(
            self.0
                .steps()
                .iter()
                .chain(next.0.steps())
                .cloned()
                .collect(),
            roots,
        ))
    }

    #[getter]
    fn steps<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let mut roots = callbacks::clone_live_roots(py, &self.1)?.into_iter();
        let mut steps = Vec::new();
        steps
            .try_reserve_exact(self.0.steps().len())
            .map_err(|e| pyo3::exceptions::PyMemoryError::new_err(e.to_string()))?;
        for step in self.0.steps() {
            let owned = if step.kind() == PositionKind::Function {
                vec![roots.next().ok_or_else(|| {
                    pyo3::exceptions::PyRuntimeError::new_err(
                        "position callback is no longer active",
                    )
                })?]
            } else {
                Vec::new()
            };
            steps.push(Self(step.clone().into(), owned));
        }
        PyTuple::new(py, steps)
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal takes PyVisit by value"
    )]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.1 {
            visit.call(root)?;
        }
        Ok(())
    }
    fn __clear__(slf: &Bound<'_, Self>) {
        let old = slf
            .try_borrow_mut()
            .ok()
            .map(|mut p| std::mem::take(&mut p.1));
        drop(old);
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.0.steps() {
            [step] => match step.kind() {
                PositionKind::Identity => "identity",
                PositionKind::Stack => "stack",
                PositionKind::Fill => "fill",
                PositionKind::Jitter => "jitter",
                PositionKind::Nudge => "nudge",
                PositionKind::Dodge => "dodge",
                PositionKind::JitterDodge => "jitter_dodge",
                PositionKind::Swarm => "swarm",
                PositionKind::Function => "function",
            },
            _ => "sequence",
        }
    }

    #[getter]
    fn x(&self) -> PyResult<Option<PyPositionOffset>> {
        Ok(self.single()?.offsets()[0].map(PyPositionOffset))
    }

    #[getter]
    fn y(&self) -> PyResult<Option<PyPositionOffset>> {
        Ok(self.single()?.offsets()[1].map(PyPositionOffset))
    }

    #[getter]
    fn by<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.single()?
            .get_by()
            .map(|dims| super::data::access::dimension_tuple(py, dims))
            .transpose()
    }

    #[getter]
    fn compact(&self) -> PyResult<bool> {
        Ok(self.single()?.get_compact())
    }

    #[getter]
    fn jitter_fraction(&self) -> PyResult<Option<f64>> {
        Ok(self.single()?.get_jitter_fraction())
    }

    #[getter]
    fn seed(&self) -> PyResult<Option<u64>> {
        Ok(self.single()?.get_seed())
    }

    #[getter]
    fn axis(&self) -> PyResult<Option<&'static str>> {
        Ok(self.single()?.get_axis().map(PositionAxis::as_str))
    }
}
