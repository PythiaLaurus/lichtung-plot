//! The Python token holds no host pointer. Only a live Rust session owns the
//! borrowed notification; it relays the final state before progress is read.
use std::{
    sync::Mutex,
    thread::{self, ThreadId},
};

use lichtung_plot::output::NativeTarget;
use pyo3::{exceptions::PyRuntimeError, prelude::*};

use super::PyTarget;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Beginning,
    Recording,
    Contacted,
    Expired,
}

#[pyclass(frozen, name = "_HostContact", module = "lichtung_plot.output")]
pub(super) struct Contact {
    thread: ThreadId,
    state: Mutex<State>,
}

impl Contact {
    fn transition(&self, from: State, to: State) -> PyResult<()> {
        if self.thread != thread::current().id() {
            return Err(PyRuntimeError::new_err(
                "native target belongs to another thread",
            ));
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *state != from {
            return Err(PyRuntimeError::new_err(
                "native target is no longer in the required phase",
            ));
        }
        *state = to;
        Ok(())
    }
}

#[pymethods]
impl Contact {
    fn __call__(&self) -> PyResult<()> {
        self.transition(State::Recording, State::Contacted)
    }
}

#[pymethods]
impl PyTarget {
    /// During begin, defer host effects until the returned one-shot function
    /// is called. Call it immediately before the first host operation.
    fn defer(&self, py: Python<'_>) -> PyResult<Py<Contact>> {
        let marker = self
            .contact
            .as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("a byte device cannot defer native contact"))?;
        marker
            .get()
            .transition(State::Beginning, State::Recording)?;
        Ok(marker.clone_ref(py))
    }
}

pub(super) struct Host<'a> {
    marker: Py<Contact>,
    notify: Option<Box<dyn FnOnce() + 'a>>,
}

impl<'a> Host<'a> {
    pub(super) fn new(py: Python<'_>, target: NativeTarget<'a>) -> PyResult<Self> {
        let marker = Py::new(
            py,
            Contact {
                thread: thread::current().id(),
                state: Mutex::new(State::Beginning),
            },
        )?;
        Ok(Self {
            marker,
            notify: Some(Box::new(target.defer())),
        })
    }

    pub(super) fn proxy(&self, py: Python<'_>) -> Py<Contact> {
        self.marker.clone_ref(py)
    }

    pub(super) fn end_begin(&self) {
        let mut state = self
            .marker
            .get()
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *state == State::Beginning {
            *state = State::Contacted;
        }
    }
}

impl Drop for Host<'_> {
    fn drop(&mut self) {
        let previous = std::mem::replace(
            &mut *self
                .marker
                .get()
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            State::Expired,
        );
        // Without an explicit opt-in even a failing begin can affect the host.
        if previous != State::Recording {
            if let Some(notify) = self.notify.take() {
                notify();
            }
        }
    }
}
