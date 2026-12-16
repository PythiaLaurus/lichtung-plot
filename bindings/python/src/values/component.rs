//! Borrowed readback views for Plot GridLines and local Element rail components.

use lichtung_plot::coordinates::GridLines;
use lichtung_plot::layout::ComponentOptions;
use lichtung_plot::Element;
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::{PyTraverseError, PyVisit};

use super::elements::PyElement;
use super::numeric::{AxisRoots, PyGridLines};
use crate::callbacks::{self, CallbackRoots};

/// Isolated snapshot of one declared Plot component and its callback roots.
///
/// This is both the readback storage and the single attachment input, so bare
/// declarations and readback views share one declaration and options path.
pub(crate) enum ComponentSnapshot {
    GridLines {
        native: GridLines,
        roots: AxisRoots,
    },
    Element {
        native: Box<Element>,
        roots: CallbackRoots,
        options: Option<ComponentOptions>,
    },
}

/// Readback view of one attached Plot component in declaration order.
///
/// The view owns an isolated native snapshot and its Python callback roots.
/// Passing it to `Plot.component` reattaches the same declaration and options,
/// including GridLines breaks and an Element rail's side and gap.
#[pyclass(name = "PlotComponent", module = "lichtung_plot.layout", weakref)]
pub(crate) struct PyPlotComponent {
    kind: Option<ComponentSnapshot>,
}

fn cleared() -> PyErr {
    PyRuntimeError::new_err("this Plot component has been cleared by garbage collection")
}

impl PyPlotComponent {
    pub(crate) fn grid_lines(native: GridLines, roots: AxisRoots) -> Self {
        Self {
            kind: Some(ComponentSnapshot::GridLines { native, roots }),
        }
    }

    pub(crate) fn element(
        native: Element,
        roots: CallbackRoots,
        options: ComponentOptions,
    ) -> Self {
        Self {
            kind: Some(ComponentSnapshot::Element {
                native: Box::new(native),
                roots,
                options: Some(options),
            }),
        }
    }

    fn kind(&self) -> PyResult<&ComponentSnapshot> {
        self.kind.as_ref().ok_or_else(cleared)
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<ComponentSnapshot> {
        match self.kind()? {
            ComponentSnapshot::GridLines { native, roots } => Ok(ComponentSnapshot::GridLines {
                native: native.clone(),
                roots: roots.snapshot(py)?,
            }),
            ComponentSnapshot::Element {
                native,
                roots,
                options,
            } => {
                callbacks::ensure_live(py, roots)?;
                Ok(ComponentSnapshot::Element {
                    native: native.clone(),
                    roots: callbacks::clone_roots(py, roots)?,
                    options: *options,
                })
            }
        }
    }
}

#[pymethods]
impl PyPlotComponent {
    /// Selected physical rail side, or None for a data-area GridLines item.
    #[getter]
    fn side(&self) -> PyResult<Option<&'static str>> {
        match self.kind()? {
            ComponentSnapshot::GridLines { .. } => Ok(None),
            ComponentSnapshot::Element { options, .. } => {
                Ok(options.map(|options| options.get_side().as_str()))
            }
        }
    }

    /// Exact CSS-pixel rail clearance; zero for a GridLines item.
    #[getter]
    fn gap(&self) -> PyResult<f64> {
        match self.kind()? {
            ComponentSnapshot::GridLines { .. } => Ok(0.0),
            ComponentSnapshot::Element { options, .. } => {
                Ok(options.map_or(0.0, |options| options.get_gap()))
            }
        }
    }

    /// Borrowed element declaration snapshot, or None for GridLines.
    fn get_element(&self, py: Python<'_>) -> PyResult<Option<PyElement>> {
        match self.kind()? {
            ComponentSnapshot::Element { native, roots, .. } => {
                callbacks::ensure_live(py, roots)?;
                Ok(Some(PyElement::from_parts(
                    native.as_ref().clone(),
                    callbacks::clone_roots(py, roots)?,
                )))
            }
            ComponentSnapshot::GridLines { .. } => Ok(None),
        }
    }

    /// Borrowed gridline declaration snapshot, or None for an Element rail.
    fn get_grid_lines(&self, py: Python<'_>) -> PyResult<Option<PyGridLines>> {
        match self.kind()? {
            ComponentSnapshot::GridLines { native, roots } => Ok(Some(PyGridLines::from_parts(
                native.clone(),
                roots.snapshot(py)?,
            ))),
            ComponentSnapshot::Element { .. } => Ok(None),
        }
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        match self.kind.as_ref() {
            Some(ComponentSnapshot::GridLines { roots, .. }) => {
                for group in roots.groups() {
                    for root in group {
                        visit.call(root)?;
                    }
                }
            }
            Some(ComponentSnapshot::Element { roots, .. }) => {
                for root in roots {
                    visit.call(root)?;
                }
            }
            None => {}
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) -> PyResult<()> {
        let dropped = slf.try_borrow_mut()?.kind.take();
        drop(dropped);
        Ok(())
    }
}
