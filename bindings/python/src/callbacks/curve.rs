//! GC-visible Python callback bridges for univariate and 2D parametric curves (`§19`).

use lichtung_plot::stats::{Function, ParametricFunction};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;

use super::{gc, invoke, CallbackKind, CallbackRoots, CallbackSite};
use crate::input::numeric_argument;
use crate::values::ordered_sequence;

pub(crate) fn extract_curve_float(value: &Bound<'_, PyAny>) -> PyResult<f64> {
    numeric_argument::<f64>(value)
}

pub(crate) fn extract_curve_pair(value: &Bound<'_, PyAny>) -> PyResult<[f64; 2]> {
    let seq = ordered_sequence(value)?;
    let len = seq.len()?;
    if len != 2 {
        return Err(PyTypeError::new_err(format!(
            "2D parametric curve callback must return a 2-element (x, y) sequence or None; got length {len}"
        )));
    }
    let x = extract_curve_float(&seq.get_item(0)?)?;
    let y = extract_curve_float(&seq.get_item(1)?)?;
    Ok([x, y])
}

pub(crate) fn scalar_function(callback: &Bound<'_, PyAny>) -> PyResult<(Function, CallbackRoots)> {
    if !callback.is_callable() {
        return Err(PyTypeError::new_err(
            "line function must be a Function or callable",
        ));
    }
    let (target, roots) = gc::holder(callback.py(), callback)?;
    let target = std::panic::AssertUnwindSafe(target);
    let native = Function::custom(move |x: f64| {
        invoke(
            &target,
            CallbackKind::CurveFunction,
            CallbackSite::curve_function("line function", x),
            |_py, cb| {
                let result = cb.call1((x,))?;
                if result.is_none() {
                    return Ok(None);
                }
                Ok(Some(extract_curve_float(&result)?))
            },
        )
    });
    if let Some(handle) = native.custom_handle() {
        roots[0]
            .try_borrow(callback.py())?
            .bind_element(gc::ElementCallback::ScalarFunction(handle.clone()));
    }
    Ok((native, roots))
}

pub(crate) fn parametric_function(
    callback: &Bound<'_, PyAny>,
) -> PyResult<(ParametricFunction, CallbackRoots)> {
    if !callback.is_callable() {
        return Err(PyTypeError::new_err(
            "line_path function must be a ParametricFunction, (x, y) pair, or callable",
        ));
    }
    let (target, roots) = gc::holder(callback.py(), callback)?;
    let target = std::panic::AssertUnwindSafe(target);
    let native = ParametricFunction::custom(move |t: f64| {
        invoke(
            &target,
            CallbackKind::CurveFunction,
            CallbackSite::curve_function("line_path function", t),
            |_py, cb| {
                let result = cb.call1((t,))?;
                if result.is_none() {
                    return Ok(None);
                }
                Ok(Some(extract_curve_pair(&result)?))
            },
        )
    });
    if let Some(handle) = native.custom_handle() {
        roots[0]
            .try_borrow(callback.py())?
            .bind_element(gc::ElementCallback::ParametricFunction(handle.clone()));
    }
    Ok((native, roots))
}
