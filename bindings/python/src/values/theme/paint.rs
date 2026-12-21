//! Complete compound paints and the native fixed/mapped outline choice.

use lichtung_plot as core;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use super::{is_omitted, omitted, PyColor, PyRelativeSpacing};
use crate::native_error;
use crate::values::policy::{line_pattern, line_pattern_name, point_shape, point_shape_name};

theme_record!(PyStrokeTheme, "StrokeTheme", core::theme::StrokeTheme, "lichtung_plot.theme", {
    color: PyRef<'_, PyColor> => get_color (PyColor) [value PyColor],
    width: f32 => get_width (f32) [scalar],
    pattern: &str => get_pattern (PyResult<&'static str>) [choice line_pattern line_pattern_name],
} edit batch);

theme_record!(PySolidStrokeTheme, "SolidStrokeTheme", core::theme::SolidStrokeTheme, "lichtung_plot.theme", {
    color: PyRef<'_, PyColor> => get_color (PyColor) [value PyColor],
    width: f32 => get_width (f32) [scalar],
});

theme_record!(PyOutlineTheme, "OutlineTheme", core::theme::OutlineTheme, "lichtung_plot.theme", {
    color: PyRef<'_, PyColor> => get_color (PyColor) [value PyColor],
    width: f32 => get_width (f32) [scalar],
} edit batch);

theme_record!(PyPointOutlineTheme, "PointOutlineTheme", core::theme::PointOutlineTheme, "lichtung_plot.theme", {
    color: PyRef<'_, PyColor> => get_color (PyColor) [value PyColor],
    width_ratio: PyRef<'_, PyRelativeSpacing> => get_width_ratio (PyRelativeSpacing) [borrow PyRelativeSpacing],
} edit batch);

#[pyclass(
    name = "DataOutlineTheme",
    module = "lichtung_plot.theme",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyDataOutlineTheme {
    pub(crate) native: core::theme::DataOutlineTheme,
}

#[pymethods]
impl PyDataOutlineTheme {
    #[staticmethod]
    fn fixed(stroke: PyRef<'_, PyOutlineTheme>) -> Self {
        let outline = stroke.native.clone();
        drop(stroke);
        Self {
            native: core::theme::DataOutlineTheme::fixed(outline),
        }
    }

    #[staticmethod]
    fn mapped(
        width: f32,
        #[pyo3(from_py_with = crate::input::alpha_number)] alpha: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: core::theme::DataOutlineTheme::mapped(width, alpha).map_err(native_error)?,
        })
    }

    #[getter]
    fn kind(&self) -> &'static str {
        if self.native.fixed_stroke().is_some() {
            "fixed"
        } else {
            "mapped"
        }
    }

    #[getter]
    fn fixed_stroke(&self) -> Option<PyOutlineTheme> {
        self.native
            .fixed_stroke()
            .cloned()
            .map(|native| PyOutlineTheme { native })
    }

    #[getter]
    fn mapped_width(&self) -> Option<f32> {
        self.native.mapped_width()
    }

    #[getter]
    fn mapped_alpha(&self) -> Option<f64> {
        self.native.mapped_alpha()
    }

    #[pyo3(signature = (*, fixed_stroke = omitted(), mapped_width = omitted(), mapped_alpha = omitted()),
        text_signature = "($self, *, fixed_stroke=..., mapped_width=..., mapped_alpha=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        fixed_stroke: Py<PyAny>,
        mapped_width: Py<PyAny>,
        mapped_alpha: Py<PyAny>,
    ) -> PyResult<Self> {
        let fixed_stroke = &fixed_stroke.into_bound(py);
        let mapped_width = &mapped_width.into_bound(py);
        let mapped_alpha = &mapped_alpha.into_bound(py);
        if let Some(original) = self.native.fixed_stroke() {
            if !is_omitted(mapped_width) || !is_omitted(mapped_alpha) {
                return Err(PyValueError::new_err("fixed outline has no mapped payload"));
            }
            let stroke = if is_omitted(fixed_stroke) {
                original.clone()
            } else {
                fixed_stroke
                    .extract::<PyRef<'_, PyOutlineTheme>>()?
                    .native
                    .clone()
            };
            Ok(Self {
                native: core::theme::DataOutlineTheme::fixed(stroke),
            })
        } else {
            if !is_omitted(fixed_stroke) {
                return Err(PyValueError::new_err("mapped outline has no fixed stroke"));
            }
            let width = if is_omitted(mapped_width) {
                None
            } else {
                Some(mapped_width.extract()?)
            };
            let alpha = if is_omitted(mapped_alpha) {
                None
            } else {
                Some(crate::input::alpha_number(mapped_alpha)?)
            };
            Ok(Self {
                native: self
                    .native
                    .clone()
                    .copy_with_mapped(width, alpha)
                    .map_err(native_error)?,
            })
        }
    }
}

theme_record!(PyDataFillTheme, "DataFillTheme", core::theme::DataFillTheme, "lichtung_plot.theme", {
    fill_alpha: &Bound<'_, PyAny> => get_fill_alpha (f64) [alpha],
    outline: Option<PyRef<'_, PyDataOutlineTheme>> = None => get_outline (Option<PyDataOutlineTheme>) [optional PyDataOutlineTheme],
} edit batch);

theme_record!(PyFixedFillTheme, "FixedFillTheme", core::theme::FixedFillTheme, "lichtung_plot.theme", {
    color: PyRef<'_, PyColor> => get_color (PyColor) [value PyColor],
    outline: Option<PyRef<'_, PyOutlineTheme>> = None => get_outline (Option<PyOutlineTheme>) [optional PyOutlineTheme],
} edit batch);

theme_record!(PyPointTheme, "PointTheme", core::theme::PointTheme, "lichtung_plot.theme", {
    fill_alpha: &Bound<'_, PyAny> => get_fill_alpha (f64) [alpha],
    shape: &str => get_shape (PyResult<&'static str>) [choice point_shape point_shape_name],
    outline: Option<PyRef<'_, PyPointOutlineTheme>> = None => get_outline (Option<PyPointOutlineTheme>) [optional PyPointOutlineTheme],
} edit batch);

theme_record!(PyDataLineTheme, "DataLineTheme", core::theme::DataLineTheme, "lichtung_plot.theme", {
    width: f32 => get_width (f32) [scalar],
    alpha: &Bound<'_, PyAny> => get_alpha (f64) [alpha],
    pattern: &str => get_pattern (PyResult<&'static str>) [choice line_pattern line_pattern_name],
} edit batch);

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyStrokeTheme>()?;
    m.add_class::<PySolidStrokeTheme>()?;
    m.add_class::<PyOutlineTheme>()?;
    m.add_class::<PyPointOutlineTheme>()?;
    m.add_class::<PyDataOutlineTheme>()?;
    m.add_class::<PyDataFillTheme>()?;
    m.add_class::<PyFixedFillTheme>()?;
    m.add_class::<PyPointTheme>()?;
    m.add_class::<PyDataLineTheme>()
}
