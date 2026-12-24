//! Typed Python views for independent publication presets and final-size preflight.

use lichtung_plot::output::{self as native, PublicationSpec};
use pyo3::{exceptions::PyOverflowError, prelude::*, types::PyTuple};

use crate::values::{
    data::access::{layer_slot_object, PyPanelPath},
    is_omitted, omitted, PyOpaqueColor,
};
use crate::{data_error, native_error};

fn number<'a, 'py, T: FromPyObject<'a, 'py>>(
    value: &'a Bound<'py, PyAny>,
    name: &str,
) -> PyResult<T> {
    crate::input::numeric_argument(value).map_err(|err| {
        if err.is_instance_of::<PyOverflowError>(value.py()) {
            data_error(format!("publication {name} out of range"))
        } else {
            err
        }
    })
}

fn parse_columns(value: &Bound<'_, PyAny>, preset: &str) -> PyResult<u8> {
    match crate::input::numeric_argument::<i64>(value) {
        Ok(raw) => u8::try_from(raw).map_err(|_| {
            data_error(format!(
                "{preset} publication preset column count out of range: {raw}"
            ))
        }),
        Err(err) if err.is_instance_of::<PyOverflowError>(value.py()) => Err(data_error(format!(
            "{preset} publication preset column count out of range"
        ))),
        Err(err) => Err(err),
    }
}

/// Target final-size publication specification, independent of Theme.
/// Whole-page sampling defaults to 450 DPI for Nature main figures and CHI,
/// 300 DPI for Science and custom widths. The CHI density is a library choice.
/// Changing it leaves effective embedded image resolution unchanged.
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

    /// Replace sampling or background settings. Omitted options are retained;
    /// setting both dpi and raster_width_px to None skips rasterization.
    #[pyo3(
        signature = (*, dpi=omitted(), raster_width_px=omitted(), transparent=omitted(), matte=omitted()),
        text_signature = "($self, *, dpi=..., raster_width_px=..., transparent=..., matte=...)"
    )]
    fn copy_with(
        &self,
        py: Python<'_>,
        dpi: Py<PyAny>,
        raster_width_px: Py<PyAny>,
        transparent: Py<PyAny>,
        matte: Py<PyAny>,
    ) -> PyResult<Self> {
        let dpi = &dpi.into_bound(py);
        let width = &raster_width_px.into_bound(py);
        let mut native = self.native;
        let has_dpi = !is_omitted(dpi) && !dpi.is_none();
        let has_width = !is_omitted(width) && !width.is_none();
        if has_dpi && has_width {
            return Err(data_error("dpi and raster_width_px are mutually exclusive"));
        }
        if has_dpi {
            native = native.dpi(number(dpi, "dpi")?).map_err(native_error)?;
        } else if has_width {
            native = native
                .raster_width_px(number(width, "raster_width_px")?)
                .map_err(native_error)?;
        } else if (dpi.is_none() && native.get_dpi().is_some())
            || (width.is_none() && native.get_raster_width_px().is_some())
        {
            native = native.without_sampling();
        }
        let transparent = &transparent.into_bound(py);
        if !is_omitted(transparent) {
            native = native.transparent(transparent.extract()?);
        }
        let matte = &matte.into_bound(py);
        if !is_omitted(matte) {
            native = native.matte(if matte.is_none() {
                None
            } else {
                Some(super::region::matte(matte)?)
            });
        }
        Ok(Self { native })
    }

    #[getter]
    fn dpi(&self) -> Option<f64> {
        self.native.get_dpi()
    }

    #[getter]
    fn raster_width_px(&self) -> Option<u32> {
        self.native.get_raster_width_px()
    }

    #[getter]
    fn transparent(&self) -> bool {
        self.native.get_transparent()
    }

    #[getter]
    fn matte(&self) -> Option<PyOpaqueColor> {
        self.native
            .get_matte()
            .map(|native| PyOpaqueColor { native })
    }

    #[getter]
    fn preset(&self) -> &'static str {
        self.native.preset().as_str()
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
        let target = match self.native.columns() {
            Some(cols) => format!("PublicationSpec.{}({cols})", self.preset()),
            None => format!("PublicationSpec.custom({:?})", self.width_mm()),
        };
        let sampling = if let Some(dpi) = self.dpi() {
            format!("dpi={dpi:?}")
        } else if let Some(width) = self.raster_width_px() {
            format!("raster_width_px={width}")
        } else {
            "dpi=None, raster_width_px=None".into()
        };
        let paper = if self.transparent() { "True" } else { "False" };
        let matte = self.native.get_matte().map_or_else(
            || "None".into(),
            |color| {
                format!(
                    "OpaqueColor({}, {}, {})",
                    color.red(),
                    color.green(),
                    color.blue()
                )
            },
        );
        format!("{target}.copy_with({sampling}, transparent={paper}, matte={matte})")
    }
}

/// A representative occurrence and CSS-pixel site from a local finding.
#[pyclass(
    name = "PublicationSite",
    module = "lichtung_plot.output",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
struct PyPublicationSite(native::PublicationSite);

#[pymethods]
impl PyPublicationSite {
    #[getter]
    fn panel(&self) -> Option<PyPanelPath> {
        self.0.panel.clone().map(|native| PyPanelPath { native })
    }

    #[getter]
    fn role(&self) -> Option<&'static str> {
        self.0.role.map(native::AccessibilityRole::as_str)
    }

    #[getter]
    fn layer(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.0
            .layer
            .map(|slot| layer_slot_object(py, slot))
            .transpose()
    }

    #[getter]
    fn placement(&self) -> Option<usize> {
        self.0.placement
    }

    #[getter]
    fn owner(&self) -> Option<usize> {
        self.0.owner
    }

    #[getter]
    fn item(&self) -> usize {
        self.0.item
    }

    #[getter]
    fn position_css_px(&self) -> (f64, f64) {
        self.0.position_css_px
    }
}

/// Source mapping scope of a static color-scale finding.
#[pyclass(
    name = "PublicationScaleScope",
    module = "lichtung_plot.output",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
struct PyPublicationScaleScope(native::PublicationScaleScope);

#[pymethods]
impl PyPublicationScaleScope {
    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.0.panel.clone(),
        }
    }

    #[getter]
    fn layer(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.0
            .layer
            .map(|slot| layer_slot_object(py, slot))
            .transpose()
    }

    #[getter]
    fn channel(&self) -> &'static str {
        self.0.channel.as_str()
    }

    #[getter]
    fn placement(&self) -> Option<usize> {
        self.0.placement
    }

    #[getter]
    fn owner(&self) -> Option<usize> {
        self.0.owner
    }
}
/// Occurrence and site counts for one local appearance check.
#[pyclass(
    name = "PublicationCoverage",
    module = "lichtung_plot.output",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
struct PyPublicationCoverage(native::PublicationCoverage);

#[pymethods]
impl PyPublicationCoverage {
    #[getter]
    fn measured(&self) -> usize {
        self.0.measured
    }

    #[getter]
    fn partial(&self) -> usize {
        self.0.partial
    }

    #[getter]
    fn unknown(&self) -> usize {
        self.0.unknown
    }

    #[getter]
    fn disabled(&self) -> usize {
        self.0.disabled
    }

    #[getter]
    fn invisible(&self) -> usize {
        self.0.invisible
    }

    #[getter]
    fn attempted_sites(&self) -> usize {
        self.0.attempted_sites
    }

    #[getter]
    fn measured_sites(&self) -> usize {
        self.0.measured_sites
    }

    #[getter]
    fn weak_sites(&self) -> usize {
        self.0.weak_sites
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

    #[getter]
    fn site(&self) -> Option<PyPublicationSite> {
        self.0.site().cloned().map(PyPublicationSite)
    }

    #[getter]
    fn scale_scope(&self) -> Option<PyPublicationScaleScope> {
        self.0.scale_scope().cloned().map(PyPublicationScaleScope)
    }

    #[getter]
    fn affected(&self) -> Option<usize> {
        self.0.affected()
    }

    #[getter]
    fn checked(&self) -> Option<usize> {
        self.0.checked()
    }

    #[getter]
    fn reason(&self) -> Option<&'static str> {
        self.0.reason()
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
    fn sample_width_px(&self) -> Option<u32> {
        self.0.sample_width_px()
    }

    #[getter]
    fn sample_height_px(&self) -> Option<u32> {
        self.0.sample_height_px()
    }

    #[getter]
    fn non_opaque_pixel_count(&self) -> Option<usize> {
        self.0.non_opaque_pixel_count()
    }

    #[getter]
    fn max_pixel_contrast(&self) -> Option<f64> {
        self.0.max_pixel_contrast()
    }

    /// Coverage for text_contrast, mark_contrast, mark_visibility, color_scale,
    /// color_separation or guide_match. Other check identifiers have no local coverage.
    fn local_coverage(&self, check: &str) -> Option<PyPublicationCoverage> {
        use native::PublicationCheck;
        let check = match check {
            "text_contrast" => PublicationCheck::TextContrast,
            "mark_contrast" => PublicationCheck::MarkContrast,
            "mark_visibility" => PublicationCheck::MarkVisibility,
            "color_scale" => PublicationCheck::ColorScale,
            "color_separation" => PublicationCheck::ColorSeparation,
            "guide_match" => PublicationCheck::GuideMatch,
            _ => return None,
        };
        self.0.local_coverage(check).map(PyPublicationCoverage)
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
        let sample = self
            .sample_width_px()
            .zip(self.sample_height_px())
            .map_or_else(|| "None".to_owned(), |(w, h)| format!("({w}, {h})"));
        format!(
            "PublicationReport(preset={:?}, final_size_mm=({:.2}, {:.2}), scale={:.4}, sample_size_px={sample}, findings={})",
            self.0.spec().preset().as_str(),
            self.0.spec().width_mm(),
            self.0.final_height_mm(),
            self.0.scale(),
            self.0.findings().len(),
        )
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPublicationSpec>()?;
    module.add_class::<PyPublicationReport>()?;
    module.add_class::<PyPublicationSite>()?;
    module.add_class::<PyPublicationCoverage>()?;
    module.add_class::<PyPublicationScaleScope>()?;
    module.add_class::<PyPublicationFinding>()
}
