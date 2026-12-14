//! Sparse overrides are always read back from the native declaration.

use lichtung_plot::text::{FontFamily, FontStack, FontStyle, TextRunSize, TextRunStyle};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyDict, PyMapping, PyTuple},
};

use crate::{
    input::numeric_argument,
    native_error,
    values::{
        font::font_stack,
        ordered_sequence,
        theme::{text_weight, text_weight_name},
        PyColor,
    },
};

fn features(value: &Bound<'_, PyAny>) -> PyResult<Vec<(String, u32)>> {
    let items;
    let pairs = if let Ok(mapping) = value.cast::<PyMapping>() {
        items = mapping.items()?;
        items.as_any()
    } else {
        value
    };
    ordered_sequence(pairs)?
        .try_iter()?
        .map(|item| {
            let (tag, setting) = item?.extract::<(String, Bound<'_, PyAny>)>()?;
            Ok((tag, numeric_argument(&setting)?))
        })
        .collect()
}

fn font_style(value: &Bound<'_, PyAny>) -> PyResult<FontStyle> {
    match value.extract::<&str>()? {
        "normal" => Ok(FontStyle::Normal),
        "italic" => Ok(FontStyle::Italic),
        "oblique" => Ok(FontStyle::Oblique),
        _ => Err(pyo3::exceptions::PyValueError::new_err(
            "font_style must be 'normal', 'italic' or 'oblique'",
        )),
    }
}

fn color(value: &Bound<'_, PyAny>) -> PyResult<lichtung_plot::Color> {
    Ok(value.extract::<PyRef<'_, PyColor>>()?.native)
}

fn boolean(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(value.cast::<pyo3::types::PyBool>()?.is_true())
}

fn offset(value: &Bound<'_, PyAny>) -> PyResult<(f64, f64)> {
    let (x, y) = value.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
    Ok((numeric_argument(&x)?, numeric_argument(&y)?))
}

/// Rebuild only this node's overrides. None removes a property; omission
/// retains it. Fixed and relative sizes are two spellings of one native slot.
pub(super) fn edit(previous: &TextRunStyle, options: &Bound<'_, PyDict>) -> PyResult<TextRunStyle> {
    let mut used = 0;
    macro_rules! field {
        ($key:literal, $old:expr, $parse:expr) => {
            if let Some(value) = options.get_item($key)? {
                used += 1;
                if value.is_none() {
                    None
                } else {
                    Some($parse(&value)?)
                }
            } else {
                $old
            }
        };
    }
    let mut style = TextRunStyle::default();
    macro_rules! simple {
        ($name:literal, $get:ident, $set:ident, $parse:expr) => {
            if let Some(value) = field!($name, previous.$get(), $parse) {
                style = style.$set(value);
            }
        };
    }
    simple!("family", get_family, family, font_stack);
    simple!("math_family", get_math_family, math_family, font_stack);
    simple!("font_style", get_font_style, font_style, font_style);
    simple!("weight", get_weight, weight, |v: &Bound<'_, PyAny>| {
        text_weight(v.extract()?)
    });
    simple!("color", get_color, color, color);
    simple!("underline", get_underline, underline, boolean);
    simple!("strikethrough", get_strikethrough, strikethrough, boolean);
    if options.contains("font_size")? && options.contains("relative_size")? {
        return Err(PyTypeError::new_err("choose font_size or relative_size"));
    }
    let size = if options.contains("relative_size")? {
        field!("relative_size", None, numeric_argument).map(TextRunSize::Em)
    } else if options.contains("font_size")? {
        field!("font_size", None, numeric_argument).map(TextRunSize::Px)
    } else {
        previous.get_font_size()
    };
    if let Some(size) = size {
        style = match size {
            TextRunSize::Px(px) => style.font_size(px),
            TextRunSize::Em(em) => style.relative_size(em),
        }
        .map_err(native_error)?;
    }
    if let Some((x, y)) = field!("offset", previous.get_offset(), offset) {
        style = style.offset(x, y).map_err(native_error)?;
    }
    if let Some(tag) = field!(
        "language",
        previous.get_language().map(str::to_owned),
        |v: &Bound<'_, PyAny>| v.extract::<String>()
    ) {
        style = style.language(tag).map_err(native_error)?;
    }
    if let Some(pairs) = field!(
        "features",
        previous.get_features().map(<[_]>::to_vec),
        features
    ) {
        style = style.features(pairs).map_err(native_error)?;
    }
    if used != options.len() {
        return Err(PyTypeError::new_err(format!(
            "unexpected text run style keyword in {}",
            options.keys()
        )));
    }
    Ok(style)
}

fn selections(stack: &FontStack) -> Vec<String> {
    stack.families().iter().map(FontFamily::selection).collect()
}

#[pyclass(
    name = "TextRunStyle",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(super) struct PyTextRunStyle {
    pub(super) native: TextRunStyle,
}

#[pymethods]
impl PyTextRunStyle {
    #[new]
    #[pyo3(signature = (**options))]
    fn new(options: Option<&Bound<'_, PyDict>>) -> PyResult<Self> {
        Self {
            native: TextRunStyle::default(),
        }
        .copy_with(options)
    }

    #[pyo3(signature = (**options))]
    fn copy_with(&self, options: Option<&Bound<'_, PyDict>>) -> PyResult<Self> {
        Ok(Self {
            native: match options {
                Some(options) => edit(&self.native, options)?,
                None => self.native.clone(),
            },
        })
    }

    #[getter]
    fn family(&self) -> Option<Vec<String>> {
        self.native.get_family().as_ref().map(selections)
    }
    #[getter]
    fn math_family(&self) -> Option<Vec<String>> {
        self.native.get_math_family().as_ref().map(selections)
    }
    #[getter]
    fn font_style(&self) -> Option<&'static str> {
        self.native.get_font_style().map(FontStyle::as_str)
    }
    #[getter]
    fn weight(&self) -> Option<&'static str> {
        self.native.get_weight().map(text_weight_name)
    }
    #[getter]
    fn color(&self) -> Option<PyColor> {
        self.native.get_color().map(|native| PyColor { native })
    }
    #[getter]
    fn font_size(&self) -> Option<f64> {
        match self.native.get_font_size()? {
            TextRunSize::Px(px) => Some(px),
            TextRunSize::Em(_) => None,
        }
    }
    #[getter]
    fn relative_size(&self) -> Option<f64> {
        match self.native.get_font_size()? {
            TextRunSize::Em(em) => Some(em),
            TextRunSize::Px(_) => None,
        }
    }
    #[getter]
    fn underline(&self) -> Option<bool> {
        self.native.get_underline()
    }
    #[getter]
    fn strikethrough(&self) -> Option<bool> {
        self.native.get_strikethrough()
    }
    #[getter]
    fn offset(&self) -> Option<(f64, f64)> {
        self.native.get_offset()
    }
    #[getter]
    fn language(&self) -> Option<&str> {
        self.native.get_language()
    }
    #[getter]
    fn features<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .get_features()
            .map(|pairs| PyTuple::new(py, pairs.iter().cloned()))
            .transpose()
    }
}
