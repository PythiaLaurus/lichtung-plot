//! Borrowed readback views for Plot GridLines, rails and text/guide components.

use lichtung_plot::coordinates::GridLines;
use lichtung_plot::guides::{Legend, LegendEntry, LegendGroup, LegendSymbol};
use lichtung_plot::layout::{ComponentOptions, TextPanel};
use lichtung_plot::{Element, Text};
use pyo3::exceptions::{PyMemoryError, PyRuntimeError};
use pyo3::prelude::*;
use pyo3::{PyTraverseError, PyVisit};

use super::elements::PyElement;
use super::numeric::{AxisRoots, PyGridLines};
use super::text_owners::PyTextPanel;
use super::{PyLegend, PyLegendEntry, PyLegendGroup, PyLegendSymbol, PyText};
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
    Text {
        native: Text,
        options: Option<ComponentOptions>,
    },
    TextPanel {
        native: TextPanel,
        options: Option<ComponentOptions>,
    },
    Legend {
        native: Legend,
        roots: Vec<CallbackRoots>,
        options: Option<ComponentOptions>,
    },
    LegendGroup {
        native: LegendGroup,
        roots: CallbackRoots,
        options: Option<ComponentOptions>,
    },
    LegendEntry {
        native: LegendEntry,
        roots: CallbackRoots,
        options: Option<ComponentOptions>,
    },
    LegendSymbol {
        native: LegendSymbol,
        roots: CallbackRoots,
        options: Option<ComponentOptions>,
    },
}

/// Readback view of one attached Plot component in declaration order.
///
/// The view owns an isolated native snapshot and its Python callback roots.
/// Passing it to `Plot.component` reattaches the same declaration and options,
/// including GridLines breaks and a rail's side and gap.
#[pyclass(name = "PlotComponent", module = "lichtung_plot.layout", weakref)]
pub(crate) struct PyPlotComponent {
    kind: Option<ComponentSnapshot>,
}

fn cleared() -> PyErr {
    PyRuntimeError::new_err("this Plot component has been cleared by garbage collection")
}

fn clone_callback_roots(py: Python<'_>, roots: &CallbackRoots) -> PyResult<CallbackRoots> {
    callbacks::ensure_live(py, roots)?;
    callbacks::clone_roots(py, roots)
}

impl PyPlotComponent {
    pub(crate) fn from_snapshot(kind: ComponentSnapshot) -> Self {
        Self { kind: Some(kind) }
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
            ComponentSnapshot::Text { native, options } => Ok(ComponentSnapshot::Text {
                native: native.clone(),
                options: *options,
            }),
            ComponentSnapshot::TextPanel { native, options } => Ok(ComponentSnapshot::TextPanel {
                native: native.clone(),
                options: *options,
            }),
            ComponentSnapshot::Legend {
                native,
                roots,
                options,
            } => {
                let mut copied = Vec::new();
                copied
                    .try_reserve(roots.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                for group in roots {
                    copied.push(clone_callback_roots(py, group)?);
                }
                Ok(ComponentSnapshot::Legend {
                    native: native.clone(),
                    roots: copied,
                    options: *options,
                })
            }
            ComponentSnapshot::LegendGroup {
                native,
                roots,
                options,
            } => Ok(ComponentSnapshot::LegendGroup {
                native: native.clone(),
                roots: clone_callback_roots(py, roots)?,
                options: *options,
            }),
            ComponentSnapshot::LegendEntry {
                native,
                roots,
                options,
            } => Ok(ComponentSnapshot::LegendEntry {
                native: native.clone(),
                roots: clone_callback_roots(py, roots)?,
                options: *options,
            }),
            ComponentSnapshot::LegendSymbol {
                native,
                roots,
                options,
            } => Ok(ComponentSnapshot::LegendSymbol {
                native: native.clone(),
                roots: clone_callback_roots(py, roots)?,
                options: *options,
            }),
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
            ComponentSnapshot::Element { options, .. }
            | ComponentSnapshot::Text { options, .. }
            | ComponentSnapshot::TextPanel { options, .. }
            | ComponentSnapshot::Legend { options, .. }
            | ComponentSnapshot::LegendGroup { options, .. }
            | ComponentSnapshot::LegendEntry { options, .. }
            | ComponentSnapshot::LegendSymbol { options, .. } => {
                Ok(options.map(|options| options.get_side().as_str()))
            }
        }
    }

    /// Exact CSS-pixel rail clearance; zero for a GridLines item.
    #[getter]
    fn gap(&self) -> PyResult<f64> {
        match self.kind()? {
            ComponentSnapshot::GridLines { .. } => Ok(0.0),
            ComponentSnapshot::Element { options, .. }
            | ComponentSnapshot::Text { options, .. }
            | ComponentSnapshot::TextPanel { options, .. }
            | ComponentSnapshot::Legend { options, .. }
            | ComponentSnapshot::LegendGroup { options, .. }
            | ComponentSnapshot::LegendEntry { options, .. }
            | ComponentSnapshot::LegendSymbol { options, .. } => {
                Ok(options.map_or(0.0, |options| options.get_gap()))
            }
        }
    }

    /// Borrowed element declaration snapshot, or None for other components.
    fn get_element(&self, py: Python<'_>) -> PyResult<Option<PyElement>> {
        match self.kind()? {
            ComponentSnapshot::Element { native, roots, .. } => {
                callbacks::ensure_live(py, roots)?;
                Ok(Some(PyElement::from_parts(
                    native.as_ref().clone(),
                    callbacks::clone_roots(py, roots)?,
                )))
            }
            _ => Ok(None),
        }
    }

    /// Borrowed gridline declaration snapshot, or None for other components.
    fn get_grid_lines(&self, py: Python<'_>) -> PyResult<Option<PyGridLines>> {
        match self.kind()? {
            ComponentSnapshot::GridLines { native, roots } => Ok(Some(PyGridLines::from_parts(
                native.clone(),
                roots.snapshot(py)?,
            ))),
            _ => Ok(None),
        }
    }

    /// Borrowed bare text declaration snapshot, or None for other components.
    fn get_text(&self) -> PyResult<Option<PyText>> {
        match self.kind()? {
            ComponentSnapshot::Text { native, .. } => Ok(Some(PyText::from(native))),
            _ => Ok(None),
        }
    }

    /// Borrowed two-row text-panel declaration snapshot, or None for other components.
    fn get_text_panel(&self) -> PyResult<Option<PyTextPanel>> {
        match self.kind()? {
            ComponentSnapshot::TextPanel { native, .. } => Ok(Some(PyTextPanel {
                native: native.clone(),
            })),
            _ => Ok(None),
        }
    }

    /// Borrowed independent legend declaration snapshot, or None for other components.
    fn get_legend(&self, py: Python<'_>) -> PyResult<Option<PyLegend>> {
        match self.kind()? {
            ComponentSnapshot::Legend { native, roots, .. } => {
                let mut copied = Vec::new();
                copied
                    .try_reserve(roots.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                for group in roots {
                    copied.push(clone_callback_roots(py, group)?);
                }
                Ok(Some(PyLegend::from_parts(native.clone(), copied)))
            }
            _ => Ok(None),
        }
    }

    /// Borrowed legend-group declaration snapshot, or None for other components.
    fn get_legend_group(&self, py: Python<'_>) -> PyResult<Option<PyLegendGroup>> {
        match self.kind()? {
            ComponentSnapshot::LegendGroup { native, roots, .. } => Ok(Some(
                PyLegendGroup::from_parts(native.clone(), clone_callback_roots(py, roots)?),
            )),
            _ => Ok(None),
        }
    }

    /// Borrowed legend-entry declaration snapshot, or None for other components.
    fn get_legend_entry(&self, py: Python<'_>) -> PyResult<Option<PyLegendEntry>> {
        match self.kind()? {
            ComponentSnapshot::LegendEntry { native, roots, .. } => Ok(Some(
                PyLegendEntry::from_parts(native.clone(), clone_callback_roots(py, roots)?),
            )),
            _ => Ok(None),
        }
    }

    /// Borrowed legend-symbol declaration snapshot, or None for other components.
    fn get_legend_symbol(&self, py: Python<'_>) -> PyResult<Option<PyLegendSymbol>> {
        match self.kind()? {
            ComponentSnapshot::LegendSymbol { native, roots, .. } => Ok(Some(
                PyLegendSymbol::from_parts(native.clone(), clone_callback_roots(py, roots)?),
            )),
            _ => Ok(None),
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
            Some(
                ComponentSnapshot::Element { roots, .. }
                | ComponentSnapshot::LegendGroup { roots, .. }
                | ComponentSnapshot::LegendEntry { roots, .. }
                | ComponentSnapshot::LegendSymbol { roots, .. },
            ) => {
                for root in roots {
                    visit.call(root)?;
                }
            }
            Some(ComponentSnapshot::Legend { roots, .. }) => {
                for group in roots {
                    for root in group {
                        visit.call(root)?;
                    }
                }
            }
            Some(ComponentSnapshot::Text { .. } | ComponentSnapshot::TextPanel { .. }) | None => {}
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) -> PyResult<()> {
        let dropped = slf.try_borrow_mut()?.kind.take();
        drop(dropped);
        Ok(())
    }
}
