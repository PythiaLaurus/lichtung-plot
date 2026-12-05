//! Python configuration owners and native renderer boundaries.

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;

mod callbacks;
mod errors;
mod input;
mod operation;
mod output;
mod owner;
mod recipe;
mod values;

pyo3::create_exception!(lichtung_plot, DataError, PyValueError);
pyo3::create_exception!(lichtung_plot, RenderError, PyRuntimeError);

/// Translate one original native failure at the Python boundary.
pub(crate) fn native_error(error: lichtung_plot::Error) -> PyErr {
    errors::into_python_error(error)
}

pub(crate) fn data_error(message: impl Into<String>) -> PyErr {
    native_error(lichtung_plot::Error::Data(message.into().into()))
}

#[pymodule(gil_used = true)]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("DataError", module.py().get_type::<DataError>())?;
    module.add("RenderError", module.py().get_type::<RenderError>())?;
    errors::register(module)?;
    operation::register(module)?;
    callbacks::register(module)?;
    owner::register(module)?;
    output::register(module)?;
    recipe::register(module)?;
    input::register(module)?;
    values::register(module)
}
