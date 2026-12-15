//! Immutable placement geometry, parsed through the native layout values.

use lichtung_plot::layout::{Anchor, BoxTarget, PlacePoint, Rect, RectAxisPosition};
use pyo3::{exceptions::PyTypeError, prelude::*, types::PyTuple};

use super::layout_report::{PyRect, PyRectRef};

#[pyclass(
    frozen,
    eq,
    name = "Anchor",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyAnchor {
    pub(crate) native: Anchor,
}

#[pymethods]
impl PyAnchor {
    #[staticmethod]
    fn local(
        #[pyo3(from_py_with=crate::input::numeric_argument)] x: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] y: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: Anchor::local(x, y).map_err(crate::native_error)?,
        })
    }
}

pub(crate) fn parse_anchor(value: &Bound<'_, PyAny>) -> PyResult<Anchor> {
    if let Ok(value) = value.extract::<PyRef<'_, PyAnchor>>() {
        Ok(value.native)
    } else {
        value
            .extract::<String>()?
            .parse()
            .map_err(crate::native_error)
    }
}

#[pyclass(
    frozen,
    eq,
    name = "RectAxisPosition",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyRectAxisPosition {
    pub(crate) native: RectAxisPosition,
}

fn axis_position(value: &Bound<'_, PyAny>) -> PyResult<RectAxisPosition> {
    if let Ok(position) = value.extract::<PyRef<'_, PyRectAxisPosition>>() {
        return Ok(position.native.clone());
    }
    RectAxisPosition::try_from(crate::input::numeric_argument::<f64>(value)?)
        .map_err(crate::native_error)
}

#[pyclass(
    frozen,
    eq,
    name = "PlacePoint",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyPlacePoint {
    native: PlacePoint,
}

#[pymethods]
impl PyPlacePoint {
    #[staticmethod]
    fn xy(
        #[pyo3(from_py_with=crate::input::numeric_argument)] x: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] y: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: PlacePoint::xy(x, y).map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature=(reference, anchor, dx=0., dy=0.))]
    fn on(
        reference: &PyRectRef,
        anchor: &Bound<'_, PyAny>,
        #[pyo3(from_py_with=crate::input::numeric_argument)] dx: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] dy: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: PlacePoint::on(reference.native.clone(), parse_anchor(anchor)?)
                .offset(dx, dy)
                .map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn axes(x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: PlacePoint::axes(axis_position(x)?, axis_position(y)?)
                .map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature=(point, *, panel=None))]
    fn project(
        point: &Bound<'_, PyAny>,
        panel: Option<&super::data::access::PyPanelPath>,
    ) -> PyResult<Self> {
        let pair = point.cast::<PyTuple>()?;
        if pair.len() != 2 {
            return Err(PyTypeError::new_err("projected point requires x and y"));
        }
        let coords: (f64, f64) = (
            crate::input::numeric_argument(&pair.get_item(0)?)?,
            crate::input::numeric_argument(&pair.get_item(1)?)?,
        );
        let mut p = PlacePoint::project(coords).map_err(crate::native_error)?;
        if let Some(panel) = panel {
            p = p.panel(panel.native.clone()).map_err(crate::native_error)?;
        }
        Ok(Self { native: p })
    }

    fn offset(
        &self,
        #[pyo3(from_py_with=crate::input::numeric_argument)] dx: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] dy: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: self
                .native
                .clone()
                .offset(dx, dy)
                .map_err(crate::native_error)?,
        })
    }
}

pub(crate) fn point(value: &Bound<'_, PyAny>) -> PyResult<PlacePoint> {
    if let Ok(value) = value.extract::<PyRef<'_, PyPlacePoint>>() {
        return Ok(value.native.clone());
    }
    let tuple = value.cast::<PyTuple>()?;
    if tuple.len() != 2 {
        return Err(PyTypeError::new_err("placement point requires x and y"));
    }
    PlacePoint::xy(
        crate::input::numeric_argument(&tuple.get_item(0)?)?,
        crate::input::numeric_argument(&tuple.get_item(1)?)?,
    )
    .map_err(crate::native_error)
}

#[pyclass(
    frozen,
    eq,
    name = "BoxTarget",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyBoxTarget {
    native: BoxTarget,
}

#[pymethods]
impl PyBoxTarget {
    #[new]
    fn new(target: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: box_target(target)?,
        })
    }
    #[staticmethod]
    fn corners(first: &Bound<'_, PyAny>, second: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: BoxTarget::corners(point(first)?, point(second)?),
        })
    }
    fn inset(&self, insets: &super::theme::PyInsets) -> Self {
        Self {
            native: self.native.clone().inset(insets.native.clone()),
        }
    }
}

pub(crate) fn box_target(value: &Bound<'_, PyAny>) -> PyResult<BoxTarget> {
    if let Ok(value) = value.extract::<PyRef<'_, PyBoxTarget>>() {
        return Ok(value.native.clone());
    }
    if let Ok(value) = value.extract::<PyRef<'_, PyRect>>() {
        return Ok(value.native.into());
    }
    if let Ok(value) = value.extract::<PyRef<'_, PyRectRef>>() {
        return Ok(value.native.clone().into());
    }
    let tuple = value.cast::<PyTuple>()?;
    if tuple.len() != 4 {
        return Err(PyTypeError::new_err(
            "placement box requires left, top, width and height",
        ));
    }
    Ok(Rect::new(
        crate::input::numeric_argument(&tuple.get_item(0)?)?,
        crate::input::numeric_argument(&tuple.get_item(1)?)?,
        crate::input::numeric_argument(&tuple.get_item(2)?)?,
        crate::input::numeric_argument(&tuple.get_item(3)?)?,
    )
    .map_err(crate::native_error)?
    .into())
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyAnchor>()?;
    module.add_class::<PyRectAxisPosition>()?;
    module.add_class::<PyPlacePoint>()?;
    module.add_class::<PyBoxTarget>()
}
