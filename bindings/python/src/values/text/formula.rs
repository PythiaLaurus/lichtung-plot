//! Fixed-size inline graphics with producer-supplied pen metrics.

use crate::values::{composition::PyImageAsset, layout_report::PyRect};
use lichtung_plot::text::FormulaBox;
use pyo3::{exceptions::PyTypeError, prelude::*};

/// A captured image and its baseline-relative geometry in CSS pixels.
#[pyclass(
    name = "FormulaBox",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(super) struct PyFormulaBox {
    pub(super) native: FormulaBox,
}

#[pymethods]
impl PyFormulaBox {
    /// Measure the baseline down from the image top. Give at most one side.
    #[staticmethod]
    #[pyo3(signature = (asset, *, baseline, width=None, height=None))]
    fn from_asset(
        asset: &PyImageAsset,
        #[pyo3(from_py_with = crate::input::numeric_argument)] baseline: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: Option<f64>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: Option<f64>,
    ) -> PyResult<Self> {
        let asset = asset.native.clone();
        let native = match (width, height) {
            (None, None) => FormulaBox::from_asset(asset, baseline),
            (Some(w), None) => FormulaBox::from_asset_with_width(asset, baseline, w),
            (None, Some(h)) => FormulaBox::from_asset_with_height(asset, baseline, h),
            (Some(_), Some(_)) => {
                return Err(PyTypeError::new_err(
                    "supply either width or height, not both",
                ));
            }
        }
        .map_err(crate::native_error)?;
        Ok(Self { native })
    }

    /// Set the pen metrics independently of the image rectangle, relative to the baseline pen.
    #[staticmethod]
    #[pyo3(signature = (asset, *, advance, ascent, descent, viewport))]
    fn with_metrics(
        asset: &PyImageAsset,
        #[pyo3(from_py_with = crate::input::numeric_argument)] advance: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] ascent: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] descent: f64,
        viewport: &PyRect,
    ) -> PyResult<Self> {
        let native = FormulaBox::with_metrics(
            asset.native.clone(),
            advance,
            ascent,
            descent,
            viewport.native,
        )
        .map_err(crate::native_error)?;
        Ok(Self { native })
    }

    #[getter]
    fn asset(&self) -> PyImageAsset {
        PyImageAsset {
            native: self.native.asset().clone(),
        }
    }

    #[getter]
    fn advance(&self) -> f64 {
        self.native.advance()
    }

    #[getter]
    fn ascent(&self) -> f64 {
        self.native.ascent()
    }

    #[getter]
    fn descent(&self) -> f64 {
        self.native.descent()
    }

    #[getter]
    fn viewport(&self) -> PyRect {
        PyRect {
            native: self.native.viewport(),
        }
    }
}
