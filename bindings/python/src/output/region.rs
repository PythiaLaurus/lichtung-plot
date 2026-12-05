//! Native region values and the common publication-only framing keywords.

use lichtung_plot::{
    layout::{Insets, Length},
    output::{ExportRegion, Format, RegionTarget},
    style::OpaqueColor,
};
use pyo3::{exceptions::PyTypeError, prelude::*};

use crate::{
    native_error,
    output::png_sizing,
    values::{
        layout_report::{PyPaintBatchRef, PyRect, PyRectRef},
        PyColor, PyInsets, PyOpaqueColor,
    },
};

fn target(value: &Bound<'_, PyAny>) -> PyResult<RegionTarget> {
    if let Ok(rect) = value.cast::<PyRect>() {
        Ok(rect.get().native.into())
    } else if let Ok(reference) = value.cast::<PyRectRef>() {
        Ok(reference.get().native.clone().into())
    } else {
        Err(PyTypeError::new_err(
            "publication region requires Rect or RectRef",
        ))
    }
}

fn apply_pad(region: ExportRegion, value: &Bound<'_, PyAny>) -> PyResult<ExportRegion> {
    if value
        .extract::<String>()
        .is_ok_and(|value| value == "layout")
    {
        return Ok(region.pad_layout());
    }
    let insets = if let Ok(value) = value.cast::<PyInsets>() {
        value.get().native.clone()
    } else {
        Insets::all(
            Length::px(crate::input::numeric_argument::<f64>(value)?).map_err(native_error)?,
        )
    };
    Ok(region.pad(insets))
}

pub(crate) fn region(
    value: Option<&Bound<'_, PyAny>>,
    padding: Option<&Bound<'_, PyAny>>,
) -> PyResult<ExportRegion> {
    let mut region = match value.filter(|value| !value.is_none()) {
        None => ExportRegion::full(),
        Some(value)
            if value
                .extract::<String>()
                .is_ok_and(|value| value == "tight") =>
        {
            ExportRegion::tight()
        }
        Some(value) => match value.cast::<PyExportRegion>() {
            Ok(value) => value.get().native.clone(),
            Err(_) => ExportRegion::rect(target(value)?),
        },
    };
    if let Some(padding) = padding.filter(|value| !value.is_none()) {
        if region.has_padding() {
            return Err(crate::data_error("publication padding was specified twice"));
        }
        region = apply_pad(region, padding)?;
    }
    Ok(region)
}

pub(crate) fn matte(value: &Bound<'_, PyAny>) -> PyResult<OpaqueColor> {
    if let Ok(color) = value.cast::<PyOpaqueColor>() {
        return Ok(color.get().native);
    }
    let color = value.cast::<PyColor>()?.get().native;
    if color.get_alpha() < 1. {
        return Err(crate::data_error("matte requires an opaque color"));
    }
    Ok(OpaqueColor::rgb(color.red(), color.green(), color.blue()))
}

pub(crate) fn format_frame(
    format: Format,
    region_value: Option<&Bound<'_, PyAny>>,
    padding: Option<&Bound<'_, PyAny>>,
    transparent: bool,
    background: Option<&Bound<'_, PyAny>>,
) -> PyResult<Format> {
    let mut format = format
        .region(region(region_value, padding)?)
        .transparent(transparent);
    if let Some(background) = background.filter(|value| !value.is_none()) {
        format = format.matte(matte(background)?);
    }
    Ok(format)
}

#[pyclass(
    frozen,
    name = "ExportRegion",
    module = "lichtung_plot.output",
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyExportRegion {
    native: ExportRegion,
}

#[pymethods]
impl PyExportRegion {
    #[staticmethod]
    fn full() -> Self {
        Self {
            native: ExportRegion::full(),
        }
    }

    #[staticmethod]
    fn rect(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: ExportRegion::rect(target(value)?),
        })
    }

    #[staticmethod]
    fn tight() -> Self {
        Self {
            native: ExportRegion::tight(),
        }
    }

    fn pad(&self, value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: apply_pad(self.native.clone(), value)?,
        })
    }

    fn include(&self, reference: &Bound<'_, PyRectRef>) -> Self {
        Self {
            native: self.native.clone().include(reference.get().native.clone()),
        }
    }

    fn exclude(&self, reference: &Bound<'_, PyPaintBatchRef>) -> Self {
        Self {
            native: self.native.clone().exclude(reference.get().native.clone()),
        }
    }

    fn within(&self, value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.clone().within(target(value)?),
        })
    }

    #[pyo3(signature=(*,dpi=None,width=None,height=None,scale=None))]
    fn pixel_coverage(
        &self,
        #[pyo3(from_py_with=crate::input::numeric_argument)] dpi: Option<f64>,
        #[pyo3(from_py_with=crate::input::numeric_argument)] width: Option<u32>,
        #[pyo3(from_py_with=crate::input::numeric_argument)] height: Option<u32>,
        #[pyo3(from_py_with=crate::input::numeric_argument)] scale: Option<f64>,
    ) -> PyResult<Self> {
        let sizing = png_sizing(dpi, width, height, scale)?.ok_or_else(|| {
            crate::data_error("pixel coverage requires an explicit sampling resolution")
        })?;
        Ok(Self {
            native: self.native.clone().pixel_coverage(sizing),
        })
    }
}
