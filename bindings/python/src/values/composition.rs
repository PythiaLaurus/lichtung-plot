//! Native immutable assets and object placement values.

use crate::operation::{self, PyCancelToken};
use lichtung_plot::{
    composition::{ImageAsset, ObjectPosition, PanelImage},
    layout::PositionComponent,
    operation::OperationOptions,
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBytes, PyString, PyTuple},
};
use std::path::PathBuf;

#[pyclass(
    frozen,
    name = "ImageAsset",
    module = "lichtung_plot.composition",
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyImageAsset {
    pub(crate) native: ImageAsset,
}

#[pyclass(
    frozen,
    eq,
    name = "ImageFontSubstitution",
    module = "lichtung_plot.composition",
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyImageFontSubstitution {
    pub(crate) native: lichtung_plot::composition::ImageFontSubstitution,
}

#[pymethods]
impl PyImageFontSubstitution {
    #[getter]
    fn requested(&self) -> &str {
        &self.native.requested
    }
    #[getter]
    fn selected(&self) -> &str {
        &self.native.selected
    }
    #[getter]
    fn scalar(&self) -> Option<char> {
        self.native.scalar
    }
}

#[pymethods]
impl PyImageAsset {
    #[staticmethod]
    #[pyo3(signature=(pixels,*,cancel=None))]
    fn from_pixels(
        pixels: &Bound<'_, crate::output::pixels::PyPixelBuffer>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Self> {
        let native = pixels.get().native.clone();
        crate::callbacks::with_operation(
            pixels.py(),
            Vec::new(),
            None,
            operation::options(cancel),
            move |operation| ImageAsset::from_pixels_with_operation(&native, operation),
        )
        .map(|native| Self { native })
    }
    #[pyo3(signature=(asset, **kwargs))]
    fn compose(
        slf: &Bound<'_, Self>,
        asset: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<Py<crate::owner::composition::PyComposite>> {
        crate::owner::composition::compose_receiver(slf.as_any(), asset, kwargs)
    }
    #[staticmethod]
    #[pyo3(signature = (path, *, cancel=None))]
    fn from_path(
        path: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Self> {
        let native_path = path.extract::<PathBuf>()?;
        crate::callbacks::with_operation(
            path.py(),
            Vec::new(),
            None,
            operation::options(cancel),
            move |operation| ImageAsset::from_path_with_operation(native_path, operation),
        )
        .map(|native| Self { native })
    }

    #[staticmethod]
    #[pyo3(signature = (bytes, *, cancel=None))]
    fn from_svg_bytes(
        bytes: &Bound<'_, PyBytes>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Self> {
        let data = bytes.as_bytes();
        crate::callbacks::with_operation(
            bytes.py(),
            Vec::new(),
            None,
            operation::options(cancel),
            |operation| ImageAsset::from_svg_bytes_with_operation(data, operation),
        )
        .map(|native| Self { native })
    }

    #[staticmethod]
    #[pyo3(signature = (bytes, *, cancel=None))]
    fn from_png_bytes(
        bytes: &Bound<'_, PyBytes>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Self> {
        let data = bytes.as_bytes();
        crate::callbacks::with_operation(
            bytes.py(),
            Vec::new(),
            None,
            operation::options(cancel),
            |operation| ImageAsset::from_png_bytes_with_operation(data, operation),
        )
        .map(|native| Self { native })
    }

    #[getter]
    fn width(&self) -> Option<f64> {
        self.native.width()
    }
    #[getter]
    fn height(&self) -> Option<f64> {
        self.native.height()
    }
    #[getter]
    fn aspect_ratio(&self) -> Option<f64> {
        self.native.aspect_ratio()
    }
}

#[pyclass(
    frozen,
    eq,
    name = "PositionComponent",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyPositionComponent {
    pub(crate) native: PositionComponent,
}

#[pymethods]
impl PyPositionComponent {
    #[new]
    #[pyo3(signature=(fraction, offset=0.0))]
    fn new(
        #[pyo3(from_py_with=crate::input::numeric_argument)] fraction: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] offset: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: PositionComponent::new(fraction, offset).map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn fraction(#[pyo3(from_py_with=crate::input::numeric_argument)] value: f64) -> PyResult<Self> {
        Ok(Self {
            native: PositionComponent::fraction(value).map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn percent(#[pyo3(from_py_with=crate::input::numeric_argument)] value: f64) -> PyResult<Self> {
        Ok(Self {
            native: PositionComponent::percent(value).map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn px(#[pyo3(from_py_with=crate::input::numeric_argument)] value: f64) -> PyResult<Self> {
        Ok(Self {
            native: PositionComponent::px(value).map_err(crate::native_error)?,
        })
    }

    fn get_fraction(&self) -> f64 {
        self.native.get_fraction()
    }

    fn get_offset(&self) -> f64 {
        self.native.get_offset()
    }
}

#[pyclass(
    frozen,
    eq,
    name = "ObjectPosition",
    module = "lichtung_plot.composition",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
struct PyObjectPosition {
    native: ObjectPosition,
}

#[pymethods]
impl PyObjectPosition {
    #[new]
    fn new(x: &PyPositionComponent, y: &PyPositionComponent) -> Self {
        Self {
            native: ObjectPosition::new(x.native, y.native),
        }
    }
    #[staticmethod]
    fn center() -> Self {
        Self {
            native: ObjectPosition::center(),
        }
    }
    #[staticmethod]
    fn bottom() -> Self {
        Self {
            native: ObjectPosition::bottom(),
        }
    }
}

fn component(value: &Bound<'_, PyAny>) -> PyResult<PositionComponent> {
    if let Ok(value) = value.extract::<PyRef<'_, PyPositionComponent>>() {
        return Ok(value.native);
    }
    PositionComponent::px(crate::input::numeric_argument(value)?).map_err(crate::native_error)
}

pub(crate) fn position(value: &Bound<'_, PyAny>) -> PyResult<ObjectPosition> {
    if let Ok(position) = value.extract::<PyRef<'_, PyObjectPosition>>() {
        return Ok(position.native);
    }
    if let Ok(value) = value.cast::<PyString>() {
        return value.to_str()?.parse().map_err(crate::native_error);
    }
    let tuple = value.cast::<PyTuple>()?;
    if tuple.len() != 2 {
        return Err(PyTypeError::new_err(
            "object position requires two components",
        ));
    }
    Ok(ObjectPosition::new(
        component(&tuple.get_item(0)?)?,
        component(&tuple.get_item(1)?)?,
    ))
}

pub(crate) fn panel_image(
    source: &Bound<'_, PyAny>,
    width: Option<f64>,
    height: Option<f64>,
    fit: &str,
    position_value: &Bound<'_, PyAny>,
    rendering: &str,
) -> PyResult<PanelImage> {
    let image = if let Ok(asset) = source.extract::<PyRef<'_, PyImageAsset>>() {
        PanelImage::new(&asset.native)
    } else if let Ok(output) = source.extract::<PyRef<'_, crate::output::PyOutput>>() {
        PanelImage::new(&output.native)
    } else if let Ok(composite) =
        source.extract::<PyRef<'_, crate::owner::composition::PyComposite>>()
    {
        PanelImage::new(&composite.native)
    } else {
        if source.cast::<PyBytes>().is_ok() {
            return Err(PyTypeError::new_err(
                "encoded image bytes require ImageAsset.from_png_bytes or from_svg_bytes",
            ));
        }
        let path = source.extract::<PathBuf>()?;
        let asset = crate::callbacks::with_operation(
            source.py(),
            Vec::new(),
            None,
            OperationOptions::default(),
            move |operation| ImageAsset::from_path_with_operation(path, operation),
        )?;
        PanelImage::new(asset)
    };
    let image = match (width, height) {
        (Some(width), Some(height)) => image.size(width, height),
        (Some(width), None) => image.width(width),
        (None, Some(height)) => image.height(height),
        (None, None) => image,
    };
    Ok(image
        .fit(fit.parse().map_err(crate::native_error)?)
        .position(position(position_value)?)
        .image_rendering(rendering.parse().map_err(crate::native_error)?))
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyImageAsset>()?;
    m.add_class::<PyPositionComponent>()?;
    m.add_class::<PyImageFontSubstitution>()?;
    m.add_class::<PyObjectPosition>()
}
