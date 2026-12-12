//! Explicit offline LaTeX preparation, separate from native text layout.

use std::path::PathBuf;

use lichtung_plot::{
    errors::{Diagnostic, ErrorContext, OperationPhase},
    Error,
};
use lichtung_plot_cli::{LocalLatex, LocalLatexError};
use pyo3::prelude::*;

use super::PyFormulaBox;

// PyO3's PathBuf extraction accepts only str results from __fspath__.
// Use Python's filesystem encoding for bytes and byte-valued PathLike objects.
fn executable(value: &Bound<'_, PyAny>) -> PyResult<Option<PathBuf>> {
    if value.is_none() {
        return Ok(None);
    }
    value
        .py()
        .import("os")?
        .call_method1("fsdecode", (value,))?
        .extract()
}

/// Prepare trusted LaTeX using local Tectonic 0.15.0 and Ghostscript 10.
/// Only math() runs the tools. Packages and fonts must already be cached.
#[pyclass(
    name = "LocalLatex",
    module = "lichtung_plot.text",
    frozen,
    skip_from_py_object
)]
pub(super) struct PyLocalLatex {
    native: LocalLatex,
}

#[pymethods]
impl PyLocalLatex {
    #[new]
    #[pyo3(signature = (*, preamble="", tectonic=None, ghostscript=None))]
    fn new(
        preamble: &str,
        #[pyo3(from_py_with = executable)] tectonic: Option<PathBuf>,
        #[pyo3(from_py_with = executable)] ghostscript: Option<PathBuf>,
    ) -> Self {
        let mut native = LocalLatex::default().preamble(preamble);
        if let Some(path) = tectonic {
            native = native.tectonic(path);
        }
        if let Some(path) = ghostscript {
            native = native.ghostscript(path);
        }
        Self { native }
    }

    /// Typeset one math body without delimiters. Scale the 10 TeX pt em to size_px CSS pixels.
    #[pyo3(signature = (source, *, size_px))]
    fn math(
        &self,
        py: Python<'_>,
        source: &str,
        #[pyo3(from_py_with = crate::input::numeric_argument)] size_px: f64,
    ) -> PyResult<PyFormulaBox> {
        py.detach(|| self.native.math(source, size_px))
            .map(|native| PyFormulaBox { native })
            .map_err(latex_error)
    }
}

fn latex_error(error: LocalLatexError) -> PyErr {
    let prepare = |message: String| {
        Diagnostic::from(message)
            .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare))
    };
    crate::native_error(match error {
        LocalLatexError::Core(original) => original,
        LocalLatexError::Io(cause) => Error::Io(cause),
        LocalLatexError::Input(_) => Error::Data(prepare(error.to_string())),
        _ => Error::Render(prepare(error.to_string())),
    })
}
