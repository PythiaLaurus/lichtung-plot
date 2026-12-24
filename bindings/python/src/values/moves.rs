//! Ordered observation placement backed by the core's immutable declarations.
use crate::{input::numeric_argument, native_error};
use lichtung_plot::plots::{Position, PositionKind, PositionOffset, Positions};
use pyo3::{exceptions::PyTypeError, prelude::*, types::PyTuple};

use super::data::{temporal_duration, PyDuration};

#[pyclass(
    name = "PositionOffset",
    module = "lichtung_plot.plots",
    frozen,
    skip_from_py_object,
    eq
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyPositionOffset(PositionOffset);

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

#[pyclass(
    name = "Position",
    module = "lichtung_plot.plots",
    frozen,
    skip_from_py_object,
    eq
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyPosition(pub(crate) Positions);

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
        Ok(Self(step.into()))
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
        Self(Position::stack().into())
    }

    #[staticmethod]
    fn fill() -> Self {
        Self(Position::fill().into())
    }

    #[staticmethod]
    fn identity() -> Self {
        Self(Position::identity().into())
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

    fn then(&self, next: &Self) -> Self {
        Self(
            self.0
                .steps()
                .iter()
                .chain(next.0.steps())
                .cloned()
                .collect(),
        )
    }

    #[getter]
    fn steps<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.0.steps().iter().map(|step| Self(step.clone().into())),
        )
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
}
