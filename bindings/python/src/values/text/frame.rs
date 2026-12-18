//! Optional measured text-block backgrounds and their tri-state paint edits.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use super::{core, is_omitted, omitted};
use crate::input::numeric_argument;
use crate::native_error;
use crate::values::{
    elements::{extract_fill_override, extract_stroke_override},
    object_model::{paint_override_to_py, stroke_override_to_py},
    theme::parse_insets,
    PyInsets,
};

fn shape(value: &str) -> PyResult<core::text::TextFrameShape> {
    match value {
        "square" => Ok(core::text::TextFrameShape::Square),
        "round" => Ok(core::text::TextFrameShape::Round),
        "pill" => Ok(core::text::TextFrameShape::Pill),
        other => Err(PyValueError::new_err(format!(
            "text frame shape must be 'square', 'round', or 'pill'; got {other:?}"
        ))),
    }
}

fn shape_name(value: core::text::TextFrameShape) -> &'static str {
    match value {
        core::text::TextFrameShape::Square => "square",
        core::text::TextFrameShape::Round => "round",
        core::text::TextFrameShape::Pill => "pill",
    }
}

fn assemble(
    shape: core::text::TextFrameShape,
    radius_px: Option<f64>,
    padding: Option<core::layout::Insets>,
    fill: core::style::StyleOverride<core::style::Paint>,
    stroke: core::style::StyleOverride<core::style::Stroke>,
) -> PyResult<core::text::TextFrame> {
    if shape != core::text::TextFrameShape::Round && radius_px.is_some() {
        return Err(PyValueError::new_err(
            "radius_px is only valid for round text frames",
        ));
    }
    let mut native = match shape {
        core::text::TextFrameShape::Square => core::text::TextFrame::square(),
        core::text::TextFrameShape::Round => {
            let radius = radius_px.ok_or_else(|| {
                PyValueError::new_err("round text frames require a nonnegative radius_px")
            })?;
            core::text::TextFrame::round(radius).map_err(native_error)?
        }
        core::text::TextFrameShape::Pill => core::text::TextFrame::pill(),
    };
    if let Some(padding) = padding {
        native = native.padding(padding);
    }
    native = native.fill(fill).stroke(stroke);
    Ok(native)
}

#[pyclass(
    name = "TextFrame",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyTextFrame {
    pub(crate) native: core::text::TextFrame,
}

#[pymethods]
impl PyTextFrame {
    #[new]
    #[pyo3(signature = (*, shape = "square", radius_px = None, padding = None, fill = None, stroke = None))]
    fn new(
        shape: &str,
        #[pyo3(from_py_with = numeric_argument)] radius_px: Option<f64>,
        padding: Option<&Bound<'_, PyAny>>,
        fill: Option<&Bound<'_, PyAny>>,
        stroke: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let fill = fill
            .map(extract_fill_override)
            .transpose()?
            .unwrap_or_default();
        let stroke = stroke
            .map(extract_stroke_override)
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            native: assemble(
                self::shape(shape)?,
                radius_px,
                padding.map(parse_insets).transpose()?,
                fill,
                stroke,
            )?,
        })
    }

    #[getter]
    fn shape(&self) -> &'static str {
        shape_name(self.native.get_shape())
    }

    #[getter]
    fn radius_px(&self) -> Option<f64> {
        self.native.get_radius_px()
    }

    #[getter]
    fn padding(&self) -> Option<PyInsets> {
        self.native
            .get_padding()
            .cloned()
            .map(|native| PyInsets { native })
    }

    #[getter]
    fn fill(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        paint_override_to_py(py, self.native.get_fill().clone())
    }

    #[getter]
    fn stroke(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        stroke_override_to_py(py, self.native.get_stroke().clone())
    }

    #[pyo3(signature = (*, shape = omitted(), radius_px = omitted(), padding = omitted(), fill = omitted(), stroke = omitted()),
        text_signature = "($self, *, shape=..., radius_px=..., padding=..., fill=..., stroke=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        shape: Py<PyAny>,
        radius_px: Py<PyAny>,
        padding: Py<PyAny>,
        fill: Py<PyAny>,
        stroke: Py<PyAny>,
    ) -> PyResult<Self> {
        let shape = &shape.into_bound(py);
        let radius_px = &radius_px.into_bound(py);
        let padding = &padding.into_bound(py);
        let fill = &fill.into_bound(py);
        let stroke = &stroke.into_bound(py);
        let shape = if is_omitted(shape) {
            self.native.get_shape()
        } else {
            self::shape(shape.extract::<&str>()?)?
        };
        let (radius, supplied) = if is_omitted(radius_px) {
            (None, false)
        } else {
            (numeric_argument::<Option<f64>>(radius_px)?, true)
        };
        let radius_px = if shape == core::text::TextFrameShape::Round {
            match (radius, supplied) {
                (Some(radius), _) => Some(radius),
                (None, false) if self.native.get_shape() == core::text::TextFrameShape::Round => {
                    self.native.get_radius_px()
                }
                _ => {
                    return Err(PyValueError::new_err(
                        "round text frames require a nonnegative radius_px",
                    ))
                }
            }
        } else {
            if supplied && radius.is_some() {
                return Err(PyValueError::new_err(
                    "radius_px is only valid for round text frames",
                ));
            }
            None
        };
        let padding = if is_omitted(padding) {
            self.native.get_padding().cloned()
        } else if padding.is_none() {
            None
        } else {
            Some(parse_insets(padding)?)
        };
        let fill = if is_omitted(fill) {
            self.native.get_fill().clone()
        } else {
            extract_fill_override(fill)?
        };
        let stroke = if is_omitted(stroke) {
            self.native.get_stroke().clone()
        } else {
            extract_stroke_override(stroke)?
        };
        Ok(Self {
            native: assemble(shape, radius_px, padding, fill, stroke)?,
        })
    }
}
