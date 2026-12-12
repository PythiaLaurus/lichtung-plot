//! Native declaration nodes. Only direct children are materialized for Python.

use lichtung_plot::text::{MathStyle, TextRun, TextRunKind, TextSyntax};
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::{
        PyByteArray, PyBytes, PyDict, PyMapping, PyMappingProxy, PySequence, PyString, PyTuple,
        PyType,
    },
};

use super::{
    formula::PyFormulaBox,
    is_omitted, math_breaks_name, math_direction_name, omitted, parse_math_breaks,
    parse_math_direction,
    run_style::{self, PyTextRunStyle},
};
use crate::{input::numeric_argument, native_error};

pub(crate) fn syntax(name: &str) -> PyResult<TextSyntax> {
    match name {
        "math" => Ok(TextSyntax::Math),
        "mathtext" => Ok(TextSyntax::Mathtext),
        "mathml" => Ok(TextSyntax::Mathml),
        "html" => Ok(TextSyntax::Html),
        "markdown" => Ok(TextSyntax::Markdown),
        _ => Err(PyValueError::new_err(format!(
            "unknown text syntax {name:?}"
        ))),
    }
}

pub(super) fn math_style(display: bool) -> MathStyle {
    if display {
        MathStyle::Display
    } else {
        MathStyle::Inline
    }
}

pub(super) fn style_name(style: MathStyle) -> &'static str {
    match style {
        MathStyle::Inline => "inline",
        MathStyle::Display => "display",
        MathStyle::Script => "script",
        MathStyle::ScriptScript => "script_script",
    }
}

pub(super) fn definitions(mapping: &Bound<'_, PyMapping>) -> PyResult<Vec<(String, String)>> {
    mapping.items()?.iter().map(|pair| pair.extract()).collect()
}

pub(super) fn macros<'py>(
    py: Python<'py>,
    pairs: Option<&[(String, String)]>,
) -> PyResult<Option<Bound<'py, PyMappingProxy>>> {
    let Some(pairs) = pairs else {
        return Ok(None);
    };
    let mapping = PyDict::new(py);
    for (key, value) in pairs {
        mapping.set_item(key, value)?;
    }
    Ok(Some(PyMappingProxy::new(py, mapping.as_mapping())))
}

pub(super) fn sequence<'a, 'py>(
    value: &'a Bound<'py, PyAny>,
) -> PyResult<&'a Bound<'py, PySequence>> {
    if value.is_instance_of::<PyString>()
        || value.is_instance_of::<PyBytes>()
        || value.is_instance_of::<PyByteArray>()
    {
        return Err(PyTypeError::new_err(
            "expected an ordered sequence, not a string or bytes",
        ));
    }
    Ok(value.cast::<PySequence>()?)
}

pub(super) fn path(value: &Bound<'_, PyAny>) -> PyResult<Vec<usize>> {
    sequence(value)?
        .try_iter()?
        .map(|entry| {
            let index = entry?;
            numeric_argument(&index).map_err(|error| {
                if error.is_instance_of::<pyo3::exceptions::PyOverflowError>(value.py()) {
                    native_error(lichtung_plot::Error::Data(
                        format!(
                            "invalid text run path {value}: index {index} outside native range"
                        )
                        .into(),
                    ))
                } else {
                    error
                }
            })
        })
        .collect()
}

pub(super) fn run(value: &Bound<'_, PyAny>) -> PyResult<TextRun> {
    if value.is_instance_of::<PyString>() {
        Ok(value.extract::<String>()?.into())
    } else {
        Ok(value.extract::<PyRef<'_, PyTextRun>>()?.native.clone())
    }
}

pub(super) fn runs(value: &Bound<'_, PyAny>) -> PyResult<Vec<TextRun>> {
    sequence(value)?
        .try_iter()?
        .map(|entry| run(&entry?))
        .collect()
}

fn child(value: &Bound<'_, PyAny>) -> PyResult<TextRun> {
    if value.is_instance_of::<PyString>() || value.is_instance_of::<PyTextRun>() {
        run(value)
    } else {
        Ok(TextRun::span(runs(value)?))
    }
}

pub(super) fn children<'py>(py: Python<'py>, runs: &[TextRun]) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(py, runs.iter().cloned().map(|native| PyTextRun { native }))
}

#[pyclass(
    name = "TextRun",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(super) struct PyTextRun {
    native: TextRun,
}

impl PyTextRun {
    fn edited(
        mut native: TextRun,
        alt: Option<&Bound<'_, PyAny>>,
        style: Option<&Bound<'_, PyAny>>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        if let Some(alt) = alt {
            native = match alt.extract::<Option<String>>()? {
                Some(value) => native.alt_text(value),
                None => native.clear_alt_text(),
            };
        }
        if let Some(style) = style {
            native = match style.extract::<Option<PyRef<'_, PyTextRunStyle>>>()? {
                Some(value) => native.style(value.native.clone()),
                None => native.clear_style(),
            };
        }
        if let Some(options) = options.filter(|opts| !opts.is_empty()) {
            let previous = native.get_style().cloned().unwrap_or_default();
            let style = run_style::edit(&previous, options)?;
            native = if style == lichtung_plot::text::TextRunStyle::default() {
                native.clear_style()
            } else {
                native.style(style)
            };
        }
        Ok(Self { native })
    }
}

#[pymethods]
impl PyTextRun {
    #[staticmethod]
    #[pyo3(signature = (source, *, alt=None, style=None, **options))]
    fn plain(
        source: String,
        alt: Option<&Bound<'_, PyAny>>,
        style: Option<&Bound<'_, PyAny>>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        Self::edited(source.into(), alt, style, options)
    }

    #[staticmethod]
    #[pyo3(signature = (source, *, display=false, math_breaks="explicit", math_direction="left_to_right", macros=None, alt=None, style=None, **options))]
    #[expect(
        clippy::too_many_arguments,
        reason = "formula and run options are independent keyword arguments"
    )]
    fn math(
        source: String,
        display: bool,
        math_breaks: &str,
        math_direction: &str,
        macros: Option<&Bound<'_, PyMapping>>,
        alt: Option<&Bound<'_, PyAny>>,
        style: Option<&Bound<'_, PyAny>>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        let mut native = TextRun::Math(source.into())
            .math_style(math_style(display))
            .math_breaks(parse_math_breaks(math_breaks)?)
            .math_direction(parse_math_direction(math_direction)?);
        if let Some(macros) = macros {
            native = native
                .math_macros(definitions(macros)?)
                .map_err(native_error)?;
        }
        Self::edited(native, alt, style, options)
    }

    /// Insert a fixed graphic without giving it a synthetic text source.
    #[staticmethod]
    #[pyo3(signature = (r#box, *, alt=None, style=None, **options))]
    fn formula(
        r#box: &PyFormulaBox,
        alt: Option<&Bound<'_, PyAny>>,
        style: Option<&Bound<'_, PyAny>>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        Self::edited(TextRun::formula(r#box.native.clone()), alt, style, options)
    }

    #[staticmethod]
    #[pyo3(signature = (children, *, alt=None, style=None, **options))]
    fn span(
        children: &Bound<'_, PyAny>,
        alt: Option<&Bound<'_, PyAny>>,
        style: Option<&Bound<'_, PyAny>>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        Self::edited(TextRun::span(runs(children)?), alt, style, options)
    }

    #[classattr]
    fn subscript() -> ScriptSlot {
        ScriptSlot { upper: false }
    }

    #[classattr]
    fn superscript() -> ScriptSlot {
        ScriptSlot { upper: true }
    }

    #[staticmethod]
    #[expect(
        clippy::too_many_arguments,
        reason = "the four script positions are independent named children"
    )]
    #[pyo3(signature = (base, *, left_subscript=None, left_superscript=None, subscript=None, superscript=None, alt=None, style=None, **options))]
    fn scripts(
        base: &Bound<'_, PyAny>,
        left_subscript: Option<&Bound<'_, PyAny>>,
        left_superscript: Option<&Bound<'_, PyAny>>,
        subscript: Option<&Bound<'_, PyAny>>,
        superscript: Option<&Bound<'_, PyAny>>,
        alt: Option<&Bound<'_, PyAny>>,
        style: Option<&Bound<'_, PyAny>>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        let mut native = TextRun::scripts(child(base)?);
        if let Some(value) = left_subscript {
            native = native.left_subscript(child(value)?);
        }
        if let Some(value) = left_superscript {
            native = native.left_superscript(child(value)?);
        }
        if let Some(value) = subscript {
            native = native.subscript(child(value)?);
        }
        if let Some(value) = superscript {
            native = native.superscript(child(value)?);
        }
        Self::edited(native, alt, style, options)
    }

    #[pyo3(signature = (*, alt=omitted(), style=omitted(), display=omitted(), math_breaks=omitted(), math_direction=omitted(), macros=omitted(), **options))]
    #[expect(
        clippy::too_many_arguments,
        reason = "each run edit distinguishes omission from an explicit replacement"
    )]
    fn copy_with(
        &self,
        py: Python<'_>,
        alt: Py<PyAny>,
        style: Py<PyAny>,
        display: Py<PyAny>,
        math_breaks: Py<PyAny>,
        math_direction: Py<PyAny>,
        macros: Py<PyAny>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        let mut native = self.native.clone();
        let display = &display.into_bound(py);
        let math_breaks = &math_breaks.into_bound(py);
        let math_direction = &math_direction.into_bound(py);
        let macros = &macros.into_bound(py);
        if !is_omitted(display) {
            if native.get_math_style().is_none() {
                return Err(PyTypeError::new_err("display requires a math run"));
            }
            native = native.math_style(math_style(display.extract()?));
        }
        if !is_omitted(math_breaks) {
            if native.get_math_breaks().is_none() {
                return Err(PyTypeError::new_err("math_breaks requires a math run"));
            }
            native = native.math_breaks(parse_math_breaks(math_breaks.extract()?)?);
        }
        if !is_omitted(math_direction) {
            if native.get_math_direction().is_none() {
                return Err(PyTypeError::new_err("math_direction requires a math run"));
            }
            native = native.math_direction(parse_math_direction(math_direction.extract()?)?);
        }
        if !is_omitted(macros) {
            native = native
                .math_macros(definitions(macros.cast()?)?)
                .map_err(native_error)?;
        }
        let alt = &alt.into_bound(py);
        let style = &style.into_bound(py);
        Self::edited(
            native,
            (!is_omitted(alt)).then_some(alt),
            (!is_omitted(style)).then_some(style),
            options,
        )
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.native.kind() {
            TextRunKind::Plain => "plain",
            TextRunKind::Math => "math",
            TextRunKind::Formula => "formula",
            TextRunKind::Span => "span",
            TextRunKind::Subscript => "subscript",
            TextRunKind::Superscript => "superscript",
            TextRunKind::Scripts => "scripts",
        }
    }
    #[getter]
    fn source(&self) -> Option<&str> {
        self.native.get_source()
    }
    #[getter]
    fn formula_box(&self) -> Option<PyFormulaBox> {
        self.native
            .get_formula()
            .cloned()
            .map(|native| PyFormulaBox { native })
    }
    #[getter]
    fn syntax(&self) -> Option<&'static str> {
        self.native.get_syntax().map(TextSyntax::as_str)
    }
    #[getter]
    fn math_style(&self) -> Option<&'static str> {
        self.native.get_math_style().map(style_name)
    }
    #[getter]
    fn math_breaks(&self) -> Option<&'static str> {
        self.native.get_math_breaks().map(math_breaks_name)
    }
    #[getter]
    fn math_direction(&self) -> Option<&'static str> {
        self.native.get_math_direction().map(math_direction_name)
    }
    #[getter]
    fn display(&self) -> Option<bool> {
        self.native
            .get_math_style()
            .map(|s| s == MathStyle::Display)
    }
    #[getter]
    fn macros<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyMappingProxy>>> {
        macros(py, self.native.get_math_macros())
    }
    #[getter]
    fn style(&self) -> Option<PyTextRunStyle> {
        self.native
            .get_style()
            .cloned()
            .map(|native| PyTextRunStyle { native })
    }
    #[getter]
    fn alt(&self) -> Option<&str> {
        self.native.get_alt_text()
    }
    #[getter]
    fn children<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        children(py, self.native.children())
    }
    #[getter]
    fn base(&self) -> Option<Self> {
        self.native
            .get_base()
            .cloned()
            .map(|native| Self { native })
    }
    #[getter]
    fn left_subscript(&self) -> Option<Self> {
        self.native
            .get_left_subscript()
            .cloned()
            .map(|native| Self { native })
    }
    #[getter]
    fn left_superscript(&self) -> Option<Self> {
        self.native
            .get_left_superscript()
            .cloned()
            .map(|native| Self { native })
    }
    fn semantic_text(&self) -> PyResult<String> {
        self.native.semantic_text().map_err(native_error)
    }
}

// Class access builds a single-script wrapper; instance access reads the
// named right-hand child of a paired scripts node, even when the slot is empty.
#[pyclass(module = "lichtung_plot.text", frozen)]
struct ScriptSlot {
    upper: bool,
}

#[pymethods]
impl ScriptSlot {
    fn __get__(
        slf: &Bound<'_, Self>,
        instance: Option<PyRef<'_, PyTextRun>>,
        _owner: Option<&Bound<'_, PyType>>,
    ) -> PyResult<Py<PyAny>> {
        let Some(instance) = instance else {
            return Ok(slf.clone().into_any().unbind());
        };
        let node = if slf.get().upper {
            instance.native.get_superscript()
        } else {
            instance.native.get_subscript()
        };
        match node {
            Some(native) => Ok(Py::new(
                slf.py(),
                PyTextRun {
                    native: native.clone(),
                },
            )?
            .into_any()),
            None => Ok(slf.py().None()),
        }
    }

    #[pyo3(signature = (value, *, alt=None, style=None, **options))]
    fn __call__(
        &self,
        value: &Bound<'_, PyAny>,
        alt: Option<&Bound<'_, PyAny>>,
        style: Option<&Bound<'_, PyAny>>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<PyTextRun> {
        let child = child(value)?.into();
        PyTextRun::edited(
            if self.upper {
                TextRun::Superscript(child)
            } else {
                TextRun::Subscript(child)
            },
            alt,
            style,
            options,
        )
    }
}
