//! Typed path label inputs and the authored snapshot, before projection.

use lichtung_plot::{
    coordinates::Transform2D,
    elements::{Element, ElementKind, PathTextCarrier, PathTextGuide},
    text::{PathAlign, PathStation},
    Text,
};
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::PyTuple,
    IntoPyObjectExt,
};

use super::{PyPath2D, PyTransform2D};
use crate::input::numeric_argument;
use crate::values::{data::access::PyElementRef, PyText};

/// An anchor station expressed as a fraction of the selected baseline length.
#[pyclass(
    name = "PathFraction",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(super) struct PyPathFraction {
    #[pyo3(get)]
    value: f64,
}

#[pymethods]
impl PyPathFraction {
    #[new]
    fn new(#[pyo3(from_py_with = numeric_argument)] value: f64) -> PyResult<Self> {
        if !(0.0..=1.0).contains(&value) {
            return Err(PyValueError::new_err(
                "PathFraction requires a value in [0, 1]",
            ));
        }
        Ok(Self { value })
    }
}

pub(super) fn station(value: &Bound<'_, PyAny>) -> PyResult<PathStation> {
    if let Ok(fraction) = value.cast::<PyPathFraction>() {
        return Ok(PathStation::Fraction(fraction.get().value));
    }
    numeric_argument(value).map(PathStation::Px)
}

pub(super) fn carrier(value: &Bound<'_, PyAny>) -> PyResult<PathTextCarrier> {
    if let Ok(path) = value.cast::<PyPath2D>() {
        return Ok(path.get().native.clone().into());
    }
    if let Ok(reference) = value.cast::<PyElementRef>() {
        return Ok((&reference.get().native).into());
    }
    if let Ok("layer_xy") = value.extract::<&str>() {
        return Ok(PathTextCarrier::LayerXY);
    }
    Err(PyTypeError::new_err(
        "path must be a Path2D, ElementRef or 'layer_xy'",
    ))
}

pub(super) fn align(value: &str) -> PyResult<PathAlign> {
    match value {
        "start" => Ok(PathAlign::Start),
        "center" => Ok(PathAlign::Center),
        "end" => Ok(PathAlign::End),
        _ => Err(PyValueError::new_err(
            "align must be 'start', 'center' or 'end'",
        )),
    }
}

/// Original path label declaration. Layer coordinates stay on the owning layer.
#[pyclass(
    name = "PathText",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(super) struct PyPathText {
    text: Text,
    guide: PathTextGuide,
    transform: Option<Transform2D>,
}

impl PyPathText {
    pub(super) fn from_element(element: &Element) -> Option<Self> {
        let ElementKind::PathText { text, guide } = element.kind() else {
            return None;
        };
        Some(Self {
            text: text.clone(),
            guide: guide.as_ref().clone(),
            transform: element.get_transform().cloned(),
        })
    }
}

#[pymethods]
impl PyPathText {
    #[getter]
    fn text(&self) -> PyText {
        (&self.text).into()
    }
    #[getter]
    fn carrier(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match &self.guide.carrier {
            PathTextCarrier::Path(path) => PyPath2D {
                native: path.clone(),
            }
            .into_py_any(py),
            PathTextCarrier::Element(reference) => PyElementRef {
                native: reference.clone(),
            }
            .into_py_any(py),
            PathTextCarrier::LayerXY => "layer_xy".into_py_any(py),
        }
    }
    #[getter]
    fn transform(&self) -> Option<PyTransform2D> {
        self.transform
            .clone()
            .map(|native| PyTransform2D { native })
    }
    #[getter]
    fn align(&self) -> &'static str {
        match self.guide.align {
            PathAlign::Start => "start",
            PathAlign::Center => "center",
            PathAlign::End => "end",
        }
    }
    #[getter]
    fn at(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.guide.at {
            Some(PathStation::Px(value)) => value.into_py_any(py),
            Some(PathStation::Fraction(value)) => PyPathFraction { value }.into_py_any(py),
            None => Ok(py.None()),
        }
    }
    #[getter]
    fn part(&self) -> usize {
        self.guide.part
    }
    #[getter]
    fn continue_parts(&self) -> bool {
        self.guide.continue_parts
    }
    #[getter]
    fn line_parts<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.guide
            .line_parts
            .as_ref()
            .map(|parts| PyTuple::new(py, parts))
            .transpose()
    }
    #[getter]
    fn visible_only(&self) -> bool {
        self.guide.visible_only
    }
    #[getter]
    fn reverse(&self) -> bool {
        self.guide.reverse
    }
    #[getter]
    fn normal_offset(&self) -> f64 {
        self.guide.normal_offset
    }
    #[getter]
    fn upright(&self) -> bool {
        self.guide.upright
    }
    #[getter]
    fn bend(&self) -> bool {
        self.guide.bend
    }
    #[getter]
    fn repeat_groups(&self) -> bool {
        self.guide.repeat_groups
    }
    #[getter]
    fn gap(&self) -> Option<f64> {
        self.guide.gap
    }
}
