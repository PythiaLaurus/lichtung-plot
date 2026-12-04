//! Frozen outputs publish through the renderer without retaining Python owners.

use std::path::{Path, PathBuf};

use crate::operation::{self, PyCancelToken};
use lichtung_plot::{
    operation::OperationOptions,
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
        dpi: Option<f64>,
        width: Option<u32>,
        height: Option<u32>,
        scale: Option<f64>,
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

    pub(crate) fn output(
        self,
        target: &Output,
        path: &Path,
        operation: &OperationOptions,
    ) -> lichtung_plot::Result<Output> {
        match self {
            Self::Svg {
                preserve_text: false,
            } => target.svg_with_operation(path, operation),
            Self::Svg {
                preserve_text: true,
            } => target.svg_preserve_text_with_operation(path, operation),
            Self::Png(options) => target.png_with_options_with_operation(path, options, operation),
        }
    }

    pub(crate) fn plot<K: lichtung_plot::kind::Marker>(
        self,
        target: &lichtung_plot::Plot<K>,
        path: &Path,
        operation: &OperationOptions,
    ) -> lichtung_plot::Result<Output> {
        match self {
            Self::Svg {
                preserve_text: false,
            } => target.svg_with_operation(path, operation),
            Self::Svg {
                preserve_text: true,
            } => target.svg_preserve_text_with_operation(path, operation),
            Self::Png(options) => target.png_with_options_with_operation(path, options, operation),
        }
    }

    pub(crate) fn canvas(
        self,
        target: &lichtung_plot::Canvas,
        path: &Path,
        operation: &OperationOptions,
    ) -> lichtung_plot::Result<Output> {
        match self {
            Self::Svg {
                preserve_text: false,
            } => target.svg_with_operation(path, operation),
            Self::Svg {
                preserve_text: true,
            } => target.svg_preserve_text_with_operation(path, operation),
            Self::Png(options) => target.png_with_options_with_operation(path, options, operation),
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
        options: OperationOptions,
    ) -> PyResult<Self> {
        // fspath and all other Python conversion precede the native snapshot.
        let path = path.extract::<PathBuf>()?;
        let native = slf.get().native.clone();
        crate::callbacks::with_operation(slf.py(), Vec::new(), None, options, move |operation| {
            terminal.output(&native, &path, operation)
        })
        .map(Self::new)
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

    #[pyo3(signature = (path, *, preserve_text = false, cancel = None, memory_limit_bytes = None, work_limit = None))]
    fn svg(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        preserve_text: bool,
        cancel: Option<PyRef<'_, PyCancelToken>>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] memory_limit_bytes: Option<u64>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] work_limit: Option<u64>,
    ) -> PyResult<Self> {
        Self::publish(
            slf,
            path,
            Terminal::Svg { preserve_text },
            operation::options(cancel, memory_limit_bytes, work_limit),
        )
    }

    #[pyo3(signature = (path, *, dpi = None, width = None, height = None, scale = None, compression = "balanced", cancel = None, memory_limit_bytes = None, work_limit = None))]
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
        cancel: Option<PyRef<'_, PyCancelToken>>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] memory_limit_bytes: Option<u64>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] work_limit: Option<u64>,
    ) -> PyResult<Self> {
        Self::publish(
            slf,
            path,
            Terminal::png(dpi, width, height, scale, compression)?,
            operation::options(cancel, memory_limit_bytes, work_limit),
        )
    }

    #[pyo3(signature = (path, *, cancel = None, memory_limit_bytes = None, work_limit = None))]
    fn png_preview(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] memory_limit_bytes: Option<u64>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] work_limit: Option<u64>,
    ) -> PyResult<Self> {
        Self::publish(
            slf,
            path,
            Terminal::preview(),
            operation::options(cancel, memory_limit_bytes, work_limit),
        )
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPhysicalSize>()?;
    module.add_class::<PyOutput>()
}
