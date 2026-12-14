//! Legend routes, authored guide declarations and their native picking results.

use lichtung_plot::coordinates::Orientation;
use lichtung_plot::guides::{GuideHit, Legend, LegendEntry, LegendGroup, LegendSymbol};
use lichtung_plot::layout::PanelContent;
use pyo3::exceptions::{PyMemoryError, PyValueError};
use pyo3::prelude::*;
use pyo3::{PyTraverseError, PyVisit};

use super::{
    color_scales::extract_color_any, numeric::PyNumericFormat, ordered_sequence, text_value,
    theme::PyQualitativePalette, PyColor, PyContinuousColorScale,
};
use crate::callbacks::{self, CallbackRoots};

fn guide_orientation(value: &str) -> PyResult<Orientation> {
    match value {
        "vertical" => Ok(Orientation::Vertical),
        "horizontal" => Ok(Orientation::Horizontal),
        _ => Err(PyValueError::new_err(
            "orientation must be 'vertical' or 'horizontal'",
        )),
    }
}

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

/// Visible guide ink. Read kind, section and index first.
///
/// Ticks have a value, bins have lower, upper and closed, and bins and
/// swatches have a color. Inapplicable attributes return None.
#[pyclass(
    name = "GuideHit",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(super) struct PyGuideHit(pub(super) GuideHit);

impl PyGuideHit {
    fn identity(&self) -> PyResult<(&'static str, usize, usize)> {
        match &self.0 {
            GuideHit::Swatch { section, index, .. } => Ok(("swatch", *section, *index)),
            GuideHit::ColorbarTick { section, index, .. } => {
                Ok(("colorbar_tick", *section, *index))
            }
            GuideHit::ColorbarBin { section, index, .. } => Ok(("colorbar_bin", *section, *index)),
            _ => Err(pyo3::exceptions::PyTypeError::new_err(
                "unsupported native guide hit",
            )),
        }
    }
}

#[pymethods]
impl PyGuideHit {
    #[getter]
    fn kind(&self) -> PyResult<&'static str> {
        Ok(self.identity()?.0)
    }

    #[getter]
    fn section(&self) -> PyResult<usize> {
        Ok(self.identity()?.1)
    }

    #[getter]
    fn index(&self) -> PyResult<usize> {
        Ok(self.identity()?.2)
    }

    /// Original tick value before formatting.
    #[getter]
    fn value(&self) -> Option<f64> {
        match &self.0 {
            GuideHit::ColorbarTick { value, .. } => Some(*value),
            _ => None,
        }
    }

    #[getter]
    fn lower(&self) -> Option<f64> {
        match &self.0 {
            GuideHit::ColorbarBin { lower, .. } => Some(*lower),
            _ => None,
        }
    }

    #[getter]
    fn upper(&self) -> Option<f64> {
        match &self.0 {
            GuideHit::ColorbarBin { upper, .. } => Some(*upper),
            _ => None,
        }
    }

    /// Included bin endpoints, using the spelling of IntervalKey.closed.
    #[getter]
    fn closed(&self) -> Option<&'static str> {
        match &self.0 {
            GuideHit::ColorbarBin { closed, .. } => {
                Some(super::data::interval_closed_name(*closed))
            }
            _ => None,
        }
    }

    /// Original RGBA paint before compositing.
    #[getter]
    fn color(&self) -> Option<PyColor> {
        match &self.0 {
            GuideHit::Swatch { color, .. } | GuideHit::ColorbarBin { color, .. } => {
                Some(PyColor { native: *color })
            }
            _ => None,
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
            native: LegendEntry::new(text_value(label)?, symbol.native.clone()),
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

    /// Display an ordered palette as adjacent cells, optionally labeled with str or Text.
    #[staticmethod]
    #[pyo3(signature = (palette, *, labels=None, orientation="horizontal", cell_size=None))]
    fn swatches(
        palette: &Bound<'_, PyAny>,
        labels: Option<&Bound<'_, PyAny>>,
        orientation: &str,
        #[pyo3(from_py_with = crate::input::numeric_argument)] cell_size: Option<f64>,
    ) -> PyResult<Self> {
        let orientation = guide_orientation(orientation)?;
        let mut native = if let Ok(palette) = palette.cast::<PyQualitativePalette>() {
            LegendGroup::swatches(&palette.get().native)
        } else {
            let colors = ordered_sequence(palette)?
                .try_iter()?
                .map(|item| extract_color_any(&item?))
                .collect::<PyResult<Vec<_>>>()?;
            LegendGroup::swatches(colors)
        }
        .map_err(crate::native_error)?
        .orientation(orientation);
        if let Some(labels) = labels {
            let labels = ordered_sequence(labels)?
                .try_iter()?
                .map(|item| text_value(&item?))
                .collect::<PyResult<Vec<_>>>()?;
            native = native.labels(labels).map_err(crate::native_error)?;
        }
        if let Some(side) = cell_size {
            native = native.cell_size(side).map_err(crate::native_error)?;
        }
        Self::new(native, None, Vec::new())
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
        let orientation = guide_orientation(orientation)?;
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
