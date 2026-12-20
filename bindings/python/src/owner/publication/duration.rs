use crate::values::data::PyDuration;
use lichtung_plot::{animation::FrameDuration, output::FrameRate};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBool, PyFloat, PyInt},
};
use std::time::Duration;

pub(super) fn fraction(py: Python<'_>, time: FrameDuration) -> PyResult<Py<PyAny>> {
    Ok(py
        .import("fractions")?
        .getattr("Fraction")?
        .call1((time.numerator(), time.denominator()))?
        .unbind())
}

pub(super) fn fps(value: &Bound<'_, PyAny>) -> PyResult<FrameRate> {
    if crate::input::instance(value, "fractions", "Fraction")? {
        let invalid = |_| crate::data_error("fps requires positive 32-bit ratio components");
        let n = value
            .getattr("numerator")?
            .extract::<u32>()
            .map_err(invalid)?;
        let d = value
            .getattr("denominator")?
            .extract::<u32>()
            .map_err(invalid)?;
        return FrameRate::from_ratio(n, d).map_err(crate::native_error);
    }
    crate::input::numeric_argument::<u32>(value).map(FrameRate::from)
}

/// Preserve exact integer inputs. Only a float seconds value needs rounding.
pub(super) fn duration(value: &Bound<'_, PyAny>) -> PyResult<FrameDuration> {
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
    } else if crate::input::instance(value, "fractions", "Fraction")? {
        let bad = || crate::data_error("frame duration ratio must be positive and in range");
        let n = value
            .getattr("numerator")?
            .extract::<u128>()
            .map_err(|_| bad())?;
        let d = value
            .getattr("denominator")?
            .extract::<u64>()
            .map_err(|_| bad())?;
        return FrameDuration::from_ratio(n, d).map_err(crate::native_error);
    } else {
        return Err(PyTypeError::new_err(
            "duration requires int, float or Fraction seconds or a data.Duration",
        ));
    };
    if dt.is_zero() {
        return Err(invalid());
    }
    Ok(dt.into())
}
