//! Python handles for the core's versioned native declaration documents.

use std::path::PathBuf;

use lichtung_plot::recipe::Recipe;
use pyo3::prelude::*;

use crate::{
    callbacks,
    operation::{self, PyCancelToken},
    values::PyTheme,
};

#[pyclass(name = "Recipe", module = "lichtung_plot.recipe", skip_from_py_object)]
#[derive(Clone)]
pub(crate) struct PyRecipe {
    pub(crate) native: Recipe,
}

#[pymethods]
impl PyRecipe {
    /// Read a real local TOML declaration file.
    #[staticmethod]
    #[pyo3(signature=(path,*,cancel=None))]
    fn read(path: &Bound<'_, PyAny>, cancel: Option<PyRef<'_, PyCancelToken>>) -> PyResult<Self> {
        let native_path = path.extract::<PathBuf>()?;
        callbacks::with_operation(
            path.py(),
            Vec::new(),
            None,
            operation::options(cancel),
            move |operation| Recipe::read_with_operation(native_path, operation),
        )
        .map(|native| Self { native })
    }

    /// Restore an independent native Theme without consulting the context.
    fn theme(&self) -> PyResult<PyTheme> {
        self.native
            .theme()
            .map(|native| PyTheme { native })
            .map_err(crate::native_error)
    }

    /// Build the actual object described by this declaration.
    fn build(&self) -> PyResult<PyTheme> {
        self.theme()
    }

    /// Write this declaration to the supplied local TOML file.
    #[pyo3(signature=(path,*,cancel=None))]
    fn write(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<()> {
        let path = path.extract::<PathBuf>()?;
        let native = slf.borrow().native.clone();
        callbacks::with_operation(
            slf.py(),
            Vec::new(),
            None,
            operation::options(cancel),
            move |operation| native.write_with_operation(path, operation),
        )
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyRecipe>()
}
