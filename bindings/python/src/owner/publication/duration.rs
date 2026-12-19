use crate::values::data::PyDuration;
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBool, PyFloat, PyInt},
};
use std::time::Duration;

/// Preserve exact integer inputs. Only a float seconds value needs rounding.
pub(super) fn duration(value: &Bound<'_, PyAny>) -> PyResult<Duration> {
    let invalid = || {
        crate::data_error(
            "duration must be positive and fit in a frame duration at nanosecond precision",
        )
    };
    let dt = if let Ok(exact) = value.extract::<PyRef<'_, PyDuration>>() {
        let ns = exact.native.nanoseconds();
        if ns <= 0 {
            return Err(invalid());
        }
        Duration::new(
            u64::try_from(ns / 1_000_000_000).map_err(|_| invalid())?,
            u32::try_from(ns % 1_000_000_000).expect("positive nanosecond remainder"),
        )
    } else if value.is_instance_of::<PyInt>() && !value.is_instance_of::<PyBool>() {
        Duration::from_secs(value.extract().map_err(|_| invalid())?)
    } else if value.is_instance_of::<PyFloat>() {
        Duration::try_from_secs_f64(value.extract()?).map_err(|_| invalid())?
    } else {
        return Err(PyTypeError::new_err(
            "duration requires int or float seconds or a data.Duration",
        ));
    };
    if dt.is_zero() {
        return Err(invalid());
    }
    Ok(dt)
}
