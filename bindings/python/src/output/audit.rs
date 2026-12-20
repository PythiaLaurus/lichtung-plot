//! Typed Python views for independent publication presets and final-size preflight.

use lichtung_plot::output::{self as native, PublicationSpec};
use pyo3::{exceptions::PyOverflowError, prelude::*, types::PyTuple};

use crate::{data_error, native_error};

fn parse_columns(value: &Bound<'_, PyAny>, venue: &str) -> PyResult<u8> {
    match crate::input::numeric_argument::<i64>(value) {
        Ok(raw) => u8::try_from(raw).map_err(|_| {
            data_error(format!(
                "{venue} publication preset column count out of range: {raw}"
            ))
        }),
        Err(err) if err.is_instance_of::<PyOverflowError>(value.py()) => Err(data_error(format!(
            "{venue} publication preset column count out of range"
        ))),
        Err(err) => Err(err),
    }
}

/// Target final-size publication specification, independent of Theme.
#[pyclass(
    name = "PublicationSpec",
    module = "lichtung_plot.output",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct PyPublicationSpec {
    pub(super) native: PublicationSpec,
}

#[pymethods]
impl PyPublicationSpec {
    #[staticmethod]
    #[pyo3(signature = (columns))]
    fn nature(columns: &Bound<'_, PyAny>) -> PyResult<Self> {
        let count = parse_columns(columns, "Nature")?;
        PublicationSpec::nature(count)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (columns))]
    fn science(columns: &Bound<'_, PyAny>) -> PyResult<Self> {
        let count = parse_columns(columns, "Science")?;
        PublicationSpec::science(count)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (columns))]
    fn chi(columns: &Bound<'_, PyAny>) -> PyResult<Self> {
        let count = parse_columns(columns, "CHI (sigconf)")?;
        PublicationSpec::chi(count)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (width_mm))]
    fn custom(
        #[pyo3(from_py_with = crate::input::numeric_argument)] width_mm: f64,
    ) -> PyResult<Self> {
        PublicationSpec::custom(width_mm)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[getter]
    fn venue(&self) -> &'static str {
        self.native.venue().as_str()
    }

    #[getter]
    fn columns(&self) -> Option<u8> {
        self.native.columns()
    }

    #[getter]
    fn width_mm(&self) -> f64 {
        self.native.width_mm()
    }

    #[getter]
    fn width_in(&self) -> f64 {
        self.native.width_in()
    }

    #[getter]
    fn max_height_mm(&self) -> Option<f64> {
        self.native.max_height_mm()
    }

    fn __repr__(&self) -> String {
        match self.native.columns() {
            Some(cols) => format!(
                "PublicationSpec.{}({cols})  # width_mm={}",
                self.native.venue().as_str(),
                self.native.width_mm()
            ),
            None => format!("PublicationSpec.custom({})", self.native.width_mm()),
        }
    }
}

/// One structured finding from frozen final-size preflight review.
#[pyclass(
    name = "PublicationFinding",
    module = "lichtung_plot.output",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
struct PyPublicationFinding(native::PublicationFinding);

#[pymethods]
impl PyPublicationFinding {
    #[getter]
    fn severity(&self) -> &'static str {
        self.0.severity().as_str()
    }

    #[getter]
    fn check(&self) -> &'static str {
        self.0.check().as_str()
    }

    #[getter]
    fn measured(&self) -> Option<f64> {
        self.0.measured()
    }

    #[getter]
    fn unit(&self) -> Option<&'static str> {
        self.0.unit()
    }

    #[getter]
    fn message(&self) -> &str {
        self.0.message()
    }

    fn __repr__(&self) -> String {
        format!(
            "PublicationFinding(severity={:?}, check={:?}, measured={:?}, unit={:?}, message={:?})",
            self.0.severity().as_str(),
            self.0.check().as_str(),
            self.0.measured(),
            self.0.unit(),
            self.0.message(),
        )
    }
}

/// Typed final-size preflight report over one frozen Output.
#[pyclass(
    name = "PublicationReport",
    module = "lichtung_plot.output",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(super) struct PyPublicationReport(pub(super) native::PublicationReport);

#[pymethods]
impl PyPublicationReport {
    #[getter]
    fn spec(&self) -> PyPublicationSpec {
        PyPublicationSpec {
            native: self.0.spec(),
        }
    }

    #[getter]
    fn source_width_mm(&self) -> f64 {
        self.0.source_width_mm()
    }

    #[getter]
    fn source_height_mm(&self) -> f64 {
        self.0.source_height_mm()
    }

    #[getter]
    fn final_width_mm(&self) -> f64 {
        self.0.final_width_mm()
    }

    #[getter]
    fn final_height_mm(&self) -> f64 {
        self.0.final_height_mm()
    }

    #[getter]
    fn scale(&self) -> f64 {
        self.0.scale()
    }

    #[getter]
    fn min_text_pt(&self) -> Option<f64> {
        self.0.min_text_pt()
    }

    #[getter]
    fn max_text_pt(&self) -> Option<f64> {
        self.0.max_text_pt()
    }

    #[getter]
    fn text_run_count(&self) -> usize {
        self.0.text_run_count()
    }

    #[getter]
    fn ordinary_text_min_pt(&self) -> Option<f64> {
        self.0.ordinary_text_min_pt()
    }

    #[getter]
    fn ordinary_text_max_pt(&self) -> Option<f64> {
        self.0.ordinary_text_max_pt()
    }

    #[getter]
    fn panel_tag_min_pt(&self) -> Option<f64> {
        self.0.panel_tag_min_pt()
    }

    #[getter]
    fn panel_tag_max_pt(&self) -> Option<f64> {
        self.0.panel_tag_max_pt()
    }

    #[getter]
    fn panel_tag_count(&self) -> usize {
        self.0.panel_tag_count()
    }

    #[getter]
    fn math_run_count(&self) -> usize {
        self.0.math_run_count()
    }

    #[getter]
    fn min_stroke_pt(&self) -> Option<f64> {
        self.0.min_stroke_pt()
    }

    #[getter]
    fn max_stroke_pt(&self) -> Option<f64> {
        self.0.max_stroke_pt()
    }

    #[getter]
    fn stroke_count(&self) -> usize {
        self.0.stroke_count()
    }

    #[getter]
    fn min_raster_dpi(&self) -> Option<f64> {
        self.0.min_raster_dpi()
    }

    #[getter]
    fn max_raster_dpi(&self) -> Option<f64> {
        self.0.max_raster_dpi()
    }

    #[getter]
    fn raster_image_count(&self) -> usize {
        self.0.raster_image_count()
    }

    #[getter]
    fn deferred_pixel_field_count(&self) -> usize {
        self.0.deferred_pixel_field_count()
    }

    #[getter]
    fn external_svg_count(&self) -> usize {
        self.0.external_svg_count()
    }

    #[getter]
    fn min_marker_pt(&self) -> Option<f64> {
        self.0.min_marker_pt()
    }

    #[getter]
    fn max_marker_pt(&self) -> Option<f64> {
        self.0.max_marker_pt()
    }

    #[getter]
    fn marker_count(&self) -> usize {
        self.0.marker_count()
    }

    #[getter]
    fn font_count(&self) -> usize {
        self.0.font_count()
    }

    #[getter]
    fn embeddable_font_count(&self) -> usize {
        self.0.embeddable_font_count()
    }

    #[getter]
    fn subsettable_font_count(&self) -> usize {
        self.0.subsettable_font_count()
    }

    #[getter]
    fn non_embeddable_font_count(&self) -> usize {
        self.0.non_embeddable_font_count()
    }

    #[getter]
    fn findings<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.0.findings().iter().cloned().map(PyPublicationFinding),
        )
    }

    #[getter]
    fn has_warnings(&self) -> bool {
        self.0.has_warnings()
    }

    #[getter]
    fn has_limitations(&self) -> bool {
        self.0.has_limitations()
    }

    fn __repr__(&self) -> String {
        format!(
            "PublicationReport(venue={:?}, final_size_mm=({:.2}, {:.2}), scale={:.4}, findings={})",
            self.0.spec().venue().as_str(),
            self.0.final_width_mm(),
            self.0.final_height_mm(),
            self.0.scale(),
            self.0.findings().len(),
        )
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPublicationSpec>()?;
    module.add_class::<PyPublicationReport>()?;
    module.add_class::<PyPublicationFinding>()
}
