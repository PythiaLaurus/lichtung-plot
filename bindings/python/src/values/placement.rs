//! Immutable placement geometry, parsed through the native layout values.

use lichtung_plot::coordinates::{AxisValue, DataCoordinate};
use lichtung_plot::layout::{
    Anchor, BoxTarget, PlacePoint, ProjectedPosition, Rect, RectAxisPosition,
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBool, PyString, PyTuple},
};

use super::layout_report::{PyRect, PyRectRef};
use super::numeric::coords::{extract_axis_ref, PyAxisRef};
use super::units::{PyQuantity, PyUnit};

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

fn capture_projected_coordinate(value: &Bound<'_, PyAny>) -> PyResult<DataCoordinate> {
    if let Ok(coord) = value.extract::<PyRef<'_, super::text::PyDataCoordinate>>() {
        return Ok(coord.native.clone());
    }
    if value.is_instance_of::<PyString>() {
        return Ok(DataCoordinate::category(value.extract::<String>()?));
    }
    if value.is_instance_of::<PyBool>() || crate::input::instance(value, "numpy", "bool_")? {
        return Err(PyTypeError::new_err(
            "Boolean values are not bare projected coordinates; use DataCoordinate.key(...) for a Boolean raw key",
        ));
    }
    if value.is_instance_of::<PyTuple>() {
        return Err(PyTypeError::new_err(
            "tuple values are ambiguous as bare projected coordinates; use DataCoordinate.key(...) for a tuple key or DataCoordinate.key_series(...)/category_series(...) for a positioned series",
        ));
    }
    if value.is_instance_of::<super::data::PyLocalTimestamp>() {
        return Err(PyTypeError::new_err(
            "LocalTimestamp is not an instant coordinate; use Timestamp or wrap with DataCoordinate.key(...) for a local-timestamp raw key",
        ));
    }
    if crate::input::instance(value, "numpy", "timedelta64")? {
        return Err(PyTypeError::new_err(
            "use timedelta or Duration for an elapsed axis coordinate",
        ));
    }
    if crate::input::instance(value, "numpy", "datetime64")? {
        return Err(PyTypeError::new_err(
            "numpy.datetime64 is not a bare projected coordinate; use date, Timestamp/aware datetime, or DataCoordinate",
        ));
    }
    if super::data::is_temporal_like(value)? {
        return match super::data::capture_axis_value(value)? {
            AxisValue::Date(date) => Ok(DataCoordinate::date(date)),
            AxisValue::Instant(instant) => Ok(DataCoordinate::instant(instant)),
            AxisValue::Duration(duration) => Ok(DataCoordinate::duration(duration)),
            _ => Err(PyTypeError::new_err(
                "expected datetime.date, timezone-aware datetime/Timestamp, or timedelta/Duration",
            )),
        };
    }
    DataCoordinate::numeric(crate::input::numeric_argument(value)?).map_err(crate::native_error)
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
    pub(crate) native: PlacePoint,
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
    #[pyo3(signature=(point, *, panel=None, x_axis=None, y_axis=None))]
    fn project(
        point: &Bound<'_, PyAny>,
        panel: Option<&super::data::access::PyPanelPath>,
        x_axis: Option<&Bound<'_, PyAny>>,
        y_axis: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut p = if let Ok(pos) = point.cast::<super::text::PyDataPosition>() {
            PlacePoint::project(&pos.borrow().native)
        } else if let Ok(pos) = point.cast::<super::PyTextPosition>() {
            PlacePoint::project(&pos.borrow().native)
        } else if let Ok(pair) = point.cast::<PyTuple>() {
            if pair.len() != 2 {
                return Err(PyTypeError::new_err("projected point requires x and y"));
            }
            let (x, y) = (pair.get_item(0)?, pair.get_item(1)?);
            match (x.cast::<PyQuantity>(), y.cast::<PyQuantity>()) {
                (Ok(a), Ok(b)) => PlacePoint::project((a.borrow().0.clone(), b.borrow().0.clone())),
                (Ok(a), Err(_)) => {
                    PlacePoint::project((a.borrow().0.clone(), capture_projected_coordinate(&y)?))
                }
                (Err(_), Ok(b)) => {
                    PlacePoint::project((capture_projected_coordinate(&x)?, b.borrow().0.clone()))
                }
                (Err(_), Err(_)) => PlacePoint::project((
                    capture_projected_coordinate(&x)?,
                    capture_projected_coordinate(&y)?,
                )),
            }
        } else {
            return Err(PyTypeError::new_err(
                "projected point requires DataPosition, TextPosition or a (x, y) tuple",
            ));
        }
        .map_err(crate::native_error)?;
        if let Some(panel) = panel {
            p = p.panel(panel.native.clone()).map_err(crate::native_error)?;
        }
        if let Some(axis) = x_axis {
            p = p
                .x_axis(extract_axis_ref(axis)?)
                .map_err(crate::native_error)?;
        }
        if let Some(axis) = y_axis {
            p = p
                .y_axis(extract_axis_ref(axis)?)
                .map_err(crate::native_error)?;
        }
        Ok(Self { native: p })
    }

    #[getter]
    fn x_axis(&self) -> Option<PyAxisRef> {
        self.native
            .get_x_axis()
            .cloned()
            .map(|native| PyAxisRef { native })
    }

    #[getter]
    fn y_axis(&self) -> Option<PyAxisRef> {
        self.native
            .get_y_axis()
            .cloned()
            .map(|native| PyAxisRef { native })
    }

    #[getter]
    fn projected_units(&self) -> (Option<PyUnit>, Option<PyUnit>) {
        let [x, y] = self.native.projected_units();
        (x.cloned().map(PyUnit), y.cloned().map(PyUnit))
    }

    #[getter]
    fn projected_target(
        &self,
        py: Python<'_>,
    ) -> PyResult<Option<(Py<PyAny>, Option<super::data::access::PyPanelPath>)>> {
        self.native
            .projected_target()
            .map(|(point, panel)| {
                let point: Py<PyAny> = match point {
                    ProjectedPosition::Data(position) => Py::new(
                        py,
                        super::text::PyDataPosition {
                            native: position.clone(),
                        },
                    )?
                    .into_any(),
                    ProjectedPosition::Text(position) => Py::new(
                        py,
                        super::PyTextPosition {
                            native: position.clone(),
                        },
                    )?
                    .into_any(),
                };
                Ok((
                    point,
                    panel
                        .cloned()
                        .map(|native| super::data::access::PyPanelPath { native }),
                ))
            })
            .transpose()
    }

    fn get_offset(&self) -> (f64, f64) {
        self.native.get_offset()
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
