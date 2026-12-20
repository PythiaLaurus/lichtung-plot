//! Frozen outputs publish through the renderer without retaining Python owners.

mod accessibility;
mod audit;
pub(crate) mod document;
pub(crate) mod page;
pub(crate) mod pixels;
pub(crate) mod region;

use crate::operation::{self, PyCancelToken};
use crate::values::{data::access::PyPanelPath, elements::PyPath2D, PyTextMetrics, PyTextTarget};
use lichtung_plot::{
    output::{Format, PngCompression, PngSizing},
    text::OutlineSpace,
    Output, TextTarget,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

pub(crate) fn png_sizing(
    dpi: Option<f64>,
    width: Option<u32>,
    height: Option<u32>,
    scale: Option<f64>,
) -> PyResult<Option<PngSizing>> {
    Ok(match (dpi, width, height, scale) {
        (None, None, None, None) => None,
        (Some(dpi), None, None, None) => Some(PngSizing::Dpi(dpi)),
        (None, Some(width), None, None) => Some(PngSizing::Width(width)),
        (None, None, Some(height), None) => Some(PngSizing::Height(height)),
        (None, None, None, Some(scale)) => Some(PngSizing::Scale(scale)),
        _ => {
            return Err(PyValueError::new_err(
                "dpi, width, height and scale are mutually exclusive",
            ))
        }
    })
}

pub(crate) fn parse_compression(compression: &str) -> PyResult<PngCompression> {
    Ok(match compression {
        "none" => PngCompression::None,
        "fast" => PngCompression::Fast,
        "balanced" => PngCompression::Balanced,
        "high" => PngCompression::High,
        _ => {
            return Err(PyValueError::new_err(
                "compression must be 'none', 'fast', 'balanced', or 'high'",
            ))
        }
    })
}

pub(crate) fn png_format(
    dpi: Option<f64>,
    width: Option<u32>,
    height: Option<u32>,
    scale: Option<f64>,
    compression: &str,
) -> PyResult<Format> {
    let mut format = Format::png().compression(parse_compression(compression)?);
    if let Some(sizing) = png_sizing(dpi, width, height, scale)? {
        format = format.sizing(sizing);
    }
    Ok(format)
}
#[pyclass(
    frozen,
    eq,
    name = "PhysicalSize",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
struct PyPhysicalSize {
    native: lichtung_plot::layout::PhysicalSize,
}

#[pymethods]
impl PyPhysicalSize {
    #[getter]
    fn width(&self) -> f64 {
        self.native.width()
    }

    #[getter]
    fn height(&self) -> f64 {
        self.native.height()
    }

    #[getter]
    fn unit(&self) -> &'static str {
        size_unit_name(self.native.unit())
    }
}

#[pyclass(name = "Output", module = "lichtung_plot", weakref)]
pub(crate) struct PyOutput {
    pub(crate) native: Output,
    pub(crate) roots: crate::callbacks::CallbackRoots,
    projection_cache: crate::callbacks::ProjectionRootCache,
}

impl PyOutput {
    pub(crate) fn with_roots(native: Output, roots: crate::callbacks::CallbackRoots) -> Self {
        Self {
            native,
            roots,
            projection_cache: crate::callbacks::ProjectionRootCache::default(),
        }
    }

    pub(crate) fn component_snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Output, crate::callbacks::CallbackRoots)> {
        Ok((
            self.native.clone(),
            crate::callbacks::clone_live_roots(py, &self.roots)?,
        ))
    }

    pub(crate) fn projection_roots<'a>(
        &self,
        py: Python<'_>,
        wanted: impl IntoIterator<Item = &'a lichtung_plot::coordinates::ProjectionTransformId>,
    ) -> PyResult<crate::callbacks::CallbackRoots> {
        self.projection_cache.retain(py, &self.roots, wanted)
    }
}

#[pymethods]
impl PyOutput {
    fn accessibility(&self) -> accessibility::AccessibilityReport {
        accessibility::AccessibilityReport(self.native.accessibility().clone())
    }

    /// Read this frozen page without repeating layout, shaping or formatting.
    fn publication_page(&self, py: Python<'_>) -> PyResult<page::PyPublicationPage> {
        let output = self.native.clone();
        let page = py
            .detach(|| output.publication_page())
            .map_err(crate::native_error)?;
        Ok(page::PyPublicationPage::from_native(&page))
    }

    /// Audit this frozen output at the target publication width without re-rendering.
    #[pyo3(signature = (spec, *, cancel = None))]
    fn publication_report(
        &self,
        py: Python<'_>,
        spec: &audit::PyPublicationSpec,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<audit::PyPublicationReport> {
        let output = self.native.clone();
        let native_spec = spec.native;
        let options = operation::options(cancel);
        let report = py
            .detach(|| output.publication_report_with_operation(native_spec, &options))
            .map_err(crate::native_error)?;
        Ok(audit::PyPublicationReport(report))
    }

    /// Save a single PGF picture.
    #[pyo3(signature=(path, **kwargs))]
    fn pgf(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "pgf");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    /// Save a PGF picture and its resources in one ZIP.
    #[pyo3(signature=(path, **kwargs))]
    fn pgf_bundle(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "pgf_bundle");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn ps(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "ps");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn eps(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "eps");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    /// Save this frozen figure as an offline, script-free HTML page.
    #[pyo3(signature=(path, **kwargs))]
    fn html(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "html");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn avif(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "avif");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn pdf(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "pdf");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn gif(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "gif");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn jpeg(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "jpeg");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn webp(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "webp");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn tiff(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "tiff");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, format, **kwargs))]
    fn save_with(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        format: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        crate::owner::publication::save_with(slf.as_any(), path, format, kwargs)
    }

    /// Return the static image selected by the notebook's MIME filters.
    #[pyo3(signature=(include=None,exclude=None))]
    fn _repr_mimebundle_<'py>(
        slf: &Bound<'py, Self>,
        include: Option<&Bound<'py, PyAny>>,
        exclude: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        slf.py()
            .import("lichtung_plot._display")?
            .call_method1("mime_bundle", (slf, include, exclude))
    }

    #[pyo3(signature=(format, **kwargs))]
    fn encode<'py>(
        slf: &Bound<'py, Self>,
        format: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<Bound<'py, pyo3::types::PyBytes>> {
        crate::owner::publication::encode(slf.as_any(), format, kwargs)
    }

    #[pyo3(signature=(writer, format, **kwargs))]
    fn write_to(
        slf: &Bound<'_, Self>,
        writer: &Bound<'_, PyAny>,
        format: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        crate::owner::publication::write_to(slf.as_any(), writer, format, kwargs)
    }

    #[pyo3(signature=(device,*,cancel=None))]
    fn draw_to(
        slf: &Bound<'_, Self>,
        device: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, crate::operation::PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        crate::owner::publication::draw_to(slf.as_any(), device, cancel)
    }

    #[pyo3(signature=(mode, *, severity=crate::values::omitted(), **kwargs), text_signature="($self, mode, *, severity=..., **kwargs)")]
    fn simulate_cvd(
        &self,
        mode: &Bound<'_, PyAny>,
        severity: Py<PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<pixels::PyPixelBuffer> {
        let spec = crate::values::cvd::parse(mode, severity)?;
        crate::owner::publication::simulate_cvd(mode.py(), self, spec, kwargs)
    }

    #[pyo3(signature=(**kwargs))]
    fn pixels(
        slf: &Bound<'_, Self>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<crate::output::pixels::PyPixelBuffer> {
        crate::owner::publication::pixels(slf.as_any(), kwargs)
    }

    #[pyo3(signature=(dst, **kwargs))]
    fn pixels_into(
        slf: &Bound<'_, Self>,
        dst: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<()> {
        crate::owner::publication::pixels_into(slf.as_any(), dst, kwargs)
    }
    #[pyo3(signature=(asset, **kwargs))]
    fn compose(
        slf: &Bound<'_, Self>,
        asset: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<Py<crate::owner::composition::PyComposite>> {
        crate::owner::composition::compose_receiver(slf.as_any(), asset, kwargs)
    }
    #[getter]
    fn width(&self) -> f64 {
        self.native.width()
    }

    fn image_font_substitutions(&self) -> Vec<crate::values::composition::PyImageFontSubstitution> {
        self.native
            .image_font_substitutions()
            .into_iter()
            .map(|native| crate::values::composition::PyImageFontSubstitution { native })
            .collect()
    }

    #[getter]
    fn height(&self) -> f64 {
        self.native.height()
    }

    #[getter]
    fn physical_size(&self) -> Option<PyPhysicalSize> {
        self.native
            .physical_size()
            .map(|native| PyPhysicalSize { native })
    }

    fn copy(&self, py: Python<'_>) -> PyResult<Self> {
        let roots = crate::callbacks::clone_roots(py, &self.roots)?;
        Ok(Self::with_roots(self.native.clone(), roots))
    }

    /// Read a layout text slot or text element, optionally in one exact panel.
    #[pyo3(signature = (target, *, panel = None))]
    fn text_metrics(
        &self,
        #[pyo3(from_py_with = PyTextTarget::extract_native)] target: TextTarget,
        panel: Option<&PyPanelPath>,
    ) -> PyResult<PyTextMetrics> {
        let native = match panel {
            Some(path) => self.native.text_metrics_in(&path.native, target),
            None => self.native.text_metrics(target),
        }
        .map_err(crate::native_error)?;
        Ok(PyTextMetrics { native })
    }

    /// Extract a reusable Path2D from the same frozen target and panel as text_metrics().
    /// Page coordinates are CSS pixels from the output's top left. Local coordinates
    /// start at the first placed baseline and retain the actual geometry and clipping.
    #[pyo3(signature = (target, *, panel=None, space="page", cancel=None))]
    fn text_outline(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = PyTextTarget::extract_native)] target: TextTarget,
        panel: Option<&PyPanelPath>,
        space: &str,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyPath2D> {
        let space = match space {
            "page" => OutlineSpace::Page,
            "local" => OutlineSpace::Local,
            _ => return Err(PyValueError::new_err("space must be 'page' or 'local'")),
        };
        let py = slf.py();
        let Self {
            native: output,
            roots,
            ..
        } = slf.try_borrow()?.copy(py)?;
        let native = crate::callbacks::with_operation(
            py,
            roots,
            None,
            operation::options(cancel),
            move |options| match panel {
                Some(path) => {
                    output.text_outline_in_with_operation(&path.native, target, space, options)
                }
                None => output.text_outline_with_operation(target, space, options),
            },
        )?;
        Ok(PyPath2D { native })
    }

    fn layout_report(&self) -> PyResult<crate::values::layout_report::PyLayoutReport> {
        Ok(crate::values::layout_report::PyLayoutReport {
            native: self
                .native
                .layout_report()
                .map_err(crate::native_error)?
                .clone(),
        })
    }

    #[pyo3(signature = (reference, *, panel = None))]
    fn drawn_element(
        &self,
        reference: &crate::values::data::access::PyElementRef,
        panel: Option<&PyPanelPath>,
    ) -> PyResult<crate::values::object_model::PyDrawnElement> {
        let piece = match panel {
            Some(p) => self.native.drawn_element_in(&p.native, &reference.native),
            None => self.native.drawn_element(&reference.native),
        }
        .map_err(crate::native_error)?;
        Ok(crate::values::object_model::PyDrawnElement { native: piece })
    }

    fn select_drawn(
        &self,
        selector: &crate::values::object_model::PyDrawnSelector,
    ) -> PyResult<crate::values::object_model::PyDrawnElement> {
        let piece = self
            .native
            .select_drawn(&selector.native)
            .map_err(crate::native_error)?;
        Ok(crate::values::object_model::PyDrawnElement { native: piece })
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = if let Ok(mut inner) = slf.try_borrow_mut() {
            inner.projection_cache.clear();
            Some(std::mem::take(&mut inner.roots))
        } else {
            None
        };
        drop(dropped);
    }

    #[pyo3(signature=(path, **kwargs))]
    fn svg(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "svg");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn svgz(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "svgz");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature = (path, *, dpi = None, width = None, height = None, scale = None, compression = "balanced", region = None, pad = None, transparent = false, matte = None, cancel = None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "explicit device and operation keywords are public"
    )]
    fn png(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] dpi: Option<f64>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: Option<u32>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: Option<u32>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] scale: Option<f64>,
        compression: &str,
        region: Option<&Bound<'_, PyAny>>,
        pad: Option<&Bound<'_, PyAny>>,
        transparent: bool,
        matte: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Self> {
        crate::owner::publication::save_format(
            slf.as_any(),
            path,
            crate::output::region::format_frame(
                png_format(dpi, width, height, scale, compression)?,
                region,
                pad,
                transparent,
                matte,
            )?,
            operation::options(cancel),
        )
    }

    #[pyo3(signature = (path, *, region = None, pad = None, transparent = false, matte = None, cancel = None))]
    fn png_preview(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        region: Option<&Bound<'_, PyAny>>,
        pad: Option<&Bound<'_, PyAny>>,
        transparent: bool,
        matte: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Self> {
        crate::owner::publication::save_format(
            slf.as_any(),
            path,
            crate::output::region::format_frame(
                Format::png().sizing(PngSizing::Source),
                region,
                pad,
                transparent,
                matte,
            )?,
            operation::options(cancel),
        )
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<document::PyDocumentMetadata>()?;
    module.add_class::<PyPhysicalSize>()?;
    module.add_class::<PyOutput>()?;
    accessibility::register(module)?;
    audit::register(module)?;
    page::register(module)?;
    module.add_class::<region::PyExportRegion>()?;
    pixels::register(module)
}

pub(crate) fn size_unit_name(unit: lichtung_plot::layout::SizeUnit) -> &'static str {
    use lichtung_plot::layout::SizeUnit;
    match unit {
        SizeUnit::Inch => "in",
        SizeUnit::Centimeter => "cm",
        SizeUnit::Millimeter => "mm",
        SizeUnit::Point => "pt",
    }
}
