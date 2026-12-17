//! Standalone tick bands and plot gridlines captured from Python axes.

use lichtung_plot::coordinates::{GridLines, Ticks};
use lichtung_plot::layout::PanelContent;
use pyo3::prelude::*;
use pyo3::{PyTraverseError, PyVisit};

use super::{AxisRoots, PyAxis};
use crate::callbacks::CallbackRoots;
use crate::native_error;

/// One major or minor tick band of a captured independent axis.
#[pyclass(name = "Ticks", module = "lichtung_plot.coordinates", weakref)]
pub(crate) struct PyTicks {
    native: Option<Ticks>,
    roots: AxisRoots,
}

impl PyTicks {
    pub(crate) fn from_parts(native: Ticks, roots: AxisRoots) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<(Ticks, AxisRoots)> {
        let native = self
            .native
            .as_ref()
            .ok_or_else(super::super::cleared)?
            .clone();
        Ok((native, self.roots.snapshot(py)?))
    }

    fn live_native(&self, py: Python<'_>) -> PyResult<&Ticks> {
        let native = self.native.as_ref().ok_or_else(super::super::cleared)?;
        self.roots.check_live(py)?;
        Ok(native)
    }

    pub(crate) fn panel_content(&self, py: Python<'_>) -> PyResult<(PanelContent, CallbackRoots)> {
        let native = self.live_native(py)?;
        let content = PanelContent::try_from(native).map_err(native_error)?;
        Ok((content, self.roots.pinned_roots(py)?))
    }

    pub(crate) fn composition_snapshot(&self, py: Python<'_>) -> PyResult<(Ticks, CallbackRoots)> {
        let native = self
            .native
            .as_ref()
            .ok_or_else(super::super::cleared)?
            .clone();
        let roots = self.roots.pinned_roots(py)?;
        Ok((native, roots))
    }
}

#[pymethods]
impl PyTicks {
    /// Capture a major tick band from the original axis declaration.
    #[staticmethod]
    fn major(py: Python<'_>, axis: &PyAxis) -> PyResult<Self> {
        let (native, roots) = axis.snapshot(py)?;
        Ok(Self {
            native: Some(Ticks::major(&native)),
            roots,
        })
    }

    /// Capture a minor tick band; placement requires enabled numeric minor ticks.
    #[staticmethod]
    fn minor(py: Python<'_>, axis: &PyAxis) -> PyResult<Self> {
        let (native, roots) = axis.snapshot(py)?;
        Ok(Self {
            native: Some(Ticks::minor(&native)),
            roots,
        })
    }

    /// Return a new band with its labels requested or hidden.
    fn show_labels(&self, py: Python<'_>, visible: bool) -> PyResult<Self> {
        let (native, roots) = self.snapshot(py)?;
        Ok(Self {
            native: Some(native.show_labels(visible)),
            roots,
        })
    }

    /// Whether this band requests labels.
    #[getter]
    fn labels_visible(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.labels_visible())
    }

    /// Whether this band selects minor rather than major ticks.
    #[getter]
    fn is_minor(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.is_minor())
    }

    /// The original axis declaration, before applying this band's visibility.
    fn get_axis(&self, py: Python<'_>) -> PyResult<PyAxis> {
        let (native, roots) = self.snapshot(py)?;
        Ok(PyAxis {
            native: native.get_axis().clone(),
            roots,
        })
    }

    fn __eq__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        let Ok(other) = other.extract::<PyRef<'_, Self>>() else {
            return Ok(false);
        };
        Ok(self.live_native(py)? == other.live_native(py)?)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for group in self.roots.groups() {
            for root in group {
                visit.call(root)?;
            }
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) -> PyResult<()> {
        let retired = {
            let mut value = slf.try_borrow_mut()?;
            (value.native.take(), std::mem::take(&mut value.roots))
        };
        drop(retired);
        Ok(())
    }
}

/// Gridlines derived from one captured independent or panel-borrowed axis.
#[pyclass(name = "GridLines", module = "lichtung_plot.coordinates", weakref)]
pub(crate) struct PyGridLines {
    native: Option<GridLines>,
    roots: AxisRoots,
}

impl PyGridLines {
    pub(crate) fn from_parts(native: GridLines, roots: AxisRoots) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<(GridLines, AxisRoots)> {
        let native = self
            .native
            .as_ref()
            .ok_or_else(super::super::cleared)?
            .clone();
        Ok((native, self.roots.snapshot(py)?))
    }

    fn live_native(&self, py: Python<'_>) -> PyResult<&GridLines> {
        let native = self.native.as_ref().ok_or_else(super::super::cleared)?;
        self.roots.check_live(py)?;
        Ok(native)
    }
}

#[pymethods]
impl PyGridLines {
    /// Capture major gridlines from the original axis declaration.
    #[staticmethod]
    fn major(py: Python<'_>, axis: &PyAxis) -> PyResult<Self> {
        let (native, roots) = axis.snapshot(py)?;
        Ok(Self {
            native: Some(GridLines::major(&native)),
            roots,
        })
    }

    /// Capture minor gridlines; attachment requires enabled numeric minor ticks.
    #[staticmethod]
    fn minor(py: Python<'_>, axis: &PyAxis) -> PyResult<Self> {
        let (native, roots) = axis.snapshot(py)?;
        Ok(Self {
            native: Some(GridLines::minor(&native)),
            roots,
        })
    }

    /// Whether this component selects minor rather than major gridlines.
    #[getter]
    fn is_minor(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.is_minor())
    }

    /// The original axis declaration, before gridline selection.
    fn get_axis(&self, py: Python<'_>) -> PyResult<PyAxis> {
        let (native, roots) = self.snapshot(py)?;
        Ok(PyAxis {
            native: native.get_axis().clone(),
            roots,
        })
    }

    fn __eq__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        let Ok(other) = other.extract::<PyRef<'_, Self>>() else {
            return Ok(false);
        };
        Ok(self.live_native(py)? == other.live_native(py)?)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for group in self.roots.groups() {
            for root in group {
                visit.call(root)?;
            }
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) -> PyResult<()> {
        let retired = {
            let mut value = slf.try_borrow_mut()?;
            (value.native.take(), std::mem::take(&mut value.roots))
        };
        drop(retired);
        Ok(())
    }
}
