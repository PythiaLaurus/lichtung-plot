//! Python configuration owners and native renderer boundaries.

// Proving Send/Sync for detached callbacks traverses nested frozen tile and picking types.
#![recursion_limit = "256"]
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

#[pyfunction]
fn _cli_main(py: Python<'_>, arguments: Vec<std::ffi::OsString>) -> u8 {
    py.detach(|| {
        let mut stdout = std::io::stdout().lock();
        let mut stderr = std::io::stderr().lock();
        lichtung_plot_cli::run(arguments, &mut stdout, &mut stderr)
    })
}

#[pymodule(gil_used = true)]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("DataError", module.py().get_type::<DataError>())?;
    module.add("RenderError", module.py().get_type::<RenderError>())?;
    module.add_function(wrap_pyfunction!(_cli_main, module)?)?;
    errors::register(module)?;
    operation::register(module)?;
    callbacks::register(module)?;
    owner::register(module)?;
    output::register(module)?;
    recipe::register(module)?;
    input::register(module)?;
    values::register(module)
}
