//! Authored guide declarations and their native picking results.

use lichtung_plot::guides::{GuideHit, LegendEntry, LegendGroup, LegendSymbol};
use pyo3::prelude::*;

use super::{text_value, PyColor};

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
#[derive(PartialEq, Eq)]
pub(crate) struct PyLegendGroup {
    pub(crate) native: LegendGroup,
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
        let mut native =
            LegendGroup::entries(entries.into_iter().map(|entry| entry.native.clone()))
                .map_err(crate::native_error)?;
        if let Some(title) = title {
            native = native.title(text_value(title)?);
        }
        Ok(Self { native })
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyGuideHit>()?;
    module.add_class::<PyLegendSymbol>()?;
    module.add_class::<PyLegendEntry>()?;
    module.add_class::<PyLegendGroup>()
}
