//! Legend routes, authored guide declarations and their native picking results.

use lichtung_plot::coordinates::Orientation;
use lichtung_plot::guides::{GuideHit, Legend, LegendEntry, LegendGroup, LegendSymbol};
use lichtung_plot::layout::PanelContent;
use pyo3::exceptions::{PyMemoryError, PyValueError};
use pyo3::prelude::*;
use pyo3::{PyTraverseError, PyVisit};

use super::{numeric::PyNumericFormat, text_value, PyColor, PyContinuousColorScale};
use crate::callbacks::{self, CallbackRoots};

/// Move a complete scientific legend to a Canvas panel.
#[pyclass(
    name = "Legend",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq, Eq)]
pub(crate) struct PyLegend {
    pub(crate) native: Legend,
}

#[pymethods]
impl PyLegend {
    /// Move the Canvas legend when the policy is "shared".
    #[staticmethod]
    fn shared() -> Self {
        Self {
            native: Legend::shared(),
        }
    }

    /// Select a Plot by name, (row, column) or PanelPath under "per_plot".
    #[staticmethod]
    fn from_panel(path: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: Legend::from_panel(super::data::access::panel_selector(path)?),
        })
    }
}

/// Visible guide ink with its declaration ordinal and original RGBA color.
#[pyclass(
    name = "GuideHit",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    get_all,
    skip_from_py_object
)]
#[derive(PartialEq, Eq)]
pub(super) struct PyGuideHit {
    kind: &'static str,
    section: usize,
    index: usize,
    color: PyColor,
}

impl PyGuideHit {
    pub(super) fn from_native(hit: &GuideHit) -> PyResult<Self> {
        match *hit {
            GuideHit::Swatch {
                section,
                index,
                color,
            } => Ok(Self {
                kind: "swatch",
                section,
                index,
                color: PyColor { native: color },
            }),
            _ => Err(pyo3::exceptions::PyNotImplementedError::new_err(
                "unsupported native guide hit",
            )),
        }
    }
}

/// A literal key for an authored legend entry.
#[pyclass(
    name = "LegendSymbol",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq, Eq)]
struct PyLegendSymbol {
    native: LegendSymbol,
}

#[pymethods]
impl PyLegendSymbol {
    /// Use the supplied RGBA color for a solid swatch.
    #[staticmethod]
    fn fill(color: &PyColor) -> Self {
        Self {
            native: LegendSymbol::fill(color.native),
        }
    }
}

/// Pair a string or native Text label with a legend symbol.
#[pyclass(
    name = "LegendEntry",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq, Eq)]
struct PyLegendEntry {
    native: LegendEntry,
}

#[pymethods]
impl PyLegendEntry {
    #[new]
    fn new(label: &Bound<'_, PyAny>, symbol: &PyLegendSymbol) -> PyResult<Self> {
        Ok(Self {
            native: LegendEntry::new(text_value(label)?, symbol.native),
        })
    }
}

/// An independent explanation placed as one Canvas panel.
#[pyclass(
    name = "LegendGroup",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
pub(crate) struct PyLegendGroup {
    native: LegendGroup,
    roots: CallbackRoots,
}

impl PartialEq for PyLegendGroup {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
    }
}

impl PyLegendGroup {
    fn new(
        mut native: LegendGroup,
        title: Option<&Bound<'_, PyAny>>,
        roots: CallbackRoots,
    ) -> PyResult<Self> {
        if let Some(title) = title {
            native = native.title(text_value(title)?);
        }
        Ok(Self { native, roots })
    }

    pub(crate) fn panel_content(&self, py: Python<'_>) -> PyResult<(PanelContent, CallbackRoots)> {
        let content = PanelContent::try_from(&self.native).map_err(crate::native_error)?;
        callbacks::ensure_live(py, &self.roots)?;
        Ok((content, callbacks::clone_roots(py, &self.roots)?))
    }
}

#[pymethods]
impl PyLegendGroup {
    /// Capture a nonempty sequence in order, including repeated labels and colors.
    #[staticmethod]
    #[pyo3(signature = (entries, *, title=None))]
    fn entries(
        entries: Vec<PyRef<'_, PyLegendEntry>>,
        title: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let native = LegendGroup::entries(entries.into_iter().map(|entry| entry.native.clone()))
            .map_err(crate::native_error)?;
        Self::new(native, title, Vec::new())
    }

    /// Explain a continuous scale with its own domain, increasing upwards or to the right.
    #[staticmethod]
    #[pyo3(signature = (scale, *, title=None, orientation="vertical", format=None))]
    fn colorbar(
        py: Python<'_>,
        scale: &PyContinuousColorScale,
        title: Option<&Bound<'_, PyAny>>,
        orientation: &str,
        format: Option<&PyNumericFormat>,
    ) -> PyResult<Self> {
        let orientation = match orientation {
            "vertical" => Orientation::Vertical,
            "horizontal" => Orientation::Horizontal,
            _ => {
                return Err(PyValueError::new_err(
                    "orientation must be 'vertical' or 'horizontal'",
                ))
            }
        };
        let (scale, mut roots) = scale.snapshot(py)?;
        let mut native = LegendGroup::colorbar(scale)
            .map_err(crate::native_error)?
            .orientation(orientation);
        if let Some(format) = format {
            let (policy, callbacks) = format.snapshot(py)?;
            native = native.format(policy);
            roots
                .try_reserve(callbacks.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            roots.extend(callbacks);
        }
        Self::new(native, title, roots)
    }

    #[expect(clippy::needless_pass_by_value, reason = "PyO3 traversal signature")]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyLegend>()?;
    module.add_class::<PyGuideHit>()?;
    module.add_class::<PyLegendSymbol>()?;
    module.add_class::<PyLegendEntry>()?;
    module.add_class::<PyLegendGroup>()
}
