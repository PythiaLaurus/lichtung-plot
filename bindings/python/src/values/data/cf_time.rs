//! Explicit fixed-day CF declarations and numeric offsets.
use super::{exact_count, nullable_values, PyTimestamp};
use crate::{native_error, values::units::PyUnit};
use lichtung_plot::data::{CfTimeOffset, CfTimeReference, TimeValues};
use pyo3::{exceptions::PyTypeError, prelude::*, types::PyFloat};

#[pyclass(
    name = "CfTimeReference",
    module = "lichtung_plot.data",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyCfTimeReference(pub(crate) CfTimeReference);

fn offset(value: &Bound<'_, PyAny>) -> PyResult<CfTimeOffset> {
    if value.is_instance_of::<PyFloat>() {
        value.extract().map(CfTimeOffset::Float)
    } else {
        exact_count(value).map(CfTimeOffset::Integer)
    }
}

#[pymethods]
impl PyCfTimeReference {
    #[new]
    #[pyo3(signature = (units, *, calendar=None, time_scale=None))]
    fn new(units: &str, calendar: Option<&str>, time_scale: Option<&str>) -> PyResult<Self> {
        CfTimeReference::parse(units, calendar, time_scale)
            .map(Self)
            .map_err(native_error)
    }
    #[getter]
    fn units(&self) -> &str {
        self.0.units()
    }
    #[getter]
    fn calendar(&self) -> &str {
        self.0.calendar()
    }
    #[getter]
    fn time_scale(&self) -> &str {
        self.0.time_scale()
    }
    #[getter]
    fn unit(&self) -> PyUnit {
        self.0.unit().into()
    }
    #[getter]
    fn epoch(&self) -> PyTimestamp {
        PyTimestamp {
            native: self.0.epoch().clone(),
        }
    }
    fn decode_integer(&self, value: &Bound<'_, PyAny>) -> PyResult<PyTimestamp> {
        self.0
            .decode_integer(exact_count(value)?)
            .map(|native| PyTimestamp { native })
            .map_err(native_error)
    }
    fn decode(&self, value: &Bound<'_, PyAny>) -> PyResult<PyTimestamp> {
        match offset(value)? {
            CfTimeOffset::Integer(n) => self.0.decode_integer(n),
            CfTimeOffset::Float(x) => self.0.decode(x),
        }
        .map(|native| PyTimestamp { native })
        .map_err(native_error)
    }
    fn decode_ratio(
        &self,
        numerator: &Bound<'_, PyAny>,
        denominator: &Bound<'_, PyAny>,
    ) -> PyResult<PyTimestamp> {
        self.0
            .decode_ratio(exact_count(numerator)?, exact_count(denominator)?)
            .map(|native| PyTimestamp { native })
            .map_err(native_error)
    }
    fn encode_integer(&self, value: &PyTimestamp) -> PyResult<i128> {
        self.0.encode_integer(&value.native).map_err(native_error)
    }
    fn encode(&self, value: &PyTimestamp) -> PyResult<f64> {
        self.0.encode(&value.native).map_err(native_error)
    }
}

pub(super) fn column(
    name: String,
    offsets: &Bound<'_, PyAny>,
    units: &Bound<'_, PyAny>,
    calendar: Option<&str>,
    time_scale: Option<&str>,
) -> PyResult<TimeValues> {
    let reference = if let Ok(reference) = units.cast::<PyCfTimeReference>() {
        if calendar.is_some() || time_scale.is_some() {
            return Err(PyTypeError::new_err(
                "a CfTimeReference already defines its calendar and time scale",
            ));
        }
        reference.get().0.clone()
    } else {
        CfTimeReference::parse(units.extract()?, calendar, time_scale).map_err(native_error)?
    };
    let values = nullable_values(offsets, offset)?;
    TimeValues::from_cf(name, values, reference).map_err(native_error)
}
