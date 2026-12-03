//! Frozen outputs publish through the renderer without retaining Python owners.

use std::path::{Path, PathBuf};

use lichtung_plot::{
    output::{PngCompression, PngOptions, PngSizing},
    Output,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

#[derive(Clone, Copy)]
pub(crate) enum Terminal {
    Svg { preserve_text: bool },
    Png(PngOptions),
}

impl Terminal {
    pub(crate) fn png(
        dpi: Option<f32>,
        width: Option<u32>,
        height: Option<u32>,
        scale: Option<f32>,
        compression: &str,
    ) -> PyResult<Self> {
        let sizing = match (dpi, width, height, scale) {
            (None, None, None, None) => PngOptions::default().sizing,
            (Some(dpi), None, None, None) => PngSizing::Dpi(dpi),
            (None, Some(width), None, None) => PngSizing::Width(width),
            (None, None, Some(height), None) => PngSizing::Height(height),
            (None, None, None, Some(scale)) => PngSizing::Scale(scale),
            _ => {
                return Err(PyValueError::new_err(
                    "PNG dpi, width, height and scale are mutually exclusive",
                ))
            }
        };
        let compression = match compression {
            "none" => PngCompression::None,
            "fast" => PngCompression::Fast,
            "balanced" => PngCompression::Balanced,
            "high" => PngCompression::High,
            _ => {
                return Err(PyValueError::new_err(
                    "compression must be 'none', 'fast', 'balanced', or 'high'",
                ))
            }
        };
        Ok(Self::Png(PngOptions {
            sizing,
            compression,
        }))
    }

    pub(crate) fn preview() -> Self {
        Self::Png(PngOptions {
            sizing: PngSizing::Source,
            compression: PngCompression::Balanced,
        })
    }

    pub(crate) fn output(self, output: &Output, path: &Path) -> lichtung_plot::Result<Output> {
        match self {
            Self::Svg {
                preserve_text: false,
            } => output.svg(path),
            Self::Svg {
                preserve_text: true,
            } => output.svg_preserve_text(path),
            Self::Png(options) => output.png_with_options(path, options),
        }
    }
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
        use lichtung_plot::layout::SizeUnit;
        match self.native.unit() {
            SizeUnit::Inch => "in",
            SizeUnit::Centimeter => "cm",
            SizeUnit::Millimeter => "mm",
            SizeUnit::Point => "pt",
        }
    }
}

#[pyclass(frozen, name = "Output", module = "lichtung_plot")]
pub(crate) struct PyOutput {
    native: Output,
}

impl PyOutput {
    pub(crate) fn new(native: Output) -> Self {
        Self { native }
    }

    fn publish(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        terminal: Terminal,
    ) -> PyResult<Self> {
        // fspath and all other Python conversion precede the native snapshot.
        let path = path.extract::<PathBuf>()?;
        let native = slf.get().native.clone();
        slf.py()
            .detach(move || terminal.output(&native, &path))
            .map(Self::new)
            .map_err(crate::native_error)
    }
}

#[pymethods]
impl PyOutput {
    #[getter]
    fn width(&self) -> f64 {
        self.native.width()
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

    fn copy(&self) -> Self {
        Self::new(self.native.clone())
    }

    #[pyo3(signature = (path, *, preserve_text = false))]
    fn svg(slf: &Bound<'_, Self>, path: &Bound<'_, PyAny>, preserve_text: bool) -> PyResult<Self> {
        Self::publish(slf, path, Terminal::Svg { preserve_text })
    }

    #[pyo3(signature = (path, *, dpi = None, width = None, height = None, scale = None, compression = "balanced"))]
    fn png(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        dpi: Option<f32>,
        width: Option<u32>,
        height: Option<u32>,
        scale: Option<f32>,
        compression: &str,
    ) -> PyResult<Self> {
        Self::publish(
            slf,
            path,
            Terminal::png(dpi, width, height, scale, compression)?,
        )
    }

    fn png_preview(slf: &Bound<'_, Self>, path: &Bound<'_, PyAny>) -> PyResult<Self> {
        Self::publish(slf, path, Terminal::preview())
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPhysicalSize>()?;
    module.add_class::<PyOutput>()
}
