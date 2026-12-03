//! Binding of the single native per-call cancellation token.

use lichtung_plot::operation::{CancelToken, OperationOptions};
use pyo3::prelude::*;

#[pyclass(
    frozen,
    name = "CancelToken",
    module = "lichtung_plot.operation",
    skip_from_py_object
)]
pub(crate) struct PyCancelToken {
    native: CancelToken,
}

#[pymethods]
impl PyCancelToken {
    #[new]
    fn new() -> Self {
        Self {
            native: CancelToken::new(),
        }
    }

    fn cancel(&self) {
        self.native.cancel();
    }

    #[getter]
    fn is_cancelled(&self) -> bool {
        self.native.is_cancelled()
    }
}

pub(crate) fn options(
    cancel: Option<PyRef<'_, PyCancelToken>>,
    memory_limit_bytes: Option<u64>,
    work_limit: Option<u64>,
) -> OperationOptions {
    OperationOptions::default()
        .cancellation(cancel.map(|token| token.native.clone()))
        .memory_limit_bytes(memory_limit_bytes)
        .work_limit(work_limit)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyCancelToken>()
}
