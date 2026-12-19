//! A session writer is only usable from the currently executing device method.

use pyo3::{exceptions::PyRuntimeError, prelude::*};
use std::{io::Write, sync::Mutex};

use crate::callbacks::{with_device_writer, ContextKey};

#[pyclass(frozen, name = "DeviceWriter", module = "lichtung_plot.output")]
pub(super) struct PyDeviceWriter {
    key: Mutex<Option<ContextKey>>,
}

#[pymethods]
impl PyDeviceWriter {
    fn write_all(&self, py: Python<'_>, bytes: &[u8]) -> PyResult<()> {
        let key = self
            .key
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .ok_or_else(|| PyRuntimeError::new_err("device writer is no longer active"))?;
        key.write_all(py, bytes)
    }
}

pub(super) struct Sink<'a> {
    writer: &'a mut dyn Write,
    proxy: Py<PyDeviceWriter>,
}

impl<'a> Sink<'a> {
    pub(super) fn new(py: Python<'_>, writer: &'a mut dyn Write) -> PyResult<Self> {
        let proxy = Py::new(
            py,
            PyDeviceWriter {
                key: Mutex::new(None),
            },
        )?;
        Ok(Self { writer, proxy })
    }

    pub(super) fn proxy(&self, py: Python<'_>) -> Py<PyDeviceWriter> {
        self.proxy.clone_ref(py)
    }

    pub(super) fn during<R>(&mut self, call: impl FnOnce() -> R) -> R {
        with_device_writer(self.writer, |key| {
            *self
                .proxy
                .get()
                .key
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(key);
            call()
        })
    }
}
