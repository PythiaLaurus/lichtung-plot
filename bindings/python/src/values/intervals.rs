//! Immutable view of the original interval rule and its bound mask.

use super::data::{access::PyGroupKey, PyBooleanValues};
use lichtung_plot::elements::{IntervalDomain, IntervalRule, IntervalSelection};
use pyo3::prelude::*;
use pyo3::types::PyTuple;

#[pyclass(
    name = "IntervalSelection",
    module = "lichtung_plot.elements",
    frozen,
    skip_from_py_object,
    eq
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyIntervalSelection {
    pub(crate) native: IntervalSelection,
}

#[pymethods]
impl PyIntervalSelection {
    #[getter]
    fn reference_unit(&self) -> Option<super::units::PyUnit> {
        self.native
            .get_reference_unit()
            .cloned()
            .map(super::units::PyUnit)
    }

    #[getter]
    fn domain(&self) -> &'static str {
        match self.native.get_domain() {
            IntervalDomain::Drawn => "drawn",
            IntervalDomain::Full => "full",
        }
    }

    #[getter]
    fn by(&self) -> Option<&'static str> {
        self.native.get_by_series().then_some("series")
    }

    #[getter]
    fn every(&self) -> Option<usize> {
        match self.native.get_rule() {
            IntervalRule::Stride {
                step, stop: None, ..
            } => Some(step.get()),
            _ => None,
        }
    }

    #[getter]
    fn start(&self) -> Option<usize> {
        match self.native.get_rule() {
            IntervalRule::Stride {
                start, stop: None, ..
            } => Some(*start),
            _ => None,
        }
    }

    #[getter]
    fn slice(&self) -> Option<(usize, usize, usize)> {
        match self.native.get_rule() {
            IntervalRule::Stride {
                start,
                stop: Some(end),
                step,
            } => Some((*start, *end, step.get())),
            _ => None,
        }
    }

    #[getter]
    fn indices<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match self.native.get_rule() {
            IntervalRule::Indices(slots) => PyTuple::new(py, slots.iter().copied()).map(Some),
            _ => Ok(None),
        }
    }

    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match self.native.get_rule() {
            IntervalRule::SourceRows(ids) => PyTuple::new(py, ids.iter().copied()).map(Some),
            _ => Ok(None),
        }
    }

    #[getter]
    fn cells<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match self.native.get_rule() {
            IntervalRule::Cells(keys) => {
                PyTuple::new(py, keys.iter().cloned().map(|native| PyGroupKey { native })).map(Some)
            }
            _ => Ok(None),
        }
    }

    #[getter]
    fn mask(&self) -> Option<PyBooleanValues> {
        match self.native.get_rule() {
            IntervalRule::Mask(values) => Some(PyBooleanValues {
                native: values.clone(),
            }),
            _ => None,
        }
    }

    #[getter]
    fn center(&self) -> Option<(f64, f64)> {
        match self.native.get_rule() {
            IntervalRule::Center(lo, hi) => Some((*lo, *hi)),
            _ => None,
        }
    }

    #[getter]
    fn intersects(&self) -> Option<(f64, f64)> {
        match self.native.get_rule() {
            IntervalRule::Intersects(lo, hi) => Some((*lo, *hi)),
            _ => None,
        }
    }
}
