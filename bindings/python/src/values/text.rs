//! Shared Text preparation and read-only native layout values.

use crate::errors::PyTextSpan;
use lichtung_plot::{
    self as core, operation::OperationOptions, text::TextBounds, theme::TextTheme,
};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyMapping, PyMappingProxy, PyString, PyTuple};

use super::{elements::PyPath2D, theme::PyTextTheme};
use super::{is_omitted, omitted};
use crate::native_error;
use crate::operation::{self, PyCancelToken};

/// Transient owner-slot commands, not state carried by an immutable Text.
pub(crate) struct TextIntent {
    pub(crate) native: core::Text,
    pub(crate) clear_style: bool,
    pub(crate) clear_layout: bool,
}

fn prepare_instructions(
    mut native: core::Text,
    explicit_style: Option<&Bound<'_, PyAny>>,
    explicit_layout: Option<&Bound<'_, PyAny>>,
) -> PyResult<TextIntent> {
    let mut clear_style = false;
    let mut clear_layout = false;
    if let Some(style) = explicit_style {
        if style.is_none() {
            native = native.clear_style();
            clear_style = true;
        } else {
            native = native.style(style.extract::<PyRef<'_, PyTextTheme>>()?.native.clone());
        }
    }
    if let Some(layout) = explicit_layout {
        if layout.is_none() {
            native = native.clear_layout();
            clear_layout = true;
        } else {
            native = native.layout(layout.extract::<PyRef<'_, PyTextLayout>>()?.native.clone());
        }
    }
    Ok(TextIntent {
        native,
        clear_style,
        clear_layout,
    })
}

pub(crate) fn text_value(value: &Bound<'_, PyAny>) -> PyResult<core::Text> {
    if value.is_instance_of::<PyString>() {
        Ok(core::Text::new(value.extract::<String>()?))
    } else if let Ok(value) = value.extract::<PyRef<'_, PyText>>() {
        Ok(value.native.clone())
    } else {
        Err(PyTypeError::new_err("text must be str or Text"))
    }
}

/// Prepare one str/Text entry before the owner commits any edit.
///
/// The supplied private sentinel means omission by identity; None means clear.
/// The owner must apply returned clear commands through its native slot methods.
pub(crate) fn text_intent(
    value: &Bound<'_, PyAny>,
    style: &Bound<'_, PyAny>,
    layout: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<TextIntent> {
    prepare_instructions(
        text_value(value)?,
        (!style.is(unset)).then_some(style),
        (!layout.is(unset)).then_some(layout),
    )
}

#[pyclass(
    name = "Text",
    module = "lichtung_plot",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyText {
    pub(crate) native: core::Text,
}

impl PyText {
    fn authored(
        mut native: core::Text,
        alt: Option<String>,
        style: Option<PyRef<'_, PyTextTheme>>,
        layout: Option<PyRef<'_, PyTextLayout>>,
    ) -> Self {
        if let Some(alt) = alt {
            native = native.alt_text(alt);
        }
        if let Some(style) = style {
            native = native.style(style.native.clone());
        }
        if let Some(layout) = layout {
            native = native.layout(layout.native.clone());
        }
        Self { native }
    }

    fn standalone<T: Send>(
        &self,
        py: Python<'_>,
        style: Option<&PyTextTheme>,
        bounds: Option<&PyTextBounds>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
        default: fn(&core::Text, &OperationOptions) -> core::Result<T>,
        configured: fn(
            &core::Text,
            &TextTheme,
            Option<TextBounds>,
            &OperationOptions,
        ) -> core::Result<T>,
    ) -> PyResult<T> {
        let bounds = bounds.map(|value| value.native);
        crate::callbacks::with_operation(
            py,
            Vec::new(),
            None,
            operation::options(cancel),
            |options| {
                let publication;
                let role = match style {
                    Some(style) => &style.native,
                    None if bounds.is_none() => return default(&self.native, options),
                    None => {
                        publication = core::Theme::publication();
                        publication.typography().get_composition().get_body()
                    }
                };
                configured(&self.native, role, bounds, options)
            },
        )
    }
}

impl From<&core::Text> for PyText {
    fn from(value: &core::Text) -> Self {
        Self {
            native: value.clone(),
        }
    }
}

#[pymethods]
impl PyText {
    #[new]
    #[pyo3(signature = (source, *, alt=None, style=None, layout=None))]
    fn new(
        source: String,
        alt: Option<String>,
        style: Option<PyRef<'_, PyTextTheme>>,
        layout: Option<PyRef<'_, PyTextLayout>>,
    ) -> Self {
        Self::authored(core::Text::new(source), alt, style, layout)
    }

    #[staticmethod]
    #[pyo3(signature = (source, *, display=false, math_breaks="explicit", math_direction="left_to_right", macros=None, alt=None, style=None, layout=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "formula and text options are independent keyword arguments"
    )]
    fn math(
        source: String,
        display: bool,
        math_breaks: &str,
        math_direction: &str,
        macros: Option<&Bound<'_, PyMapping>>,
        alt: Option<String>,
        style: Option<PyRef<'_, PyTextTheme>>,
        layout: Option<PyRef<'_, PyTextLayout>>,
    ) -> PyResult<Self> {
        let mut native = core::Text::math(source)
            .math_style(rich::math_style(display))
            .math_breaks(parse_math_breaks(math_breaks)?)
            .math_direction(parse_math_direction(math_direction)?);
        if let Some(macros) = macros {
            native = native
                .math_macros(rich::definitions(macros)?)
                .map_err(native_error)?;
        }
        Ok(Self::authored(native, alt, style, layout))
    }

    #[staticmethod]
    #[pyo3(signature = (parts, *, alt=None, style=None, layout=None))]
    fn runs(
        parts: &Bound<'_, PyAny>,
        alt: Option<String>,
        style: Option<PyRef<'_, PyTextTheme>>,
        layout: Option<PyRef<'_, PyTextLayout>>,
    ) -> PyResult<Self> {
        Ok(Self::authored(
            core::Text::runs(rich::runs(parts)?),
            alt,
            style,
            layout,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (source, *, syntax, alt=None, style=None, layout=None))]
    fn from_markup(
        source: String,
        syntax: &str,
        alt: Option<String>,
        style: Option<PyRef<'_, PyTextTheme>>,
        layout: Option<PyRef<'_, PyTextLayout>>,
    ) -> PyResult<Self> {
        let native =
            core::Text::from_markup(source, rich::syntax(syntax)?).map_err(native_error)?;
        Ok(Self::authored(native, alt, style, layout))
    }

    #[getter]
    fn parts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        rich::children(py, self.native.parts())
    }

    #[getter]
    fn markup_source(&self) -> Option<(&'static str, &str)> {
        self.native
            .get_markup_source()
            .map(|(syntax, source)| (syntax.as_str(), source))
    }

    fn get_markup_span(&self, path: &Bound<'_, PyAny>) -> PyResult<Option<PyTextSpan>> {
        Ok(self
            .native
            .get_markup_span(rich::path(path)?)
            .map(|native| PyTextSpan { native }))
    }

    fn get_character_span(
        &self,
        path: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] byte: usize,
    ) -> PyResult<Option<PyTextSpan>> {
        Ok(self
            .native
            .get_character_span(rich::path(path)?, byte)
            .map(|native| PyTextSpan { native }))
    }

    fn replace_run(&self, path: &Bound<'_, PyAny>, run: &Bound<'_, PyAny>) -> PyResult<Self> {
        let native = self
            .native
            .clone()
            .replace_run(rich::path(path)?, rich::run(run)?)
            .map_err(native_error)?;
        Ok(Self { native })
    }

    fn semantic_text(&self) -> PyResult<String> {
        self.native.semantic_text().map_err(native_error)
    }

    /// Measure local CSS geometry before placement, rotation and clipping.
    /// The base style defaults to Publication's TextPanel body. An authored
    /// style replaces it; bounds intersect the text's own layout limits.
    #[pyo3(signature = (*, style=None, bounds=None, cancel=None))]
    fn measure(
        &self,
        py: Python<'_>,
        style: Option<&PyTextTheme>,
        bounds: Option<&PyTextBounds>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<metrics::PyTextMetrics> {
        let native = self.standalone(
            py,
            style,
            bounds,
            cancel,
            core::Text::measure_with_operation,
            core::Text::measure_with_options_with_operation,
        )?;
        Ok(metrics::PyTextMetrics { native })
    }

    /// Return a reusable Path2D in local CSS pixels, relative to the first baseline start.
    /// Style and bounds work as in measure(). For placed, clipped text use Output.text_outline().
    #[pyo3(signature = (*, style=None, bounds=None, cancel=None))]
    fn outline(
        &self,
        py: Python<'_>,
        style: Option<&PyTextTheme>,
        bounds: Option<&PyTextBounds>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyPath2D> {
        let native = self.standalone(
            py,
            style,
            bounds,
            cancel,
            core::Text::outline_with_operation,
            core::Text::outline_with_options_with_operation,
        )?;
        Ok(PyPath2D { native })
    }

    #[getter]
    fn alt(&self) -> Option<&str> {
        self.native.get_alt_text()
    }

    #[getter]
    fn math_style(&self) -> Option<&'static str> {
        self.native.get_math_style().map(rich::style_name)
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
            .map(|s| s == core::text::MathStyle::Display)
    }

    #[getter]
    fn macros<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyMappingProxy>>> {
        rich::macros(py, self.native.get_math_macros())
    }

    #[getter]
    fn source(&self) -> &str {
        self.native.as_str()
    }

    #[getter]
    fn style(&self) -> Option<PyTextTheme> {
        self.native
            .get_style()
            .cloned()
            .map(|native| PyTextTheme { native })
    }

    #[getter]
    fn layout(&self) -> Option<PyTextLayout> {
        self.native
            .get_layout()
            .cloned()
            .map(|native| PyTextLayout { native })
    }

    #[pyo3(signature = (*, source = omitted(), alt = omitted(), style = omitted(), layout = omitted(), display = omitted(), math_breaks = omitted(), math_direction = omitted(), macros = omitted()),
        text_signature = "($self, *, source=..., alt=..., style=..., layout=..., display=..., math_breaks=..., math_direction=..., macros=...)")]
    #[expect(
        clippy::too_many_arguments,
        reason = "each text edit distinguishes omission from an explicit replacement"
    )]
    fn copy_with(
        &self,
        py: Python<'_>,
        source: Py<PyAny>,
        alt: Py<PyAny>,
        style: Py<PyAny>,
        layout: Py<PyAny>,
        display: Py<PyAny>,
        math_breaks: Py<PyAny>,
        math_direction: Py<PyAny>,
        macros: Py<PyAny>,
    ) -> PyResult<Self> {
        let alt = &alt.into_bound(py);
        let source = &source.into_bound(py);
        let display = &display.into_bound(py);
        let math_breaks = &math_breaks.into_bound(py);
        let math_direction = &math_direction.into_bound(py);
        let macros = &macros.into_bound(py);
        let style = &style.into_bound(py);
        let layout = &layout.into_bound(py);
        let mut native = if is_omitted(source) {
            self.native.clone()
        } else {
            let mut native = core::Text::new(source.extract::<String>()?);
            if let Some(style) = self.native.get_style() {
                native = native.style(style.clone());
            }
            if let Some(layout) = self.native.get_layout() {
                native = native.layout(layout.clone());
            }
            native
        };
        if !is_omitted(display) {
            if native.get_math_style().is_none() {
                return Err(PyTypeError::new_err("display requires a single formula"));
            }
            native = native.math_style(rich::math_style(display.extract()?));
        }
        if !is_omitted(math_breaks) {
            if native.get_math_breaks().is_none() {
                return Err(PyTypeError::new_err(
                    "math_breaks requires a single formula",
                ));
            }
            native = native.math_breaks(parse_math_breaks(math_breaks.extract()?)?);
        }
        if !is_omitted(math_direction) {
            if native.get_math_direction().is_none() {
                return Err(PyTypeError::new_err(
                    "math_direction requires a single formula",
                ));
            }
            native = native.math_direction(parse_math_direction(math_direction.extract()?)?);
        }
        if !is_omitted(macros) {
            native = native
                .math_macros(rich::definitions(macros.cast()?)?)
                .map_err(native_error)?;
        }
        if !is_omitted(alt) {
            native = match alt.extract::<Option<String>>()? {
                Some(value) => native.alt_text(value),
                None => native.clear_alt_text(),
            };
        }
        let intent = prepare_instructions(
            native,
            (!is_omitted(style)).then_some(style),
            (!is_omitted(layout)).then_some(layout),
        )?;
        Ok(Self {
            native: intent.native,
        })
    }
}

macro_rules! string_choice {
    ($parse:ident, $inspect:ident, $native:ty, $field:literal,
        {$($name:literal => $variant:path),+ $(,)?}) => {
        fn $parse(value: &str) -> PyResult<$native> {
            match value {
                $($name => Ok($variant),)+
                _ => Err(PyValueError::new_err(concat!(
                    $field, " must be one of: ", $($name, " ",)+
                ))),
            }
        }

        fn $inspect(value: $native) -> &'static str {
            match value {
                $($variant => $name,)+
            }
        }
    };
}

string_choice!(parse_math_breaks, math_breaks_name, core::MathBreaks, "math_breaks", {
    "explicit" => core::MathBreaks::Explicit,
    "relations" => core::MathBreaks::Relations,
    "binary" => core::MathBreaks::Binary,
    "relations_and_binary" => core::MathBreaks::RelationsAndBinary,
});
string_choice!(parse_math_direction, math_direction_name, core::MathDirection, "math_direction", {
    "left_to_right" => core::MathDirection::LeftToRight,
    "right_to_left" => core::MathDirection::RightToLeft,
});
string_choice!(alignment, alignment_name, core::text::TextAlignment, "alignment", {
    "start" => core::text::TextAlignment::Start,
    "center" => core::text::TextAlignment::Center,
    "end" => core::text::TextAlignment::End,
});
string_choice!(direction, direction_name, core::text::TextDirection, "direction", {
    "auto" => core::text::TextDirection::Auto,
    "left_to_right" => core::text::TextDirection::LeftToRight,
    "right_to_left" => core::text::TextDirection::RightToLeft,
});
string_choice!(wrapping, wrapping_name, core::text::TextWrapping, "wrapping", {
    "legal" => core::text::TextWrapping::Legal,
    "no_soft_wrap" => core::text::TextWrapping::NoSoftWrap,
});
string_choice!(overlap, overlap_name, core::text::TextOverlap, "overlap", {
    "require_non_overlap" => core::text::TextOverlap::RequireNonOverlap,
    "allow" => core::text::TextOverlap::Allow,
});
string_choice!(fit_priority, fit_priority_name, core::text::TextFitPriority, "fit_priority", {
    "content_first" => core::text::TextFitPriority::ContentFirst,
    "preferred_size_first" => core::text::TextFitPriority::PreferredSizeFirst,
});
string_choice!(rotation_mode, rotation_mode_name, core::text::TextRotationMode, "rotation_mode", {
    "rotate_about_anchor" => core::text::TextRotationMode::RotateAboutAnchor,
    "align_after_rotation" => core::text::TextRotationMode::AlignAfterRotation,
});
string_choice!(offset_frame, offset_frame_name, core::text::TextOffsetFrame, "frame", {
    "screen" => core::text::TextOffsetFrame::Screen,
    "text_local" => core::text::TextOffsetFrame::TextLocal,
});

mod fit;
mod formula;
mod frame;
mod latex;
mod layout;
pub(super) mod metrics;
mod orientation;
mod position;
mod repel;
mod rich;
pub(crate) use formula::PyFormulaBox;
pub(crate) use repel::PyLabelRepel;
pub(crate) use rich::syntax as text_syntax;
mod run_style;

use fit::PyTextFit;
use frame::PyTextFrame;
use layout::{PyTextAnchor, PyTextEllipsis, PyTextOverflow, PyTextVisibility};
use orientation::{PyTextOrientation, PyTextRotation};
pub(super) use position::data_coord_value_to_py;
pub(super) use position::PyDataCoordinate;
pub(super) use position::PyDataPosition;

fn optional_choice<T>(
    value: &Bound<'_, PyAny>,
    inherited: Option<T>,
    parse: fn(&str) -> PyResult<T>,
) -> PyResult<Option<T>> {
    if is_omitted(value) {
        Ok(inherited)
    } else if value.is_none() {
        Ok(None)
    } else {
        parse(value.extract::<&str>()?).map(Some)
    }
}

#[pyclass(
    name = "TextOffset",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyTextOffset {
    pub(crate) native: core::text::TextOffset,
}

#[pymethods]
impl PyTextOffset {
    #[new]
    #[pyo3(signature = (dx, dy, *, frame = "screen"))]
    fn new(dx: f64, dy: f64, frame: &str) -> PyResult<Self> {
        Ok(Self {
            native: core::text::TextOffset::new(dx, dy, offset_frame(frame)?)
                .map_err(native_error)?,
        })
    }

    #[getter]
    fn dx(&self) -> f64 {
        self.native.get_dx()
    }

    #[getter]
    fn dy(&self) -> f64 {
        self.native.get_dy()
    }

    #[getter]
    fn frame(&self) -> &'static str {
        offset_frame_name(self.native.get_frame())
    }

    #[pyo3(signature = (*, dx = omitted(), dy = omitted(), frame = omitted()),
        text_signature = "($self, *, dx=..., dy=..., frame=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        dx: Py<PyAny>,
        dy: Py<PyAny>,
        frame: Py<PyAny>,
    ) -> PyResult<Self> {
        let dx = &dx.into_bound(py);
        let dy = &dy.into_bound(py);
        let frame = &frame.into_bound(py);
        let dx = if is_omitted(dx) {
            self.native.get_dx()
        } else {
            dx.extract()?
        };
        let dy = if is_omitted(dy) {
            self.native.get_dy()
        } else {
            dy.extract()?
        };
        let frame = if is_omitted(frame) {
            self.native.get_frame()
        } else {
            offset_frame(frame.extract::<&str>()?)?
        };
        Ok(Self {
            native: core::text::TextOffset::new(dx, dy, frame).map_err(native_error)?,
        })
    }
}

#[pyclass(
    name = "TextBounds",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyTextBounds {
    pub(crate) native: core::text::TextBounds,
}

#[pymethods]
impl PyTextBounds {
    #[new]
    #[pyo3(signature = (*, max_width = None, max_height = None, max_lines = None))]
    fn new(
        max_width: Option<f64>,
        max_height: Option<f64>,
        max_lines: Option<usize>,
    ) -> PyResult<Self> {
        Ok(Self {
            native: core::text::TextBounds::new(max_width, max_height, max_lines)
                .map_err(native_error)?,
        })
    }

    #[getter]
    fn max_width(&self) -> Option<f64> {
        self.native.get_max_width()
    }

    #[getter]
    fn max_height(&self) -> Option<f64> {
        self.native.get_max_height()
    }

    #[getter]
    fn max_lines(&self) -> Option<usize> {
        self.native.get_max_lines()
    }

    #[pyo3(signature = (*, max_width = omitted(), max_height = omitted(), max_lines = omitted()),
        text_signature = "($self, *, max_width=..., max_height=..., max_lines=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        max_width: Py<PyAny>,
        max_height: Py<PyAny>,
        max_lines: Py<PyAny>,
    ) -> PyResult<Self> {
        let max_width = &max_width.into_bound(py);
        let max_height = &max_height.into_bound(py);
        let max_lines = &max_lines.into_bound(py);
        Self::new(
            if is_omitted(max_width) {
                self.native.get_max_width()
            } else {
                max_width.extract()?
            },
            if is_omitted(max_height) {
                self.native.get_max_height()
            } else {
                max_height.extract()?
            },
            if is_omitted(max_lines) {
                self.native.get_max_lines()
            } else {
                max_lines.extract()?
            },
        )
    }
}

/// Complete native request, with fourteen independently optional instructions.
#[pyclass(
    name = "TextLayout",
    module = "lichtung_plot.text",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyTextLayout {
    pub(crate) native: core::text::TextLayout,
}

#[pymethods]
impl PyTextLayout {
    #[new]
    #[pyo3(signature = (*, alignment = None, fit_priority = None, direction = None,
        rotation_mode = None, offset = None, bounds = None, wrapping = None, overlap = None,
        fit = None, orientation = None, anchor = None, overflow = None, visibility = None,
        frame = None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "each supported native layout instruction is an independent keyword"
    )]
    fn new(
        alignment: Option<&str>,
        fit_priority: Option<&str>,
        direction: Option<&str>,
        rotation_mode: Option<&str>,
        offset: Option<PyRef<'_, PyTextOffset>>,
        bounds: Option<PyRef<'_, PyTextBounds>>,
        wrapping: Option<&str>,
        overlap: Option<&str>,
        fit: Option<PyRef<'_, PyTextFit>>,
        orientation: Option<PyRef<'_, PyTextOrientation>>,
        anchor: Option<PyRef<'_, PyTextAnchor>>,
        overflow: Option<PyRef<'_, PyTextOverflow>>,
        visibility: Option<PyRef<'_, PyTextVisibility>>,
        frame: Option<PyRef<'_, PyTextFrame>>,
    ) -> PyResult<Self> {
        Ok(Self {
            native: build_layout(
                alignment.map(self::alignment).transpose()?,
                fit.map(|value| value.native),
                fit_priority.map(self::fit_priority).transpose()?,
                direction.map(self::direction).transpose()?,
                orientation.map(|value| value.native.clone()),
                rotation_mode.map(self::rotation_mode).transpose()?,
                anchor.map(|value| value.native),
                offset.map(|value| value.native),
                bounds.map(|value| value.native),
                wrapping.map(self::wrapping).transpose()?,
                overflow.map(|value| value.native.clone()),
                overlap.map(self::overlap).transpose()?,
                visibility.map(|value| value.native.clone()),
                frame.map(|value| value.native.clone()),
            ),
        })
    }

    #[getter]
    fn alignment(&self) -> Option<&'static str> {
        self.native.get_alignment().map(alignment_name)
    }

    #[getter]
    fn fit_priority(&self) -> Option<&'static str> {
        self.native.get_fit_priority().map(fit_priority_name)
    }

    #[getter]
    fn direction(&self) -> Option<&'static str> {
        self.native.get_direction().map(direction_name)
    }

    #[getter]
    fn rotation_mode(&self) -> Option<&'static str> {
        self.native.get_rotation_mode().map(rotation_mode_name)
    }

    #[getter]
    fn offset(&self) -> Option<PyTextOffset> {
        self.native
            .get_offset()
            .map(|native| PyTextOffset { native })
    }

    #[getter]
    fn bounds(&self) -> Option<PyTextBounds> {
        self.native
            .get_bounds()
            .map(|native| PyTextBounds { native })
    }

    #[getter]
    fn wrapping(&self) -> Option<&'static str> {
        self.native.get_wrapping().map(wrapping_name)
    }

    #[getter]
    fn overlap(&self) -> Option<&'static str> {
        self.native.get_overlap().map(overlap_name)
    }

    #[getter]
    fn fit(&self) -> Option<PyTextFit> {
        self.native.get_fit().map(|native| PyTextFit { native })
    }

    #[getter]
    fn orientation(&self) -> Option<PyTextOrientation> {
        self.native
            .get_orientation()
            .cloned()
            .map(|native| PyTextOrientation { native })
    }

    #[getter]
    fn anchor(&self) -> Option<PyTextAnchor> {
        self.native
            .get_anchor()
            .map(|native| PyTextAnchor { native })
    }

    #[getter]
    fn overflow(&self) -> Option<PyTextOverflow> {
        self.native
            .get_overflow()
            .cloned()
            .map(|native| PyTextOverflow { native })
    }

    #[getter]
    fn visibility(&self) -> Option<PyTextVisibility> {
        self.native
            .get_visibility()
            .cloned()
            .map(|native| PyTextVisibility { native })
    }

    #[getter]
    fn frame(&self) -> Option<PyTextFrame> {
        self.native
            .get_frame()
            .cloned()
            .map(|native| PyTextFrame { native })
    }

    #[pyo3(signature = (*, alignment = omitted(), fit_priority = omitted(), direction = omitted(),
        rotation_mode = omitted(), offset = omitted(), bounds = omitted(),
        wrapping = omitted(), overlap = omitted(), fit = omitted(), orientation = omitted(),
        anchor = omitted(), overflow = omitted(), visibility = omitted(), frame = omitted()),
        text_signature = "($self, *, alignment=..., fit_priority=..., direction=..., rotation_mode=..., offset=..., bounds=..., wrapping=..., overlap=..., fit=..., orientation=..., anchor=..., overflow=..., visibility=..., frame=...)")]
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "each supported native layout instruction is independently omissible"
    )]
    fn copy_with(
        &self,
        py: Python<'_>,
        alignment: Py<PyAny>,
        fit_priority: Py<PyAny>,
        direction: Py<PyAny>,
        rotation_mode: Py<PyAny>,
        offset: Py<PyAny>,
        bounds: Py<PyAny>,
        wrapping: Py<PyAny>,
        overlap: Py<PyAny>,
        fit: Py<PyAny>,
        orientation: Py<PyAny>,
        anchor: Py<PyAny>,
        overflow: Py<PyAny>,
        visibility: Py<PyAny>,
        frame: Py<PyAny>,
    ) -> PyResult<Self> {
        let alignment = &alignment.into_bound(py);
        let fit_priority = &fit_priority.into_bound(py);
        let direction = &direction.into_bound(py);
        let rotation_mode = &rotation_mode.into_bound(py);
        let offset = &offset.into_bound(py);
        let bounds = &bounds.into_bound(py);
        let wrapping = &wrapping.into_bound(py);
        let overlap = &overlap.into_bound(py);
        let fit = &fit.into_bound(py);
        let orientation = &orientation.into_bound(py);
        let anchor = &anchor.into_bound(py);
        let overflow = &overflow.into_bound(py);
        let visibility = &visibility.into_bound(py);
        let frame = &frame.into_bound(py);
        let alignment = optional_choice(alignment, self.native.get_alignment(), self::alignment)?;
        let fit_priority = optional_choice(
            fit_priority,
            self.native.get_fit_priority(),
            self::fit_priority,
        )?;
        let direction = optional_choice(direction, self.native.get_direction(), self::direction)?;
        let rotation_mode = optional_choice(
            rotation_mode,
            self.native.get_rotation_mode(),
            self::rotation_mode,
        )?;
        let offset = if is_omitted(offset) {
            self.native.get_offset()
        } else if offset.is_none() {
            None
        } else {
            Some(offset.extract::<PyRef<'_, PyTextOffset>>()?.native)
        };
        let bounds = if is_omitted(bounds) {
            self.native.get_bounds()
        } else if bounds.is_none() {
            None
        } else {
            Some(bounds.extract::<PyRef<'_, PyTextBounds>>()?.native)
        };
        let wrapping = optional_choice(wrapping, self.native.get_wrapping(), self::wrapping)?;
        let overlap = optional_choice(overlap, self.native.get_overlap(), self::overlap)?;
        let fit = if is_omitted(fit) {
            self.native.get_fit()
        } else {
            fit.extract::<Option<PyRef<'_, PyTextFit>>>()?
                .map(|value| value.native)
        };
        let orientation = if is_omitted(orientation) {
            self.native.get_orientation().cloned()
        } else {
            orientation
                .extract::<Option<PyRef<'_, PyTextOrientation>>>()?
                .map(|value| value.native.clone())
        };
        let anchor = if is_omitted(anchor) {
            self.native.get_anchor()
        } else {
            anchor
                .extract::<Option<PyRef<'_, PyTextAnchor>>>()?
                .map(|value| value.native)
        };
        let overflow = if is_omitted(overflow) {
            self.native.get_overflow().cloned()
        } else {
            overflow
                .extract::<Option<PyRef<'_, PyTextOverflow>>>()?
                .map(|value| value.native.clone())
        };
        let visibility = if is_omitted(visibility) {
            self.native.get_visibility().cloned()
        } else {
            visibility
                .extract::<Option<PyRef<'_, PyTextVisibility>>>()?
                .map(|value| value.native.clone())
        };
        let frame = if is_omitted(frame) {
            self.native.get_frame().cloned()
        } else {
            frame
                .extract::<Option<PyRef<'_, PyTextFrame>>>()?
                .map(|value| value.native.clone())
        };
        Ok(Self {
            native: build_layout(
                alignment,
                fit,
                fit_priority,
                direction,
                orientation,
                rotation_mode,
                anchor,
                offset,
                bounds,
                wrapping,
                overflow,
                overlap,
                visibility,
                frame,
            ),
        })
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one call-local reconstruction retains all fourteen native instructions"
)]
fn build_layout(
    alignment: Option<core::text::TextAlignment>,
    fit: Option<core::text::TextFit>,
    fit_priority: Option<core::text::TextFitPriority>,
    direction: Option<core::text::TextDirection>,
    orientation: Option<core::text::TextOrientation>,
    rotation_mode: Option<core::text::TextRotationMode>,
    anchor: Option<core::text::TextAnchor>,
    offset: Option<core::text::TextOffset>,
    bounds: Option<core::text::TextBounds>,
    wrapping: Option<core::text::TextWrapping>,
    overflow: Option<core::text::TextOverflow>,
    overlap: Option<core::text::TextOverlap>,
    visibility: Option<core::text::TextVisibility>,
    frame: Option<core::text::TextFrame>,
) -> core::text::TextLayout {
    let mut native = core::text::TextLayout::default();
    if let Some(value) = alignment {
        native = native.alignment(value);
    }
    if let Some(value) = fit {
        native = native.fit(value);
    }
    if let Some(value) = fit_priority {
        native = native.fit_priority(value);
    }
    if let Some(value) = direction {
        native = native.direction(value);
    }
    if let Some(value) = orientation {
        native = native.orientation(value);
    }
    if let Some(value) = rotation_mode {
        native = native.rotation_mode(value);
    }
    if let Some(value) = anchor {
        native = native.anchor(value);
    }
    if let Some(value) = offset {
        native = native.offset(value);
    }
    if let Some(value) = bounds {
        native = native.bounds(value);
    }
    if let Some(value) = wrapping {
        native = native.wrapping(value);
    }
    if let Some(value) = overflow {
        native = native.overflow(value);
    }
    if let Some(value) = overlap {
        native = native.overlap(value);
    }
    if let Some(value) = visibility {
        native = native.visibility(value);
    }
    if let Some(value) = frame {
        native = native.frame(value);
    }
    native
}

pub(super) fn register_components(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyFormulaBox>()?;
    m.add_class::<latex::PyLocalLatex>()?;
    m.add_class::<rich::PyTextRun>()?;
    m.add_class::<run_style::PyTextRunStyle>()?;
    m.add_class::<metrics::PyTextTarget>()?;
    m.add_class::<metrics::PyTextMetrics>()?;
    m.add_class::<metrics::PyTextLineMetrics>()?;
    m.add_class::<metrics::PyPathTextMetrics>()?;
    m.add_class::<metrics::PyPathTextUnit>()?;
    m.add_class::<PyTextFrame>()?;
    m.add_class::<PyLabelRepel>()?;
    m.add_class::<PyTextOffset>()?;
    m.add_class::<PyTextBounds>()?;
    m.add_class::<PyTextFit>()?;
    m.add_class::<PyTextRotation>()?;
    m.add_class::<PyDataCoordinate>()?;
    m.add_class::<PyDataPosition>()?;
    m.add_class::<PyTextOrientation>()?;
    m.add_class::<PyTextAnchor>()?;
    m.add_class::<PyTextEllipsis>()?;
    m.add_class::<PyTextOverflow>()?;
    m.add_class::<PyTextVisibility>()
}
