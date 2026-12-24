//! Complete native appearance values and immutable component derivation.

use lichtung_plot as core;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use super::{is_omitted, omitted};
use crate::native_error;

// Compile-time record plumbing only: every wrapper stores one native value and
// defaults for independent optional overrides come from the native constructor.
macro_rules! record_input {
    (coerce $child:ident $parse:ident, $value:expr) => {
        $parse($value)?
    };
    (borrow $child:ident, $value:expr) => {
        $value.native.clone()
    };
    (value $child:ident, $value:expr) => {
        $value.native
    };
    (color, $value:expr) => {
        crate::values::color_scales::extract_color_any($value)?
    };
    (opaque_color, $value:expr) => {
        crate::values::color_scales::extract_opaque_color_any($value)?
    };
    (alpha, $value:expr) => {
        crate::input::alpha_number($value)?
    };
    (scalar, $value:expr) => {
        $value
    };
    (optional $child:ident, $value:expr) => {
        $value.map(|value| value.native.clone())
    };
    (choice $parse:ident $name:ident, $value:expr) => {
        $parse($value)?
    };
    (optional_choice $parse:ident $name:ident, $value:expr) => {
        $value.map($parse).transpose()?
    };
}

macro_rules! record_read {
    (coerce $child:ident $parse:ident, $value:expr) => {
        $child {
            native: $value.clone(),
        }
    };
    (borrow $child:ident, $value:expr) => {
        $child {
            native: $value.clone(),
        }
    };
    (value $child:ident, $value:expr) => {
        $child { native: $value }
    };
    (color, $value:expr) => {
        PyColor { native: $value }
    };
    (opaque_color, $value:expr) => {
        PyOpaqueColor { native: $value }
    };
    (alpha, $value:expr) => {
        $value
    };
    (scalar, $value:expr) => {
        $value
    };
    (optional $child:ident, $value:expr) => {
        $value.cloned().map(|native| $child { native })
    };
    (choice $parse:ident $name:ident, $value:expr) => {
        $name($value)
    };
    (optional_choice $parse:ident $name:ident, $value:expr) => {
        $value.map($name)
    };
}

macro_rules! record_retain {
    (coerce $child:ident $parse:ident, $value:expr) => {
        $value.clone()
    };
    (borrow $child:ident, $value:expr) => {
        $value.clone()
    };
    (optional $child:ident, $value:expr) => {
        $value.cloned()
    };
    ($($kind:ident)+, $value:expr) => {
        $value
    };
}

macro_rules! record_extract {
    (coerce $child:ident $parse:ident, $value:expr) => {
        $parse($value)?
    };
    (borrow $child:ident, $value:expr) => {
        $value.extract::<PyRef<'_, $child>>()?.native.clone()
    };
    (value $child:ident, $value:expr) => {
        $value.extract::<PyRef<'_, $child>>()?.native
    };
    (color, $value:expr) => {
        crate::values::color_scales::extract_color_any($value)?
    };
    (opaque_color, $value:expr) => {
        crate::values::color_scales::extract_opaque_color_any($value)?
    };
    (alpha, $value:expr) => {
        crate::input::alpha_number($value)?
    };
    (scalar, $value:expr) => {
        $value.extract()?
    };
    (optional $child:ident, $value:expr) => {
        if $value.is_none() {
            None
        } else {
            Some($value.extract::<PyRef<'_, $child>>()?.native.clone())
        }
    };
    (choice $parse:ident $name:ident, $value:expr) => {
        $parse($value.extract::<&str>()?)?
    };
    (optional_choice $parse:ident $name:ident, $value:expr) => {
        $value.extract::<Option<&str>>()?.map($parse).transpose()?
    };
}

macro_rules! theme_record {
    (@extract $value:expr, [$($kind:ident)+], $reader:path) => { $reader($value)? };
    (@extract $value:expr, [$($kind:ident)+]) => { record_extract!($($kind)+, $value) };
    (@constructor $native:path, $custom:ident) => { $custom };
    (@constructor $native:path,) => { <$native>::new };
    (@copy batch, $original:expr, $py:ident, $native:path, , {
        $($field:ident $get:ident [$($kind:ident)+] $($reader_fn:path)?),+
    }) => {{
        $(
            let $field = &$field.into_bound($py);
            let $field = if is_omitted($field) {
                None
            } else {
                Some(theme_record!(@extract $field, [$($kind)+] $(, $reader_fn)?))
            };
        )+
        $original.clone().copy_with($($field),+).map_err(native_error)?
    }};
    (@copy , $original:expr, $py:ident, $native:path, $($custom:ident)?, {
        $($field:ident $get:ident [$($kind:ident)+] $($reader_fn:path)?),+
    }) => {{
        $(
            let $field = &$field.into_bound($py);
            let $field = if is_omitted($field) {
                record_retain!($($kind)+, $original.$get())
            } else {
                theme_record!(@extract $field, [$($kind)+] $(, $reader_fn)?)
            };
        )+
        theme_record!(@constructor $native, $($custom)?)($($field),+).map_err(native_error)?
    }};
    ($wrapper:ident, $name:literal, $native:path, $module:literal, {
        $($(#[from_py_with = $reader_fn:path])? $field:ident: $input:ty $(= $default:tt)? =>
            $get:ident ($output:ty) [$($kind:ident)+]),+ $(,)?
    } $(edit $edit:ident)? $(using $custom:ident)? $(default $extra:ident: $ty:ident => $reader:ident)?) => {
        #[pyclass(name = $name, module = $module, frozen, eq, skip_from_py_object)]
        #[derive(Clone, PartialEq)]
        pub(crate) struct $wrapper {
            pub(crate) native: $native,
        }

        #[pymethods]
        impl $wrapper {
            #[new]
            #[pyo3(signature = (*, $($field $(= $default)?),+ $(, $extra = None)?))]
            #[allow(
                clippy::too_many_arguments,
                clippy::fn_params_excessive_bools,
                reason = "complete native records name each independent keyword field"
            )]
            fn new($($(#[pyo3(from_py_with = $reader_fn)])? $field: $input),+ $(, $extra: Option<PyRef<'_, $ty>>)?) -> PyResult<Self> {
                let native = theme_record!(@constructor $native, $($custom)?)($(record_input!($($kind)+, $field)),+)
                    .map_err(native_error)?;
                $(let native = match $extra {
                    Some(value) => native.$extra(value.native.clone()).map_err(native_error)?,
                    None => native,
                };)?
                Ok(Self { native })
            }

            $(
                #[getter]
                fn $extra(&self) -> $ty {
                    $ty { native: self.native.$reader().clone() }
                }
            )?

            $(
                #[getter]
                fn $field(&self) -> $output {
                    record_read!($($kind)+, self.native.$get())
                }
            )+

            #[pyo3(signature = (*, $($field = omitted()),+ $(, $extra = omitted())?))]
            #[allow(
                clippy::too_many_arguments,
                reason = "complete native record fields are independently omissible"
            )]
            fn copy_with(&self, py: Python<'_>, $($field: Py<PyAny>),+ $(, $extra: Py<PyAny>)?) -> PyResult<Self> {
                let native = theme_record!(@copy $($edit)?, self.native, py, $native, $($custom)?, {
                    $($field $get [$($kind)+] $($reader_fn)?),+
                });
                $(
                    let value = $extra.into_bound(py);
                    let native = native.$extra(if is_omitted(&value) {
                        self.native.$reader().clone()
                    } else {
                        value.extract::<PyRef<'_, $ty>>()?.native.clone()
                    }).map_err(native_error)?;
                )?
                Ok(Self { native })
            }
        }
    };
}

mod chrome;
mod length;
pub(crate) use length::{parse_insets, PyInsets};
mod marks;
mod paint;
mod scales;

use chrome::{PyAxisTheme, PyCompositionTheme, PyLegendTheme};
use marks::{PyAnnotationTheme, PyMarkTheme};
pub(super) use paint::{PyOutlineTheme, PyPointOutlineTheme};
use scales::PyColorScales;
pub(super) use scales::{PyDivergingGradient, PyQualitativePalette, PySequentialGradient};

#[pyclass(
    name = "Color",
    module = "lichtung_plot",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyColor {
    pub(crate) native: core::Color,
}

#[pymethods]
impl PyColor {
    #[new]
    #[pyo3(signature = (red, green, blue, *, alpha = 1.0))]
    fn new(
        red: u8,
        green: u8,
        blue: u8,
        #[pyo3(from_py_with = crate::input::alpha_number)] alpha: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: core::Color::rgba(red, green, blue, alpha).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn hex(value: &str) -> PyResult<Self> {
        Ok(Self {
            native: core::Color::hex(value).map_err(native_error)?,
        })
    }

    /// Look up a vetted static opaque named color with an explicit namespace prefix.
    ///
    /// Accepted namespaces (no cross-catalog fallback):
    /// - `"css:<name>"`: 148 W3C CSS Color 4 named colors, ASCII case-insensitive (e.g. `"css:steelblue"`).
    /// - `"xkcd:<name>"`: 949 exact-spelling XKCD survey names (e.g. `"xkcd:sky blue"`).
    /// - `"crayon:<name>"`: 120 exact-spelling Seaborn/Crayola crayon names (e.g. `"crayon:Green"`).
    #[staticmethod]
    fn named(spec: &str) -> PyResult<Self> {
        Ok(Self {
            native: core::Color::named(spec).map_err(native_error)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (space, components, *, alpha = 1.0, gamut = "reduce_chroma"))]
    fn from_components(
        space: &str,
        components: [f64; 3],
        #[pyo3(from_py_with = crate::input::alpha_number)] alpha: f64,
        gamut: &str,
    ) -> PyResult<Self> {
        let sp = core::scales::ColorSpace::parse(space).map_err(native_error)?;
        let gp = core::scales::GamutPolicy::parse(gamut).map_err(native_error)?;
        Ok(Self {
            native: core::Color::from_components(sp, components, alpha, gp)
                .map_err(native_error)?,
        })
    }

    fn components(&self, space: &str) -> PyResult<(f64, f64, f64)> {
        let sp = core::scales::ColorSpace::parse(space).map_err(native_error)?;
        let [a, b, c] = self.native.components(sp).map_err(native_error)?;
        Ok((a, b, c))
    }

    #[pyo3(signature = (other, t, *, space = "oklab", hue_direction = "shorter", gamut = "reduce_chroma"))]
    fn mix(
        &self,
        other: &PyColor,
        t: f64,
        space: &str,
        hue_direction: &str,
        gamut: &str,
    ) -> PyResult<Self> {
        let sp = core::scales::ColorSpace::parse(space).map_err(native_error)?;
        let hd = core::scales::HueDirection::parse(hue_direction).map_err(native_error)?;
        let gp = core::scales::GamutPolicy::parse(gamut).map_err(native_error)?;
        Ok(Self {
            native: self
                .native
                .mix_with(other.native, t, sp, hd, gp)
                .map_err(native_error)?,
        })
    }

    fn desaturate(&self, proportion: f64) -> PyResult<Self> {
        Ok(Self {
            native: self.native.desaturate(proportion).map_err(native_error)?,
        })
    }

    fn saturate(&self, factor: f64) -> PyResult<Self> {
        Ok(Self {
            native: self.native.saturate(factor).map_err(native_error)?,
        })
    }

    #[getter]
    fn red(&self) -> u8 {
        self.native.red()
    }

    #[getter]
    fn green(&self) -> u8 {
        self.native.green()
    }

    #[getter]
    fn blue(&self) -> u8 {
        self.native.blue()
    }

    #[getter]
    fn alpha(&self) -> f64 {
        self.native.get_alpha()
    }

    #[pyo3(signature = (*, red = omitted(), green = omitted(), blue = omitted(), alpha = omitted()),
        text_signature = "($self, *, red=..., green=..., blue=..., alpha=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        red: Py<PyAny>,
        green: Py<PyAny>,
        blue: Py<PyAny>,
        alpha: Py<PyAny>,
    ) -> PyResult<Self> {
        let red = &red.into_bound(py);
        let green = &green.into_bound(py);
        let blue = &blue.into_bound(py);
        let alpha = &alpha.into_bound(py);
        Self::new(
            if is_omitted(red) {
                self.native.red()
            } else {
                red.extract()?
            },
            if is_omitted(green) {
                self.native.green()
            } else {
                green.extract()?
            },
            if is_omitted(blue) {
                self.native.blue()
            } else {
                blue.extract()?
            },
            if is_omitted(alpha) {
                self.native.get_alpha()
            } else {
                crate::input::alpha_number(alpha)?
            },
        )
    }
}

#[pyclass(
    name = "OpaqueColor",
    module = "lichtung_plot.style",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyOpaqueColor {
    pub(crate) native: core::style::OpaqueColor,
}

#[pymethods]
impl PyOpaqueColor {
    #[new]
    fn new(red: u8, green: u8, blue: u8) -> Self {
        Self {
            native: core::style::OpaqueColor::rgb(red, green, blue),
        }
    }

    #[staticmethod]
    fn hex(value: &str) -> PyResult<Self> {
        Ok(Self {
            native: core::style::OpaqueColor::hex(value).map_err(native_error)?,
        })
    }

    /// Look up a vetted static opaque named color with an explicit namespace prefix.
    ///
    /// Accepted namespaces (no cross-catalog fallback):
    /// - `"css:<name>"`: 148 W3C CSS Color 4 named colors, ASCII case-insensitive (e.g. `"css:steelblue"`).
    /// - `"xkcd:<name>"`: 949 exact-spelling XKCD survey names (e.g. `"xkcd:sky blue"`).
    /// - `"crayon:<name>"`: 120 exact-spelling Seaborn/Crayola crayon names (e.g. `"crayon:Green"`).
    #[staticmethod]
    fn named(spec: &str) -> PyResult<Self> {
        Ok(Self {
            native: core::style::OpaqueColor::named(spec).map_err(native_error)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (space, components, *, gamut = "reduce_chroma"))]
    fn from_components(space: &str, components: [f64; 3], gamut: &str) -> PyResult<Self> {
        let sp = core::scales::ColorSpace::parse(space).map_err(native_error)?;
        let gp = core::scales::GamutPolicy::parse(gamut).map_err(native_error)?;
        Ok(Self {
            native: core::style::OpaqueColor::from_components(sp, components, gp)
                .map_err(native_error)?,
        })
    }

    fn components(&self, space: &str) -> PyResult<(f64, f64, f64)> {
        let sp = core::scales::ColorSpace::parse(space).map_err(native_error)?;
        let [a, b, c] = self.native.components(sp).map_err(native_error)?;
        Ok((a, b, c))
    }

    #[pyo3(signature = (other, t, *, space = "oklab", hue_direction = "shorter", gamut = "reduce_chroma"))]
    fn mix(
        &self,
        other: &PyOpaqueColor,
        t: f64,
        space: &str,
        hue_direction: &str,
        gamut: &str,
    ) -> PyResult<Self> {
        let sp = core::scales::ColorSpace::parse(space).map_err(native_error)?;
        let hd = core::scales::HueDirection::parse(hue_direction).map_err(native_error)?;
        let gp = core::scales::GamutPolicy::parse(gamut).map_err(native_error)?;
        Ok(Self {
            native: self
                .native
                .mix_with(other.native, t, sp, hd, gp)
                .map_err(native_error)?,
        })
    }

    fn desaturate(&self, proportion: f64) -> PyResult<Self> {
        Ok(Self {
            native: self.native.desaturate(proportion).map_err(native_error)?,
        })
    }

    fn saturate(&self, factor: f64) -> PyResult<Self> {
        Ok(Self {
            native: self.native.saturate(factor).map_err(native_error)?,
        })
    }

    #[getter]
    fn red(&self) -> u8 {
        self.native.red()
    }

    #[getter]
    fn green(&self) -> u8 {
        self.native.green()
    }

    #[getter]
    fn blue(&self) -> u8 {
        self.native.blue()
    }

    #[pyo3(signature = (*, red = omitted(), green = omitted(), blue = omitted()),
        text_signature = "($self, *, red=..., green=..., blue=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        red: Py<PyAny>,
        green: Py<PyAny>,
        blue: Py<PyAny>,
    ) -> PyResult<Self> {
        let red = &red.into_bound(py);
        let green = &green.into_bound(py);
        let blue = &blue.into_bound(py);
        Ok(Self::new(
            if is_omitted(red) {
                self.native.red()
            } else {
                red.extract()?
            },
            if is_omitted(green) {
                self.native.green()
            } else {
                green.extract()?
            },
            if is_omitted(blue) {
                self.native.blue()
            } else {
                blue.extract()?
            },
        ))
    }
}

#[pyclass(
    name = "RelativeSpacing",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyRelativeSpacing {
    pub(crate) native: core::layout::RelativeSpacing,
}

#[pymethods]
impl PyRelativeSpacing {
    #[new]
    fn new(#[pyo3(from_py_with = crate::input::numeric_argument)] value: f64) -> PyResult<Self> {
        Ok(Self {
            native: core::layout::RelativeSpacing::new(value).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn ratio(
        #[pyo3(from_py_with = crate::input::numeric_argument)] numerator: u32,
        #[pyo3(from_py_with = crate::input::numeric_argument)] denominator: u32,
    ) -> PyResult<Self> {
        Ok(Self {
            native: core::layout::RelativeSpacing::ratio(numerator, denominator)
                .map_err(native_error)?,
        })
    }

    /// Nearest binary64 inspection, not the exact rational identity.
    #[getter]
    fn value(&self) -> f64 {
        self.native.as_f64()
    }

    #[pyo3(signature = (*, value = omitted()),
        text_signature = "($self, *, value=...)")]
    fn copy_with(&self, py: Python<'_>, value: Py<PyAny>) -> PyResult<Self> {
        let value = &value.into_bound(py);
        if is_omitted(value) {
            Ok(self.clone())
        } else {
            Self::new(crate::input::numeric_argument(value)?)
        }
    }
}

pub(super) fn text_weight(value: &str) -> PyResult<core::text::TextWeight> {
    match value {
        "normal" => Ok(core::text::TextWeight::Normal),
        "semibold" => Ok(core::text::TextWeight::Semibold),
        "bold" => Ok(core::text::TextWeight::Bold),
        _ => Err(PyValueError::new_err(
            "weight must be 'normal', 'semibold', or 'bold'",
        )),
    }
}

pub(super) fn text_weight_name(value: core::text::TextWeight) -> &'static str {
    match value {
        core::text::TextWeight::Normal => "normal",
        core::text::TextWeight::Semibold => "semibold",
        core::text::TextWeight::Bold => "bold",
    }
}

#[pyclass(
    name = "TextTheme",
    module = "lichtung_plot.theme",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyTextTheme {
    pub(crate) native: core::theme::TextTheme,
}

#[pymethods]
impl PyTextTheme {
    #[new]
    #[pyo3(signature = (*, family, color, font_size, weight, line_height))]
    fn new(
        family: &Bound<'_, PyAny>,
        color: &Bound<'_, PyAny>,
        font_size: f64,
        weight: &str,
        line_height: f64,
    ) -> PyResult<Self> {
        let native_stack = super::font::font_stack(family)?;
        let native_color = super::color_scales::extract_color_any(color)?;
        Ok(Self {
            native: core::theme::TextTheme::new(
                native_stack,
                native_color,
                font_size,
                text_weight(weight)?,
                line_height,
            )
            .map_err(native_error)?,
        })
    }

    #[getter]
    fn family(&self) -> Vec<String> {
        self.native
            .get_stack()
            .families()
            .iter()
            .map(core::text::FontFamily::selection)
            .collect()
    }

    #[getter]
    fn color(&self) -> PyColor {
        PyColor {
            native: self.native.get_color(),
        }
    }

    #[getter]
    fn font_size(&self) -> f64 {
        self.native.get_font_size()
    }

    #[getter]
    fn weight(&self) -> &'static str {
        text_weight_name(self.native.get_weight())
    }

    #[getter]
    fn line_height(&self) -> f64 {
        self.native.get_line_height()
    }

    #[pyo3(signature = (*, family = omitted(), color = omitted(), font_size = omitted(), weight = omitted(), line_height = omitted()),
        text_signature = "($self, *, family=..., color=..., font_size=..., weight=..., line_height=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        family: Py<PyAny>,
        color: Py<PyAny>,
        font_size: Py<PyAny>,
        weight: Py<PyAny>,
        line_height: Py<PyAny>,
    ) -> PyResult<Self> {
        let family = &family.into_bound(py);
        let color = &color.into_bound(py);
        let font_size = &font_size.into_bound(py);
        let weight = &weight.into_bound(py);
        let line_height = &line_height.into_bound(py);
        let stack = if is_omitted(family) {
            self.native.get_stack().clone()
        } else {
            super::font::font_stack(family)?
        };
        let color = if is_omitted(color) {
            self.native.get_color()
        } else {
            super::color_scales::extract_color_any(color)?
        };
        let font_size = if is_omitted(font_size) {
            self.native.get_font_size()
        } else {
            font_size.extract()?
        };
        let weight = if is_omitted(weight) {
            self.native.get_weight()
        } else {
            text_weight(weight.extract::<&str>()?)?
        };
        let line_height = if is_omitted(line_height) {
            self.native.get_line_height()
        } else {
            line_height.extract()?
        };
        Ok(Self {
            native: core::theme::TextTheme::new(stack, color, font_size, weight, line_height)
                .map_err(native_error)?,
        })
    }
}

macro_rules! text_roles {
    ($wrapper:ident, $name:literal, $native:ident,
        {$($field:ident: $child:ident => $get:ident),+ $(,)?}
        $(default $extra:ident: $ty:ident => $reader:ident)?) => {
        theme_record!($wrapper, $name, core::theme::$native, "lichtung_plot.theme", {
            $($field: PyRef<'_, $child> => $get ($child) [borrow $child]),+
        } $(default $extra: $ty => $reader)?);
    };
}

text_roles!(PyRootTextRoles, "RootTextRoles", RootTextRoles, {
    title: PyTextTheme => get_title,
    subtitle: PyTextTheme => get_subtitle,
    caption: PyTextTheme => get_caption,
});
text_roles!(PyAxisTextRoles, "AxisTextRoles", AxisTextRoles, {
    axis_title: PyTextTheme => get_axis_title,
    tick_label: PyTextTheme => get_tick_label,
});
text_roles!(PyGuideTextRoles, "GuideTextRoles", GuideTextRoles, {
    legend_title: PyTextTheme => get_legend_title,
    legend_label: PyTextTheme => get_legend_label,
});
text_roles!(PyCompositionTextRoles, "CompositionTextRoles", CompositionTextRoles, {
    facet_header: PyTextTheme => get_facet_header,
    composition_header: PyTextTheme => get_composition_header,
    text_panel_title: PyTextTheme => get_text_panel_title,
    body: PyTextTheme => get_body,
});
text_roles!(PyContrastTextRoles, "ContrastTextRoles", ContrastTextRoles, {
    light: PyTextTheme => get_light,
    dark: PyTextTheme => get_dark,
});
text_roles!(PyAnnotationTextRoles, "AnnotationTextRoles", AnnotationTextRoles, {
    significance_label: PyTextTheme => get_significance_label,
    estimate_detail: PyTextTheme => get_estimate_detail,
    waterfall_total: PyTextTheme => get_waterfall_total,
    point_layer_label: PyTextTheme => get_point_layer_label,
    panel_text: PyTextTheme => get_panel_text,
    contrast: PyContrastTextRoles => get_contrast,
} default panel_tag: PyTextTheme => get_panel_tag);
text_roles!(PyTypographyTheme, "TypographyTheme", TypographyTheme, {
    root: PyRootTextRoles => get_root,
    axes: PyAxisTextRoles => get_axes,
    guides: PyGuideTextRoles => get_guides,
    composition: PyCompositionTextRoles => get_composition,
    annotations: PyAnnotationTextRoles => get_annotations,
});

#[pyclass(
    name = "SurfaceTheme",
    module = "lichtung_plot.theme",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PySurfaceTheme {
    pub(crate) native: core::theme::SurfaceTheme,
}

#[pymethods]
impl PySurfaceTheme {
    #[new]
    #[pyo3(signature = (*, canvas_root, plot_panel))]
    fn new(canvas_root: &Bound<'_, PyAny>, plot_panel: &Bound<'_, PyAny>) -> PyResult<Self> {
        let native_canvas_root = super::color_scales::extract_color_any(canvas_root)?;
        let native_plot_panel = super::color_scales::extract_color_any(plot_panel)?;
        Ok(Self {
            native: core::theme::SurfaceTheme::new(native_canvas_root, native_plot_panel)
                .map_err(native_error)?,
        })
    }

    #[getter]
    fn canvas_root(&self) -> PyColor {
        PyColor {
            native: self.native.get_canvas_root(),
        }
    }

    #[getter]
    fn plot_panel(&self) -> PyColor {
        PyColor {
            native: self.native.get_plot_panel(),
        }
    }

    #[pyo3(signature = (*, canvas_root = omitted(), plot_panel = omitted()),
        text_signature = "($self, *, canvas_root=..., plot_panel=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        canvas_root: Py<PyAny>,
        plot_panel: Py<PyAny>,
    ) -> PyResult<Self> {
        let canvas_root = &canvas_root.into_bound(py);
        let plot_panel = &plot_panel.into_bound(py);
        let canvas_root = if is_omitted(canvas_root) {
            self.native.get_canvas_root()
        } else {
            super::color_scales::extract_color_any(canvas_root)?
        };
        let plot_panel = if is_omitted(plot_panel) {
            self.native.get_plot_panel()
        } else {
            super::color_scales::extract_color_any(plot_panel)?
        };
        Ok(Self {
            native: core::theme::SurfaceTheme::new(canvas_root, plot_panel)
                .map_err(native_error)?,
        })
    }
}

/// Complete native Theme. All eight components are retained, never mirrored.
#[pyclass(
    name = "Theme",
    module = "lichtung_plot",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyTheme {
    pub(crate) native: core::Theme,
}

impl PyTheme {
    /// Capture the Python construction default before binding any new source.
    pub(crate) fn capture_default(py: Python<'_>) -> PyResult<Option<core::Theme>> {
        let value = py
            .import("lichtung_plot._theme_context")?
            .getattr("current")?
            .call0()?;
        Ok(value
            .extract::<Option<PyRef<'_, Self>>>()?
            .map(|theme| theme.native.clone()))
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "all eight complete Theme components are independently omissible"
    )]
    fn derive(
        original: &core::Theme,
        typography: &Bound<'_, PyAny>,
        surfaces: &Bound<'_, PyAny>,
        axes: &Bound<'_, PyAny>,
        legend: &Bound<'_, PyAny>,
        composition: &Bound<'_, PyAny>,
        marks: &Bound<'_, PyAny>,
        annotations: &Bound<'_, PyAny>,
        color_scales: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let mut builder = original.customize();
        if !is_omitted(typography) {
            builder = builder.typography(
                typography
                    .extract::<PyRef<'_, PyTypographyTheme>>()?
                    .native
                    .clone(),
            );
        }
        if !is_omitted(surfaces) {
            builder = builder.surfaces(
                surfaces
                    .extract::<PyRef<'_, PySurfaceTheme>>()?
                    .native
                    .clone(),
            );
        }
        if !is_omitted(axes) {
            builder = builder.axes(axes.extract::<PyRef<'_, PyAxisTheme>>()?.native.clone());
        }
        if !is_omitted(legend) {
            builder = builder.legend(legend.extract::<PyRef<'_, PyLegendTheme>>()?.native.clone());
        }
        if !is_omitted(composition) {
            builder = builder.composition(
                composition
                    .extract::<PyRef<'_, PyCompositionTheme>>()?
                    .native
                    .clone(),
            );
        }
        if !is_omitted(marks) {
            builder = builder.marks(marks.extract::<PyRef<'_, PyMarkTheme>>()?.native.clone());
        }
        if !is_omitted(annotations) {
            builder = builder.annotations(
                annotations
                    .extract::<PyRef<'_, PyAnnotationTheme>>()?
                    .native
                    .clone(),
            );
        }
        if !is_omitted(color_scales) {
            builder = builder.color_scales(
                color_scales
                    .extract::<PyRef<'_, PyColorScales>>()?
                    .native
                    .clone(),
            );
        }
        Ok(Self {
            native: builder.build().map_err(native_error)?,
        })
    }
}

#[pymethods]
impl PyTheme {
    /// Capture this complete Theme without resolving its fonts or layout.
    #[pyo3(signature=(*,cancel=None))]
    fn get_recipe(
        &self,
        py: Python<'_>,
        cancel: Option<PyRef<'_, crate::operation::PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let native = self.native.clone();
        crate::callbacks::with_operation(
            py,
            Vec::new(),
            None,
            crate::operation::options(cancel),
            move |operation| native.get_recipe_with_operation(operation),
        )
        .map(|native| crate::recipe::PyRecipe { native })
    }

    /// Write a Theme declaration and return that same Recipe.
    #[pyo3(signature=(path,*,cancel=None))]
    fn recipe(
        &self,
        path: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, crate::operation::PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let native = self.native.clone();
        let native_path = path.extract::<std::path::PathBuf>()?;
        crate::callbacks::with_operation(
            path.py(),
            Vec::new(),
            None,
            crate::operation::options(cancel),
            move |operation| native.recipe_with_operation(native_path, operation),
        )
        .map(|native| crate::recipe::PyRecipe { native })
    }

    /// Create a standard Python context manager for construction defaults.
    #[staticmethod]
    fn context(py: Python<'_>, theme: Py<PyTheme>) -> PyResult<Py<PyAny>> {
        Ok(py
            .import("lichtung_plot._theme_context")?
            .getattr("context")?
            .call1((theme,))?
            .unbind())
    }

    /// Set one ordered preference list in every native text role.
    fn with_font_family(&self, family: &Bound<'_, PyAny>) -> PyResult<Self> {
        let stack = super::font::font_stack(family)?;
        Ok(Self {
            native: self
                .native
                .customize()
                .font_stack(stack)
                .and_then(core::theme::ThemeBuilder::build)
                .map_err(native_error)?,
        })
    }

    /// Start with publication appearance and replace supplied complete components.
    #[new]
    #[pyo3(signature = (*, typography = omitted(), surfaces = omitted(), axes = omitted(),
        legend = omitted(), composition = omitted(), marks = omitted(),
        annotations = omitted(), color_scales = omitted()),
        text_signature = "(*, typography=..., surfaces=..., axes=..., legend=..., composition=..., marks=..., annotations=..., color_scales=...)")]
    #[allow(
        clippy::too_many_arguments,
        reason = "all eight complete Theme components are independent keywords"
    )]
    fn new(
        py: Python<'_>,
        typography: Py<PyAny>,
        surfaces: Py<PyAny>,
        axes: Py<PyAny>,
        legend: Py<PyAny>,
        composition: Py<PyAny>,
        marks: Py<PyAny>,
        annotations: Py<PyAny>,
        color_scales: Py<PyAny>,
    ) -> PyResult<Self> {
        let typography = &typography.into_bound(py);
        let surfaces = &surfaces.into_bound(py);
        let axes = &axes.into_bound(py);
        let legend = &legend.into_bound(py);
        let composition = &composition.into_bound(py);
        let marks = &marks.into_bound(py);
        let annotations = &annotations.into_bound(py);
        let color_scales = &color_scales.into_bound(py);
        Self::derive(
            &core::Theme::publication(),
            typography,
            surfaces,
            axes,
            legend,
            composition,
            marks,
            annotations,
            color_scales,
        )
    }

    #[staticmethod]
    fn publication() -> Self {
        Self {
            native: core::Theme::publication(),
        }
    }

    #[staticmethod]
    fn nature() -> Self {
        Self {
            native: core::Theme::nature(),
        }
    }

    #[staticmethod]
    fn science() -> Self {
        Self {
            native: core::Theme::science(),
        }
    }

    #[staticmethod]
    fn chi() -> Self {
        Self {
            native: core::Theme::chi(),
        }
    }

    /// Choose text and mark sizes for the intended reading distance.
    fn for_reading(&self, context: &str) -> PyResult<Self> {
        use core::theme::ReadingContext;
        let context = match context {
            "paper" => ReadingContext::Paper,
            "screen" => ReadingContext::Screen,
            "presentation" => ReadingContext::Presentation,
            "poster" => ReadingContext::Poster,
            _ => {
                return Err(PyValueError::new_err(
                    "reading context must be paper, screen, presentation or poster",
                ))
            }
        };
        Ok(Self {
            native: self.native.for_reading(context).map_err(native_error)?,
        })
    }

    #[getter]
    fn typography(&self) -> PyTypographyTheme {
        PyTypographyTheme {
            native: self.native.typography().clone(),
        }
    }

    #[getter]
    fn surfaces(&self) -> PySurfaceTheme {
        PySurfaceTheme {
            native: self.native.surfaces().clone(),
        }
    }

    #[getter]
    fn axes(&self) -> PyAxisTheme {
        PyAxisTheme {
            native: self.native.axes().clone(),
        }
    }

    #[getter]
    fn legend(&self) -> PyLegendTheme {
        PyLegendTheme {
            native: self.native.legend().clone(),
        }
    }

    #[getter]
    fn composition(&self) -> PyCompositionTheme {
        PyCompositionTheme {
            native: self.native.composition().clone(),
        }
    }

    #[getter]
    fn marks(&self) -> PyMarkTheme {
        PyMarkTheme {
            native: self.native.marks().clone(),
        }
    }

    #[getter]
    fn annotations(&self) -> PyAnnotationTheme {
        PyAnnotationTheme {
            native: self.native.annotations().clone(),
        }
    }

    #[getter]
    fn color_scales(&self) -> PyColorScales {
        PyColorScales {
            native: self.native.color_scales().clone(),
        }
    }

    #[pyo3(signature = (*, typography = omitted(), surfaces = omitted(), axes = omitted(),
        legend = omitted(), composition = omitted(), marks = omitted(),
        annotations = omitted(), color_scales = omitted()),
        text_signature = "($self, *, typography=..., surfaces=..., axes=..., legend=..., composition=..., marks=..., annotations=..., color_scales=...)")]
    #[allow(
        clippy::too_many_arguments,
        reason = "all eight complete Theme components are independently omissible"
    )]
    fn copy_with(
        &self,
        py: Python<'_>,
        typography: Py<PyAny>,
        surfaces: Py<PyAny>,
        axes: Py<PyAny>,
        legend: Py<PyAny>,
        composition: Py<PyAny>,
        marks: Py<PyAny>,
        annotations: Py<PyAny>,
        color_scales: Py<PyAny>,
    ) -> PyResult<Self> {
        let typography = &typography.into_bound(py);
        let surfaces = &surfaces.into_bound(py);
        let axes = &axes.into_bound(py);
        let legend = &legend.into_bound(py);
        let composition = &composition.into_bound(py);
        let marks = &marks.into_bound(py);
        let annotations = &annotations.into_bound(py);
        let color_scales = &color_scales.into_bound(py);
        Self::derive(
            &self.native,
            typography,
            surfaces,
            axes,
            legend,
            composition,
            marks,
            annotations,
            color_scales,
        )
    }
}

pub(super) fn register_components(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyColor>()?;
    m.add_class::<PyOpaqueColor>()?;
    m.add_class::<PyRelativeSpacing>()?;
    m.add_class::<PyRootTextRoles>()?;
    m.add_class::<PyAxisTextRoles>()?;
    m.add_class::<PyGuideTextRoles>()?;
    m.add_class::<PyCompositionTextRoles>()?;
    m.add_class::<PyContrastTextRoles>()?;
    m.add_class::<PyAnnotationTextRoles>()?;
    m.add_class::<PyTypographyTheme>()?;
    m.add_class::<PySurfaceTheme>()?;
    length::register(m)?;
    chrome::register(m)?;
    paint::register(m)?;
    marks::register(m)?;
    scales::register(m)
}
