//! Python bindings for `02` scientific object model, `ColorChannel`,
//! `ElementSelection`, `MemberKey`, `ElementInfo`, `ElementProperties` (53 fields),
//! atomic batch edit decoding, and exact same-frame `PickFrame` picking.

use lichtung_plot as core;
use lichtung_plot::{
    coordinates::{AxisRef, DataClip, Transform2D},
    data::{GroupDimensionRef, GroupKey, RawKey},
    elements::{
        DomainUse, DrawnElement, ElementAttachment, ElementEdit, ElementEditField, ElementInfo,
        ElementProperties, ElementQuery, ElementRef, ElementRole, ElementSelection, ElementSide,
        ElementSnapshot, FrameId, GeometryKind, Hit, LayerAnchor, LayerKey, LayerOrder, LayerSlot,
        MemberKey, MemberKeyValue, MemberKind, Overlay, PickFrame, PickedElement, PickedPart,
        RepeatBase, ViewTarget,
    },
    scales::ColorChannel,
    style::{
        BlendMode, FillRule, Isolation, LineCap, LineJoin, Paint, PathEffect, Stroke, StyleOverride,
    },
    text::TextWeight,
};
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::{PyBool, PyByteArray, PyBytes, PyDict, PyFloat, PyInt, PyString, PyTuple},
    PyTraverseError, PyVisit,
};

use super::{
    alpha::PyAlphaEncoding,
    data::{
        access::{
            layer_slot_object, PyDataRoleInfo, PyElementRef, PyFacetCell, PyGroupKey, PyLayer,
            PyPanelPath, PyPanelSelection,
        },
        capture_key, enum_member, enum_value, key_object, PyCategoryValues, PyNumericValues,
    },
    elements::{
        extract_line_pattern, extract_paint, extract_point_shape, extract_stroke_override,
        PyArrowStyle, PyDataClip, PyElement, PyLinePattern, PyPaint, PyPathEffect, PyPointShape,
        PyStroke, PyTransform2D,
    },
    guides::PyGuideHit,
    layout_report::PyRect,
    numeric::coords::{PyAxisRef, PyInverse2D, PySizeScale, PyWidthScale},
    placement::{parse_anchor, PyAnchor},
    policy::PySignificanceMarkStyle,
    table::PyCellHit,
    text::{PyText, PyTextLayout},
    theme::{PyColor, PyTextTheme},
};
use crate::{callbacks, input::numeric_argument, native_error, output::PyOutput};

const DATA: &str = "lichtung_plot.data";
const ELEMENTS: &str = "lichtung_plot.elements";

fn parse_color_or_hex(value: &Bound<'_, PyAny>) -> PyResult<core::Color> {
    super::color_scales::extract_color_any(value)
}

fn parse_paint_or_hex(value: &Bound<'_, PyAny>) -> PyResult<Paint> {
    if let Ok(p) = value.extract::<PyRef<'_, PyPaint>>() {
        return Ok(p.native.clone());
    }
    if let Ok(c) = parse_color_or_hex(value) {
        return Ok(Paint::Solid(c));
    }
    extract_paint(value)
}

fn parse_paint_override(value: &Bound<'_, PyAny>) -> PyResult<StyleOverride<Paint>> {
    if value.is_none() {
        return Ok(StyleOverride::Inherited);
    }
    if let Ok(b) = value.cast::<PyBool>() {
        return if b.is_true() {
            Err(PyValueError::new_err(
                "fill accepts Paint, Color, hex string, False (disable), or None (inherit)",
            ))
        } else {
            Ok(StyleOverride::Disabled)
        };
    }
    Ok(StyleOverride::Set(parse_paint_or_hex(value)?))
}

pub(crate) fn role_enum_object(py: Python<'_>, role: ElementRole) -> PyResult<Py<PyAny>> {
    enum_member(py, ELEMENTS, "ElementRole", role.as_str())
}

pub(crate) fn parse_role_enum(value: &Bound<'_, PyAny>) -> PyResult<ElementRole> {
    let name = enum_value(value, ELEMENTS, "ElementRole")?;
    ElementRole::from_name(&name)
        .ok_or_else(|| PyTypeError::new_err(format!("unsupported ElementRole {name:?}")))
}

pub(crate) fn side_enum_object(py: Python<'_>, side: Option<ElementSide>) -> PyResult<Py<PyAny>> {
    match side {
        Some(s) => enum_member(py, ELEMENTS, "ElementSide", s.as_str()),
        None => Ok(py.None()),
    }
}

pub(crate) fn parse_side_enum(value: &Bound<'_, PyAny>) -> PyResult<ElementSide> {
    let name = enum_value(value, ELEMENTS, "ElementSide")?;
    ElementSide::from_name(&name)
        .ok_or_else(|| PyTypeError::new_err(format!("unsupported ElementSide {name:?}")))
}

fn attachment_enum_object(py: Python<'_>, att: ElementAttachment) -> PyResult<Py<PyAny>> {
    enum_member(py, ELEMENTS, "ElementAttachment", att.as_str())
}

fn geometry_kind_object(py: Python<'_>, kind: GeometryKind) -> PyResult<Py<PyAny>> {
    enum_member(py, ELEMENTS, "GeometryKind", kind.as_str())
}

fn member_kind_object(py: Python<'_>, kind: MemberKind) -> PyResult<Py<PyAny>> {
    enum_member(py, ELEMENTS, "MemberKind", kind.as_str())
}

fn edit_field_object(py: Python<'_>, field: ElementEditField) -> PyResult<Py<PyAny>> {
    enum_member(py, ELEMENTS, "ElementEditField", field.as_str())
}

pub(crate) fn stroke_override_to_py(
    py: Python<'_>,
    ov: StyleOverride<Stroke>,
) -> PyResult<Py<PyAny>> {
    match ov {
        StyleOverride::Inherited => Ok(py.None()),
        StyleOverride::Disabled => Ok(false.into_pyobject(py)?.to_owned().into_any().unbind()),
        StyleOverride::Set(st) => Ok(Py::new(py, PyStroke { native: st })?.into_any()),
    }
}

pub(crate) fn paint_override_to_py(
    py: Python<'_>,
    ov: StyleOverride<Paint>,
) -> PyResult<Py<PyAny>> {
    match ov {
        StyleOverride::Inherited => Ok(py.None()),
        StyleOverride::Disabled => Ok(false.into_pyobject(py)?.to_owned().into_any().unbind()),
        StyleOverride::Set(p) => Ok(Py::new(py, PyPaint { native: p })?.into_any()),
    }
}

fn anchor_to_py(py: Python<'_>, anchor: core::layout::Anchor) -> PyResult<Py<PyAny>> {
    use core::layout::Anchor as A;
    let name = match anchor {
        A::TopLeft => "top_left",
        A::Top => "top",
        A::TopRight => "top_right",
        A::Left => "left",
        A::Center => "center",
        A::Right => "right",
        A::BottomLeft => "bottom_left",
        A::Bottom => "bottom",
        A::BottomRight => "bottom_right",
        _ => return Ok(Py::new(py, PyAnchor { native: anchor })?.into_any()),
    };
    Ok(name.into_pyobject(py)?.into_any().unbind())
}

fn alpha_to_py(py: Python<'_>, enc: core::scales::AlphaEncoding) -> PyResult<Py<PyAny>> {
    let cls = py.import("lichtung_plot.scales")?.getattr("Alpha")?;
    let wrapped = Py::new(py, PyAlphaEncoding { native: enc })?;
    Ok(cls.call1((wrapped,))?.unbind())
}

fn blend_to_str(blend: BlendMode) -> &'static str {
    match blend {
        BlendMode::Multiply => "multiply",
        BlendMode::Screen => "screen",
        BlendMode::Overlay => "overlay",
        BlendMode::Darken => "darken",
        BlendMode::Lighten => "lighten",
        BlendMode::ColorDodge => "color_dodge",
        BlendMode::ColorBurn => "color_burn",
        BlendMode::HardLight => "hard_light",
        BlendMode::SoftLight => "soft_light",
        BlendMode::Difference => "difference",
        BlendMode::Exclusion => "exclusion",
        BlendMode::Hue => "hue",
        BlendMode::Saturation => "saturation",
        BlendMode::Color => "color",
        BlendMode::Luminosity => "luminosity",
        _ => "normal",
    }
}

fn parse_line_cap(s: &str) -> PyResult<LineCap> {
    match s {
        "butt" => Ok(LineCap::Butt),
        "round" => Ok(LineCap::Round),
        "square" => Ok(LineCap::Square),
        other => Err(native_error(core::Error::Data(
            format!("line_cap must be 'butt', 'round', or 'square'; got {other:?}").into(),
        ))),
    }
}

fn parse_line_join(s: &str) -> PyResult<LineJoin> {
    match s {
        "miter" => Ok(LineJoin::Miter),
        "round" => Ok(LineJoin::Round),
        "bevel" => Ok(LineJoin::Bevel),
        other => Err(native_error(core::Error::Data(
            format!("line_join must be 'miter', 'round', or 'bevel'; got {other:?}").into(),
        ))),
    }
}

fn parse_fill_rule(s: &str) -> PyResult<FillRule> {
    match s {
        "nonzero" | "non_zero" => Ok(FillRule::NonZero),
        "evenodd" | "even_odd" => Ok(FillRule::EvenOdd),
        other => Err(native_error(core::Error::Data(
            format!("fill_rule must be 'nonzero' or 'evenodd'; got {other:?}").into(),
        ))),
    }
}

fn parse_blend(s: &str) -> PyResult<BlendMode> {
    match s {
        "normal" => Ok(BlendMode::Normal),
        "multiply" => Ok(BlendMode::Multiply),
        "screen" => Ok(BlendMode::Screen),
        "overlay" => Ok(BlendMode::Overlay),
        "darken" => Ok(BlendMode::Darken),
        "lighten" => Ok(BlendMode::Lighten),
        "color_dodge" => Ok(BlendMode::ColorDodge),
        "color_burn" => Ok(BlendMode::ColorBurn),
        "hard_light" => Ok(BlendMode::HardLight),
        "soft_light" => Ok(BlendMode::SoftLight),
        "difference" => Ok(BlendMode::Difference),
        "exclusion" => Ok(BlendMode::Exclusion),
        "hue" => Ok(BlendMode::Hue),
        "saturation" => Ok(BlendMode::Saturation),
        "color" => Ok(BlendMode::Color),
        "luminosity" => Ok(BlendMode::Luminosity),
        other => Err(native_error(core::Error::Data(
            format!("unknown blend mode {other:?}").into(),
        ))),
    }
}

fn parse_isolation(s: &str) -> PyResult<Isolation> {
    match s {
        "auto" => Ok(Isolation::Auto),
        "isolate" => Ok(Isolation::Isolate),
        other => Err(native_error(core::Error::Data(
            format!("isolation must be 'auto' or 'isolate'; got {other:?}").into(),
        ))),
    }
}

fn parse_weight(s: &str) -> PyResult<TextWeight> {
    match s {
        "normal" => Ok(TextWeight::Normal),
        "semibold" => Ok(TextWeight::Semibold),
        "bold" => Ok(TextWeight::Bold),
        other => Err(native_error(core::Error::Data(
            format!("weight must be 'normal', 'semibold', or 'bold'; got {other:?}").into(),
        ))),
    }
}

fn weight_to_str(w: TextWeight) -> &'static str {
    match w {
        TextWeight::Normal => "normal",
        TextWeight::Semibold => "semibold",
        TextWeight::Bold => "bold",
    }
}

fn extract_offset_pair(value: &Bound<'_, PyAny>, label: &str) -> PyResult<(f64, f64)> {
    let items: Vec<Bound<'_, PyAny>> = value.try_iter()?.collect::<PyResult<_>>()?;
    if items.len() != 2 {
        return Err(PyValueError::new_err(format!(
            "{label} must be a 2-element (dx, dy) tuple"
        )));
    }
    Ok((numeric_argument(&items[0])?, numeric_argument(&items[1])?))
}

fn extract_alpha_encoding(value: &Bound<'_, PyAny>) -> PyResult<core::scales::AlphaEncoding> {
    if let Ok(enc) = value.extract::<PyRef<'_, PyAlphaEncoding>>() {
        return Ok(enc.native.clone());
    }
    if let Ok(decl) = value.getattr("_declaration") {
        if let Ok(enc) = decl.extract::<PyRef<'_, PyAlphaEncoding>>() {
            return Ok(enc.native.clone());
        }
        if decl.hasattr("scope")? && decl.hasattr("value")? && decl.hasattr("keys")? {
            return crate::input::alpha::materialize_alpha_binding(value.py(), &decl);
        }
    }
    if (value.is_instance_of::<PyFloat>() || value.is_instance_of::<PyInt>())
        && !value.is_instance_of::<PyBool>()
    {
        let a: f64 = numeric_argument(value)?;
        return core::scales::AlphaEncoding::fixed(a).map_err(native_error);
    }
    Err(PyTypeError::new_err(
        "alpha directive must be float, Alpha encoding, or None",
    ))
}

pub(crate) fn extract_color_channel(value: &Bound<'_, PyAny>) -> PyResult<ColorChannel> {
    extract_color_channel_with_roots(value.py(), value).map(|(ch, _)| ch)
}

pub(crate) fn extract_color_channel_with_roots(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
) -> PyResult<(ColorChannel, callbacks::CallbackRoots)> {
    if let Ok(ch) = value.extract::<PyRef<'_, PyColorChannel>>() {
        return ch.snapshot(py);
    }
    Ok((ColorChannel::fixed(parse_color_or_hex(value)?), Vec::new()))
}

// ── PyColorChannel (canonical module: lichtung_plot.scales) ──────────────────

/// Complete color-channel specification (`fixed`, `literal`, `numeric`, `categorical`, or `components`).
#[pyclass(name = "ColorChannel", module = "lichtung_plot.scales", weakref)]
pub(crate) struct PyColorChannel {
    native: Option<ColorChannel>,
    roots: callbacks::CallbackRoots,
}

impl PyColorChannel {
    pub(crate) fn plain(native: ColorChannel) -> Self {
        Self {
            native: Some(native),
            roots: Vec::new(),
        }
    }

    pub(crate) fn from_parts(native: ColorChannel, roots: callbacks::CallbackRoots) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    fn cleared() -> PyErr {
        pyo3::exceptions::PyRuntimeError::new_err(
            "this ColorChannel has been cleared by garbage collection",
        )
    }

    pub(crate) fn live_native(&self, py: Python<'_>) -> PyResult<&ColorChannel> {
        callbacks::ensure_live(py, &self.roots)?;
        self.native.as_ref().ok_or_else(Self::cleared)
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(ColorChannel, callbacks::CallbackRoots)> {
        let native = self.live_native(py)?.clone();
        let roots = callbacks::clone_roots(py, &self.roots)?;
        Ok((native, roots))
    }
}

#[pymethods]
impl PyColorChannel {
    #[staticmethod]
    fn fixed(color: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self::plain(ColorChannel::fixed(parse_color_or_hex(color)?)))
    }

    #[staticmethod]
    fn literal(colors: &Bound<'_, PyAny>) -> PyResult<Self> {
        if colors.is_instance_of::<PyString>() {
            return Err(PyTypeError::new_err(
                "ColorChannel.literal expects a sequence of colors, not str",
            ));
        }
        let mut out = Vec::new();
        for item in colors.try_iter()? {
            out.push(parse_color_or_hex(&item?)?);
        }
        Ok(Self::plain(ColorChannel::literal(out)))
    }

    #[staticmethod]
    #[pyo3(signature = (values, *, unit=None, name=""))]
    fn numeric(
        values: &Bound<'_, PyAny>,
        unit: Option<&Bound<'_, PyAny>>,
        name: &str,
    ) -> PyResult<Self> {
        let nv = crate::input::direct_numeric(values, name, "point color")?;
        let mut ch = ColorChannel::numeric(nv);
        if let Some(u) = unit {
            ch = ch
                .unit(super::units::extract_unit(u)?)
                .map_err(native_error)?;
        }
        Ok(Self::plain(ch))
    }

    #[staticmethod]
    #[pyo3(signature = (values, *, name=""))]
    fn categorical(values: &Bound<'_, PyAny>, name: &str) -> PyResult<Self> {
        let cv = if let Ok(v) = values.extract::<PyRef<'_, PyCategoryValues>>() {
            v.native.clone()
        } else {
            let raw = callbacks::sequence_with_messages::<Option<String>>(
                values,
                "categorical color values must not be str",
                "categorical color values must be a sequence of str or None",
            )?;
            core::CategoryValues::nullable(name, raw).map_err(native_error)?
        };
        Ok(Self::plain(ColorChannel::categorical(cv)))
    }

    #[staticmethod]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 extracts PyRef and Option<Vec<String>> by value"
    )]
    #[pyo3(signature = (values, scale, *, units=None, names=None))]
    fn components(
        py: Python<'_>,
        values: &Bound<'_, PyAny>,
        scale: PyRef<'_, super::color_scales::PyComponentColorScale>,
        units: Option<Vec<Option<Bound<'_, PyAny>>>>,
        names: Option<Vec<String>>,
    ) -> PyResult<Self> {
        if values.is_instance_of::<PyString>() || values.is_instance_of::<pyo3::types::PyBytes>() {
            return Err(PyTypeError::new_err(
                "ColorChannel.components expects a sequence of numeric variables, not str or bytes",
            ));
        }
        let (scale_native, scale_roots) = scale.snapshot(py)?;
        drop(scale);
        let mut cols = Vec::new();
        for (idx, item) in values.try_iter()?.enumerate() {
            let item = item?;
            let col_name = names
                .as_ref()
                .and_then(|v| v.get(idx))
                .cloned()
                .unwrap_or_default();
            cols.push(crate::input::direct_numeric(
                &item,
                &col_name,
                "point color",
            )?);
        }
        let mut ch = ColorChannel::components(cols, scale_native).map_err(native_error)?;
        if let Some(u) = super::units::component_units(units)? {
            ch = ch.component_units(u).map_err(native_error)?;
        }
        Ok(Self::from_parts(ch, scale_roots))
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(match self.live_native(py)? {
            ColorChannel::Literal(_) => "literal",
            ColorChannel::Numeric { .. } => "numeric",
            ColorChannel::Categorical(_) => "categorical",
            ColorChannel::Components { .. } => "components",
            _ => "fixed",
        })
    }

    #[getter]
    fn component_scale(
        &self,
        py: Python<'_>,
    ) -> PyResult<Option<super::color_scales::PyComponentColorScale>> {
        let (native, roots) = self.snapshot(py)?;
        Ok(match native {
            ColorChannel::Components { scale, .. } => {
                let sr = if scale.is_portable() {
                    Vec::new()
                } else {
                    roots
                };
                Some(super::color_scales::PyComponentColorScale::from_parts(
                    scale, sr,
                ))
            }
            _ => None,
        })
    }

    #[getter]
    fn color(&self, py: Python<'_>) -> PyResult<Option<PyColor>> {
        Ok(match self.live_native(py)? {
            ColorChannel::Fixed(c) => Some(PyColor { native: *c }),
            _ => None,
        })
    }

    #[getter]
    fn colors<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match self.live_native(py)? {
            ColorChannel::Literal(v) => Ok(Some(PyTuple::new(
                py,
                v.iter().map(|&native| PyColor { native }),
            )?)),
            _ => Ok(None),
        }
    }

    #[getter]
    fn unit(&self, py: Python<'_>) -> PyResult<Option<super::units::PyUnit>> {
        Ok(self.live_native(py)?.get_unit().map(Into::into))
    }

    #[getter]
    fn component_units<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.live_native(py)?
            .get_component_units()
            .map(|items| {
                PyTuple::new(
                    py,
                    items
                        .into_iter()
                        .map(|unit| unit.map(super::units::PyUnit::from)),
                )
            })
            .transpose()
    }

    #[getter]
    fn numeric_values(&self, py: Python<'_>) -> PyResult<Option<PyNumericValues>> {
        Ok(match self.live_native(py)? {
            ColorChannel::Numeric { values, .. } => Some(PyNumericValues {
                native: values.clone(),
            }),
            _ => None,
        })
    }

    #[getter]
    fn category_values(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match self.live_native(py)? {
            ColorChannel::Categorical(values) => {
                super::data::key_values_object(py, &values.key_values()).map(Some)
            }
            _ => Ok(None),
        }
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = if let Ok(mut inner) = slf.try_borrow_mut() {
            Some((inner.native.take(), std::mem::take(&mut inner.roots)))
        } else {
            None
        };
        drop(dropped);
    }
}

// ── PyMemberKey & PyElementSelection (lichtung_plot.elements) ────────────────

#[pyclass(
    name = "MemberKey",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PyMemberKey {
    pub(crate) native: MemberKey,
}

#[pymethods]
impl PyMemberKey {
    #[staticmethod]
    fn cell(row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberKey::cell(capture_key(row)?, capture_key(column)?)
                .map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn aggregate(group: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberKey::aggregate(extract_group_key(group)?).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn bin(lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberKey::bin(capture_key(lower)?, capture_key(upper)?)
                .map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn interval(lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberKey::interval(capture_key(lower)?, capture_key(upper)?)
                .map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn index(indices: &Bound<'_, PyAny>) -> PyResult<Self> {
        let mut vals = Vec::new();
        for item in indices.try_iter()? {
            vals.push(crate::input::numeric_argument::<usize>(&item?)?);
        }
        Ok(Self {
            native: MemberKey::index(vals).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn segment(start: &Bound<'_, PyAny>, end: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberKey::segment(capture_key(start)?, capture_key(end)?)
                .map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn path(key: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberKey::path(capture_key(key)?).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn stage(key: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberKey::stage(capture_key(key)?).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn level(key: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberKey::level(capture_key(key)?).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn repeat(base: &Bound<'_, PyAny>, ordinal: &Bound<'_, PyAny>) -> PyResult<Self> {
        if ordinal.is_instance_of::<pyo3::types::PyBool>() {
            return Err(pyo3::exceptions::PyTypeError::new_err(
                "MemberKey.repeat ordinal must be a nonnegative integer, not bool",
            ));
        }
        let ordinal: usize = ordinal.extract()?;
        let repeat_base = if let Ok(member) = base.extract::<PyRef<'_, Self>>() {
            RepeatBase::Member(Box::new(member.native.clone()))
        } else if base.is_instance_of::<pyo3::types::PyBool>() {
            return Err(pyo3::exceptions::PyTypeError::new_err(
                "MemberKey.repeat base must be a row ID integer or MemberKey, not bool",
            ));
        } else if let Ok(id) = base.extract::<usize>() {
            RepeatBase::RowId(id)
        } else {
            return Err(pyo3::exceptions::PyTypeError::new_err(
                "MemberKey.repeat base must be a nonnegative row ID integer or MemberKey",
            ));
        };
        Ok(Self {
            native: MemberKey::repeat(repeat_base, ordinal).map_err(native_error)?,
        })
    }

    fn group(&self, key: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.clone().group(extract_group_key(key)?),
        })
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        member_kind_object(py, self.native.kind())
    }

    #[getter]
    fn group_key(&self) -> Option<PyGroupKey> {
        self.native
            .group_key()
            .cloned()
            .map(|native| PyGroupKey { native })
    }

    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.value() {
            MemberKeyValue::Cell(a, b)
            | MemberKeyValue::Bin(a, b)
            | MemberKeyValue::Interval(a, b)
            | MemberKeyValue::Segment(a, b) => {
                Ok(PyTuple::new(py, [key_object(py, a)?, key_object(py, b)?])?
                    .into_any()
                    .unbind())
            }
            MemberKeyValue::Aggregate(g) => {
                Ok(Py::new(py, PyGroupKey { native: g.clone() })?.into_any())
            }
            MemberKeyValue::Index(v) => {
                Ok(PyTuple::new(py, v.iter().copied())?.into_any().unbind())
            }
            MemberKeyValue::Path(k) | MemberKeyValue::Stage(k) | MemberKeyValue::Level(k) => {
                key_object(py, k)
            }
            MemberKeyValue::Repeat(base, ordinal) => {
                let first = match base {
                    RepeatBase::RowId(id) => id.into_pyobject(py)?.into_any().unbind(),
                    RepeatBase::Member(member) => Py::new(
                        py,
                        Self {
                            native: (**member).clone(),
                        },
                    )?
                    .into_any(),
                    _ => py.None(),
                };
                let second = ordinal.into_pyobject(py)?.into_any().unbind();
                Ok(PyTuple::new(py, [first, second])?.into_any().unbind())
            }
            _ => Ok(py.None()),
        }
    }
}

pub(crate) fn extract_group_key(value: &Bound<'_, PyAny>) -> PyResult<GroupKey> {
    if let Ok(gk) = value.extract::<PyRef<'_, PyGroupKey>>() {
        return Ok(gk.native.clone());
    }
    if let Ok(t) = value.cast::<PyTuple>() {
        let mut keys: Vec<RawKey> = Vec::with_capacity(t.len());
        for item in t.iter() {
            keys.push(capture_key(&item)?);
        }
        return Ok(GroupKey::tuple(keys));
    }
    Ok(GroupKey::single(capture_key(value)?))
}

#[pyclass(
    name = "ElementSelection",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PyElementSelection {
    pub(crate) native: ElementSelection,
}

#[pymethods]
impl PyElementSelection {
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let name = match &self.native {
            ElementSelection::RowId(_) => "row_id",
            ElementSelection::RowSlot(_) => "row_slot",
            ElementSelection::Group(_) => "group",
            ElementSelection::Member(_) => "member",
        };
        enum_member(py, ELEMENTS, "ElementSelectionKind", name)
    }

    #[getter]
    fn row_id(&self) -> Option<usize> {
        match &self.native {
            ElementSelection::RowId(id) => Some(*id),
            _ => None,
        }
    }

    #[getter]
    fn row_slot(&self) -> Option<usize> {
        match &self.native {
            ElementSelection::RowSlot(slot) => Some(*slot),
            _ => None,
        }
    }

    #[getter]
    fn group(&self) -> Option<PyGroupKey> {
        match &self.native {
            ElementSelection::Group(gk) => Some(PyGroupKey { native: gk.clone() }),
            _ => None,
        }
    }

    #[getter]
    fn member(&self) -> Option<PyMemberKey> {
        match &self.native {
            ElementSelection::Member(mk) => Some(PyMemberKey { native: mk.clone() }),
            _ => None,
        }
    }
}

// ── PyElementInfo ────────────────────────────────────────────────────────────

#[pyclass(
    name = "ElementInfo",
    module = "lichtung_plot.elements",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyElementInfo {
    pub(crate) native: ElementInfo,
}

#[pymethods]
impl PyElementInfo {
    #[getter]
    fn reference(&self) -> PyElementRef {
        PyElementRef {
            native: self.native.reference().clone(),
        }
    }

    #[getter]
    fn parent(&self) -> Option<PyElementRef> {
        self.native
            .parent()
            .cloned()
            .map(|native| PyElementRef { native })
    }

    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        role_enum_object(py, self.native.role())
    }

    #[getter]
    fn name(&self) -> Option<String> {
        self.native.name().map(str::to_owned)
    }

    #[getter]
    fn layer_slot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.layer_slot() {
            Some(s) => layer_slot_object(py, s),
            None => Ok(py.None()),
        }
    }

    #[getter]
    fn order(&self) -> usize {
        self.native.order()
    }

    #[getter]
    fn attachment(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        attachment_enum_object(py, self.native.attachment())
    }

    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.panel().clone(),
        }
    }

    #[getter]
    fn occurrence(&self) -> Option<PyPanelPath> {
        self.native
            .occurrence()
            .cloned()
            .map(|native| PyPanelPath { native })
    }

    #[getter]
    fn geometry_kinds<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let items: Vec<_> = self
            .native
            .geometry_kinds()
            .iter()
            .map(|&k| geometry_kind_object(py, k))
            .collect::<PyResult<_>>()?;
        PyTuple::new(py, items)
    }

    #[getter]
    fn axis(&self) -> Option<PyAxisRef> {
        self.native
            .axis()
            .cloned()
            .map(|native| PyAxisRef { native })
    }

    #[getter]
    fn side(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        side_enum_object(py, self.native.side())
    }

    #[getter]
    fn visible(&self) -> bool {
        self.native.visible()
    }

    #[getter]
    fn selection(&self) -> Option<PyElementSelection> {
        self.native
            .selection()
            .cloned()
            .map(|native| PyElementSelection { native })
    }

    #[getter]
    fn group_keys<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .group_keys()
                .iter()
                .cloned()
                .map(|native| PyGroupKey { native }),
        )
    }

    #[getter]
    fn group_dimensions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let mut items = Vec::with_capacity(self.native.group_dimensions().len());
        for dim in self.native.group_dimensions() {
            match dim {
                GroupDimensionRef::Role(r) => {
                    items.push(enum_member(py, DATA, "GroupDimension", r.name())?);
                }
                GroupDimensionRef::Named(k) => items.push(key_object(py, k)?),
            }
        }
        PyTuple::new(py, items)
    }

    #[getter]
    fn member_kinds<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let items: Vec<_> = self
            .native
            .member_kinds()
            .iter()
            .map(|&k| member_kind_object(py, k))
            .collect::<PyResult<_>>()?;
        PyTuple::new(py, items)
    }

    #[getter]
    fn editable_fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let items: Vec<_> = self
            .native
            .editable_fields()
            .iter()
            .map(|&f| edit_field_object(py, f))
            .collect::<PyResult<_>>()?;
        PyTuple::new(py, items)
    }

    #[getter]
    fn data_roles<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .data_roles()
                .iter()
                .cloned()
                .map(|native| PyDataRoleInfo { native }),
        )
    }
}

// ── PyElementProperties (all 53 typed getters) ───────────────────────────────

#[pyclass(
    name = "ElementProperties",
    module = "lichtung_plot.elements",
    weakref,
    skip_from_py_object
)]
pub(crate) struct PyElementProperties {
    pub(crate) native: ElementProperties,
    roots: callbacks::CallbackRoots,
}

impl PyElementProperties {
    pub(crate) fn from_parts(native: ElementProperties, roots: callbacks::CallbackRoots) -> Self {
        Self { native, roots }
    }

    fn color_channel_to_py(&self, py: Python<'_>, ch: ColorChannel) -> PyResult<PyColorChannel> {
        if matches!(ch, ColorChannel::Components { .. }) {
            callbacks::ensure_live(py, &self.roots)?;
            let cloned = callbacks::clone_roots(py, &self.roots)?;
            Ok(PyColorChannel::from_parts(ch, cloned))
        } else {
            Ok(PyColorChannel::plain(ch))
        }
    }
}

#[pymethods]
impl PyElementProperties {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC __traverse__ protocol requires PyVisit by value"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(&mut self) {
        self.roots.clear();
    }

    #[getter]
    fn supported_fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let items: Vec<_> = self
            .native
            .supported_fields()
            .iter()
            .map(|&f| edit_field_object(py, f))
            .collect::<PyResult<_>>()?;
        PyTuple::new(py, items)
    }

    #[getter]
    fn point_color(&self, py: Python<'_>) -> PyResult<Option<PyColorChannel>> {
        self.native
            .point_color()
            .map_err(native_error)?
            .map(|ch| self.color_channel_to_py(py, ch))
            .transpose()
    }

    #[getter]
    fn point_size(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        if let Some((vals, sc)) = self.native.point_size_mapped().map_err(native_error)? {
            return Ok(PyTuple::new(
                py,
                [
                    Py::new(py, PyNumericValues { native: vals })?.into_any(),
                    Py::new(py, PySizeScale { native: sc })?.into_any(),
                ],
            )?
            .into_any()
            .unbind());
        }
        match self.native.point_size().map_err(native_error)? {
            Some(v) => Ok(v.into_pyobject(py)?.into_any().unbind()),
            None => Ok(py.None()),
        }
    }

    #[getter]
    fn point_shape(&self) -> PyResult<Option<PyPointShape>> {
        Ok(self
            .native
            .point_shape()
            .map_err(native_error)?
            .map(|native| PyPointShape { native }))
    }

    #[getter]
    fn point_alpha(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .point_alpha()
            .map_err(native_error)?
            .map(|enc| alpha_to_py(py, enc))
            .transpose()
    }

    #[getter]
    fn point_outline(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        stroke_override_to_py(py, self.native.point_outline().map_err(native_error)?)
    }

    #[getter]
    fn stroke(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        stroke_override_to_py(py, self.native.stroke().map_err(native_error)?)
    }

    #[getter]
    fn line_color(&self, py: Python<'_>) -> PyResult<Option<PyColorChannel>> {
        self.native
            .line_color()
            .map_err(native_error)?
            .map(|ch| self.color_channel_to_py(py, ch))
            .transpose()
    }

    #[getter]
    fn line_width(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        if let Some((vals, sc)) = self.native.line_width_mapped().map_err(native_error)? {
            return Ok(PyTuple::new(
                py,
                [
                    Py::new(py, PyNumericValues { native: vals })?.into_any(),
                    Py::new(py, PyWidthScale { native: sc })?.into_any(),
                ],
            )?
            .into_any()
            .unbind());
        }
        match self.native.line_width().map_err(native_error)? {
            Some(v) => Ok(v.into_pyobject(py)?.into_any().unbind()),
            None => Ok(py.None()),
        }
    }

    #[getter]
    fn line_pattern(&self) -> PyResult<Option<PyLinePattern>> {
        Ok(self
            .native
            .line_pattern()
            .map_err(native_error)?
            .map(|native| PyLinePattern { native }))
    }

    #[getter]
    fn line_alpha(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .line_alpha()
            .map_err(native_error)?
            .map(|enc| alpha_to_py(py, enc))
            .transpose()
    }

    #[getter]
    fn fill(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        paint_override_to_py(py, self.native.fill().map_err(native_error)?)
    }

    #[getter]
    fn fill_color(&self, py: Python<'_>) -> PyResult<Option<PyColorChannel>> {
        self.native
            .fill_color()
            .map_err(native_error)?
            .map(|ch| self.color_channel_to_py(py, ch))
            .transpose()
    }

    #[getter]
    fn fill_pattern(&self) -> PyResult<Option<PyPaint>> {
        Ok(self
            .native
            .fill_pattern()
            .map_err(native_error)?
            .map(|native| PyPaint { native }))
    }

    #[getter]
    fn fill_alpha(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .fill_alpha()
            .map_err(native_error)?
            .map(|enc| alpha_to_py(py, enc))
            .transpose()
    }

    #[getter]
    fn outline(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        stroke_override_to_py(py, self.native.outline().map_err(native_error)?)
    }

    #[getter]
    fn edge_color(&self, py: Python<'_>) -> PyResult<Option<PyColorChannel>> {
        self.native
            .edge_color()
            .map_err(native_error)?
            .map(|ch| self.color_channel_to_py(py, ch))
            .transpose()
    }

    #[getter]
    fn edge_width(&self) -> PyResult<Option<f64>> {
        self.native.edge_width().map_err(native_error)
    }

    #[getter]
    fn edge_alpha(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .edge_alpha()
            .map_err(native_error)?
            .map(|enc| alpha_to_py(py, enc))
            .transpose()
    }

    #[getter]
    fn text_color(&self, py: Python<'_>) -> PyResult<Option<PyColorChannel>> {
        self.native
            .text_color()
            .map_err(native_error)?
            .map(|ch| self.color_channel_to_py(py, ch))
            .transpose()
    }

    #[getter]
    fn text_alpha(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .text_alpha()
            .map_err(native_error)?
            .map(|enc| alpha_to_py(py, enc))
            .transpose()
    }

    #[getter]
    fn font_size(&self) -> PyResult<Option<f64>> {
        self.native.font_size().map_err(native_error)
    }

    #[getter]
    fn rotation(&self) -> PyResult<Option<f64>> {
        self.native.rotation().map_err(native_error)
    }

    #[getter]
    fn hatch_spacing(&self) -> PyResult<Option<f64>> {
        self.native.hatch_spacing().map_err(native_error)
    }

    #[getter]
    fn visible(&self) -> PyResult<Option<bool>> {
        self.native.visible().map_err(native_error)
    }

    #[getter]
    fn line_cap(&self) -> PyResult<Option<&'static str>> {
        Ok(self
            .native
            .line_cap()
            .map_err(native_error)?
            .map(|c| match c {
                LineCap::Round => "round",
                LineCap::Square => "square",
                _ => "butt",
            }))
    }

    #[getter]
    fn line_join(&self) -> PyResult<Option<&'static str>> {
        Ok(self
            .native
            .line_join()
            .map_err(native_error)?
            .map(|j| match j {
                LineJoin::Round => "round",
                LineJoin::Bevel => "bevel",
                _ => "miter",
            }))
    }

    #[getter]
    fn miter_limit(&self) -> PyResult<Option<f64>> {
        self.native.miter_limit().map_err(native_error)
    }

    #[getter]
    fn fill_rule(&self) -> PyResult<Option<&'static str>> {
        Ok(self
            .native
            .fill_rule()
            .map_err(native_error)?
            .map(|r| match r {
                FillRule::EvenOdd => "evenodd",
                _ => "nonzero",
            }))
    }

    #[getter]
    fn path_effects<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match self.native.path_effects().map_err(native_error)? {
            Some(list) => Ok(Some(PyTuple::new(
                py,
                list.into_iter().map(|native| PyPathEffect { native }),
            )?)),
            None => Ok(None),
        }
    }

    #[getter]
    fn opacity(&self) -> PyResult<Option<f64>> {
        self.native.opacity().map_err(native_error)
    }

    #[getter]
    fn blend(&self) -> PyResult<Option<&'static str>> {
        Ok(self.native.blend().map_err(native_error)?.map(blend_to_str))
    }

    #[getter]
    fn isolation(&self) -> PyResult<Option<&'static str>> {
        Ok(self
            .native
            .isolation()
            .map_err(native_error)?
            .map(|i| match i {
                Isolation::Isolate => "isolate",
                _ => "auto",
            }))
    }

    #[getter]
    fn text_style(&self) -> PyResult<Option<PyTextTheme>> {
        Ok(self
            .native
            .text_style()
            .map_err(native_error)?
            .map(|native| PyTextTheme { native }))
    }

    #[getter]
    fn family(&self) -> PyResult<Option<Vec<String>>> {
        Ok(self.native.family().map_err(native_error)?.map(|f| {
            f.families()
                .iter()
                .map(core::text::FontFamily::selection)
                .collect()
        }))
    }

    #[getter]
    fn weight(&self) -> PyResult<Option<&'static str>> {
        Ok(self
            .native
            .weight()
            .map_err(native_error)?
            .map(weight_to_str))
    }

    #[getter]
    fn line_height(&self) -> PyResult<Option<f64>> {
        self.native.line_height().map_err(native_error)
    }

    #[getter]
    fn text_layout(&self) -> PyResult<Option<PyTextLayout>> {
        Ok(self
            .native
            .text_layout()
            .map_err(native_error)?
            .map(|native| PyTextLayout { native }))
    }

    #[getter]
    fn point_layer_color(&self) -> PyResult<Option<PyColor>> {
        Ok(self
            .native
            .point_layer_color()
            .map_err(native_error)?
            .map(|native| PyColor { native }))
    }

    #[getter]
    fn point_layer_radius(&self) -> PyResult<Option<u32>> {
        self.native.point_layer_radius().map_err(native_error)
    }

    #[getter]
    fn point_layer_alpha(&self) -> PyResult<Option<f64>> {
        self.native.point_layer_alpha().map_err(native_error)
    }

    #[getter]
    fn significance_mark_style(&self) -> PyResult<Option<PySignificanceMarkStyle>> {
        Ok(self
            .native
            .significance_mark_style()
            .map_err(native_error)?
            .map(|native| PySignificanceMarkStyle { native }))
    }

    #[getter]
    fn bar_width(&self) -> PyResult<Option<f64>> {
        self.native.bar_width().map_err(native_error)
    }

    #[getter]
    fn body_width(&self) -> PyResult<Option<f64>> {
        self.native.body_width().map_err(native_error)
    }

    #[getter]
    fn arrow(&self) -> PyResult<Option<PyArrowStyle>> {
        Ok(self
            .native
            .arrow()
            .map_err(native_error)?
            .map(|native| PyArrowStyle { native }))
    }

    #[getter]
    fn bracket_depth_px(&self) -> PyResult<Option<f64>> {
        self.native.bracket_depth_px().map_err(native_error)
    }

    #[getter]
    fn bracket_offset_px(&self) -> PyResult<Option<f64>> {
        self.native.bracket_offset_px().map_err(native_error)
    }

    #[getter]
    fn text(&self) -> PyResult<Option<PyText>> {
        Ok(self
            .native
            .text()
            .map_err(native_error)?
            .map(|native| PyText { native }))
    }

    #[getter]
    fn text_anchor(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .text_anchor()
            .map_err(native_error)?
            .map(|a| anchor_to_py(py, a))
            .transpose()
    }

    #[getter]
    fn text_offset(&self) -> PyResult<Option<(f64, f64)>> {
        self.native.text_offset().map_err(native_error)
    }

    #[getter]
    fn transform(&self) -> PyResult<Option<PyTransform2D>> {
        Ok(self
            .native
            .transform()
            .map_err(native_error)?
            .map(|native| PyTransform2D { native }))
    }

    #[getter]
    fn placement_anchor(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .placement_anchor()
            .map_err(native_error)?
            .map(|a| anchor_to_py(py, a))
            .transpose()
    }

    #[getter]
    fn placement_offset(&self) -> PyResult<Option<(f64, f64)>> {
        self.native.placement_offset().map_err(native_error)
    }

    #[getter]
    fn clip(&self) -> PyResult<Option<PyDataClip>> {
        Ok(self
            .native
            .clip()
            .map_err(native_error)?
            .map(|native| PyDataClip { native }))
    }
}

// ── Query, snapshot, edit batch, and order decoding helpers ──────────────────

#[allow(
    clippy::too_many_arguments,
    reason = "complete extended ElementQuery keyword filters"
)]
pub(crate) fn extended_query(
    slot: Option<&Bound<'_, PyAny>>,
    panel: Option<&PyPanelPath>,
    parent: Option<&PyElementRef>,
    name: Option<String>,
    role: Option<&Bound<'_, PyAny>>,
    axis: Option<&PyAxisRef>,
    side: Option<&Bound<'_, PyAny>>,
) -> PyResult<ElementQuery> {
    if panel.is_some() && parent.is_some() {
        return Err(PyTypeError::new_err(
            "panel and parent are mutually exclusive",
        ));
    }
    let mut q = if let Some(p) = parent {
        ElementQuery::children(&p.native)
    } else {
        ElementQuery::root()
    };
    if let Some(s) = slot {
        if let Ok(text_name) = s.extract::<String>() {
            q = q.name(text_name);
        } else {
            q = q.slot(super::data::access::layer_slot_from_py(s)?);
        }
    }
    if let Some(p) = panel {
        q = q.panel(p.native.clone());
    }
    if let Some(n) = name {
        q = q.name(n);
    }
    if let Some(r) = role {
        q = q.role(parse_role_enum(r)?);
    }
    if let Some(ax) = axis {
        q = q.axis(ax.native.clone());
    }
    if let Some(sd) = side {
        q = q.side(parse_side_enum(sd)?);
    }
    Ok(q)
}

pub(crate) fn snapshot_to_py_with_roots<'a, I>(
    py: Python<'_>,
    snapshot: ElementSnapshot,
    sources: impl FnOnce() -> PyResult<I>,
) -> PyResult<Py<PyAny>>
where
    I: IntoIterator<Item = &'a Py<callbacks::CallbackHolder>>,
{
    match snapshot {
        ElementSnapshot::Layer(layer) => {
            let roots = sources()?;
            let pins = if layer.local_templates().is_some() {
                callbacks::ElementCallbacks::index(py, roots)?.layer(py, &layer)?
            } else {
                // An independent primary layer can also be composed as a
                // standalone plot, with its own axes and formatting.
                roots
                    .into_iter()
                    .map(|holder| holder.clone_ref(py))
                    .collect()
            };
            Ok(Py::new(py, PyLayer::from_native_with_roots(layer, pins))?.into_any())
        }
        ElementSnapshot::Element(el) => {
            let (pins, layout) = callbacks::ElementCallbacks::select_with(py, &el, || {
                callbacks::ElementCallbacks::index(py, sources()?)
            })?;
            Ok(Py::new(py, PyElement::from_parts_with_layout(el, pins, layout))?.into_any())
        }
        _ => Err(PyTypeError::new_err("unsupported native ElementSnapshot")),
    }
}

/// Immutable frozen native vector fragment extracted from an `Output` (`01a`).
#[pyclass(
    frozen,
    name = "DrawnElement",
    module = "lichtung_plot.elements",
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyDrawnElement {
    pub(crate) native: DrawnElement,
}

#[pymethods]
impl PyDrawnElement {
    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.panel().clone(),
        }
    }

    #[getter]
    fn layer_slot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.layer_slot() {
            Some(slot) => layer_slot_object(py, slot),
            None => Ok(py.None()),
        }
    }

    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(py, ELEMENTS, "ElementRole", self.native.role().as_str())
    }

    #[getter]
    fn name(&self) -> Option<&str> {
        self.native.name()
    }

    #[getter]
    fn origin(&self) -> (f64, f64) {
        self.native.origin()
    }

    #[getter]
    fn width(&self) -> f64 {
        self.native.width()
    }

    #[getter]
    fn height(&self) -> f64 {
        self.native.height()
    }

    #[getter]
    fn ink_bounds(&self) -> Option<PyRect> {
        self.native.ink_bounds().map(|native| PyRect { native })
    }

    #[getter]
    fn is_empty(&self) -> bool {
        self.native.is_empty()
    }

    fn __repr__(&self) -> String {
        format!(
            "DrawnElement(role={:?}, width={}, height={}, is_empty={})",
            self.native.role().as_str(),
            self.native.width(),
            self.native.height(),
            self.native.is_empty()
        )
    }
}

/// Extract a `ViewTarget` from mutually exclusive `facet=` / `target=` Python keywords.
pub(crate) fn extract_view_target(
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<ViewTarget>> {
    extract_view_target_with_selection(facet, target, |_| {
        Err(PyTypeError::new_err(
            "target=layout.PanelSelection is not supported by this method",
        ))
    })
}

/// Extract a `ViewTarget`, resolving a reusable `PanelSelection` with the receiver's snapshot.
pub(crate) fn extract_view_target_with_selection<F>(
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    resolve_selection: F,
) -> PyResult<Option<ViewTarget>>
where
    F: FnOnce(&core::layout::PanelSelection) -> PyResult<ViewTarget>,
{
    if facet.is_some() && target.is_some() {
        return Err(PyValueError::new_err(
            "specify at most one of facet= or target=",
        ));
    }
    if let Some(f) = facet {
        return Ok(Some(ViewTarget::facet(
            crate::values::data::access::parse_facet_cell(f)?,
        )));
    }
    if let Some(t) = target {
        if let Ok(selection) = t.extract::<PyRef<'_, PyPanelSelection>>() {
            return resolve_selection(&selection.native).map(Some);
        }
        if let Ok(s) = t.extract::<&str>() {
            if s == "all" {
                return Ok(Some(ViewTarget::each()));
            }
            return Err(PyValueError::new_err(format!(
                "target string must be 'all' (use facet={s:?} to select a literal facet key); got {s:?}"
            )));
        }
        if let Ok(path) = t.extract::<PyRef<'_, PyPanelPath>>() {
            return Ok(Some(ViewTarget::panel(path.native.clone())));
        }
        let mut paths = Vec::new();
        for item in t.try_iter()? {
            let p = item?.extract::<PyRef<'_, PyPanelPath>>()?;
            paths.push(p.native.clone());
        }
        return ViewTarget::members(paths).map(Some).map_err(native_error);
    }
    Ok(None)
}

/// Render one native destination using the same Python shape everywhere.
pub(crate) fn view_target_object(
    py: Python<'_>,
    target: &ViewTarget,
    context: &str,
) -> PyResult<Py<PyAny>> {
    match target {
        ViewTarget::Each => Ok(PyString::new(py, "all").into_any().unbind()),
        ViewTarget::Facet(cell) => Ok(Py::new(
            py,
            PyFacetCell {
                native: cell.clone(),
            },
        )?
        .into_any()),
        ViewTarget::Members(paths) => {
            let paths = paths
                .iter()
                .cloned()
                .map(|native| Py::new(py, PyPanelPath { native }))
                .collect::<PyResult<Vec<_>>>()?;
            Ok(PyTuple::new(py, paths)?.into_any().unbind())
        }
        _ => Err(PyTypeError::new_err(format!(
            "unsupported native {context} target"
        ))),
    }
}

pub(crate) fn optional_view_target_object(
    py: Python<'_>,
    target: Option<&ViewTarget>,
    context: &str,
) -> PyResult<Option<Py<PyAny>>> {
    target
        .map(|target| view_target_object(py, target, context))
        .transpose()
}

pub(crate) fn extract_overlay_axis_ref(value: &Bound<'_, PyAny>) -> PyResult<AxisRef> {
    if let Ok(s) = value.extract::<&str>() {
        return match s {
            "x" => Ok(AxisRef::X),
            "y" => Ok(AxisRef::Y),
            "top" => Ok(AxisRef::Secondary {
                side: core::coordinates::AxisSide::Top,
                index: 0,
            }),
            "bottom" => Ok(AxisRef::Secondary {
                side: core::coordinates::AxisSide::Bottom,
                index: 0,
            }),
            "left" => Ok(AxisRef::Secondary {
                side: core::coordinates::AxisSide::Left,
                index: 0,
            }),
            "right" => Ok(AxisRef::Secondary {
                side: core::coordinates::AxisSide::Right,
                index: 0,
            }),
            other => Err(PyValueError::new_err(format!(
                "axis must be 'x', 'y', 'top', 'bottom', 'left', 'right', or AxisRef; got {other:?}"
            ))),
        };
    }
    super::numeric::coords::extract_axis_ref(value)
}

fn resolve_layer_category_column(
    layer: &core::elements::Layer,
    col: &str,
) -> Option<core::CategoryValues> {
    for info in layer.data_roles() {
        let Some(role) = info.role() else {
            continue;
        };
        if let Ok(cv) = layer.category(role) {
            if cv.original_name() == col {
                return Some(cv);
            }
        }
    }
    None
}

pub(crate) fn layer_key(value: &Bound<'_, PyAny>) -> PyResult<LayerKey> {
    if value.is_none() {
        return Ok(LayerKey::Auto);
    }
    if let Ok(flag) = value.cast::<PyBool>() {
        return if flag.is_true() {
            Err(PyValueError::new_err(
                "key accepts None (auto), False (hidden), str, or Text; True is invalid",
            ))
        } else {
            Ok(LayerKey::Hidden)
        };
    }
    if value.is_instance_of::<PyString>() || value.is_instance_of::<PyText>() {
        return super::text_value(value).map(LayerKey::Label);
    }
    Err(PyTypeError::new_err(
        "key must be None, False, str, or Text",
    ))
}

pub(crate) fn attachment_key(value: &Bound<'_, PyAny>) -> PyResult<Option<LayerKey>> {
    (!super::is_omitted(value))
        .then(|| layer_key(value))
        .transpose()
}

pub(crate) fn layer_key_object(py: Python<'_>, key: &LayerKey) -> PyResult<Py<PyAny>> {
    match key {
        LayerKey::Auto => Ok(py.None()),
        LayerKey::Hidden => Ok(PyBool::new(py, false).to_owned().into_any().unbind()),
        LayerKey::Label(text) => Ok(Py::new(py, PyText::from(text))?.into_any()),
        _ => Err(PyTypeError::new_err("unsupported native series key")),
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "decodes the complete public Python Overlay keyword bundle in one place"
)]
pub(crate) fn build_overlay_options(
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    split: Option<&Bound<'_, PyAny>>,
    split_row: Option<&Bound<'_, PyAny>>,
    split_column: Option<&Bound<'_, PyAny>>,
    split_source: Option<&crate::input::InputRoots>,
    split_copies: usize,
    split_row_scoped: bool,
    frozen_layer: Option<&core::elements::Layer>,
    source_view: Option<&Bound<'_, PyAny>>,
    x_axis: Option<&Bound<'_, PyAny>>,
    y_axis: Option<&Bound<'_, PyAny>>,
    order: Option<&str>,
    before: Option<&Bound<'_, PyAny>>,
    after: Option<&Bound<'_, PyAny>>,
    domain: Option<&str>,
    key: Option<LayerKey>,
    clip: Option<&Bound<'_, PyAny>>,
    name: Option<String>,
    resolve_selection: impl FnOnce(&core::layout::PanelSelection) -> PyResult<ViewTarget>,
) -> PyResult<Overlay> {
    let view_target = extract_view_target_with_selection(facet, target, resolve_selection)?;
    let has_split_grid = split_row.is_some() || split_column.is_some();
    if has_split_grid && !(split_row.is_some() && split_column.is_some()) {
        return Err(PyValueError::new_err(
            "split_row and split_column must be supplied together",
        ));
    }
    let resolve_cat = |v: &Bound<'_, PyAny>,
                       role: &'static str|
     -> PyResult<core::CategoryValues> {
        if let Some(roots) = split_source {
            match roots.resolve_category_strict(v, role, split_copies, split_row_scoped) {
                Ok(cv) => Ok(cv),
                Err(err) => {
                    if let (Ok(col), Some(layer)) = (v.extract::<&str>(), frozen_layer) {
                        if let Some(cv) = resolve_layer_category_column(layer, col) {
                            return Ok(cv);
                        }
                    }
                    Err(err)
                }
            }
        } else if let Ok(col) = v.extract::<&str>() {
            if let Some(cv) = frozen_layer.and_then(|l| resolve_layer_category_column(l, col)) {
                return Ok(cv);
            }
            Err(crate::data_error(format!(
                "{role}: column name {col:?} requires a bound data source on the overlaid object (pass an explicit sequence/Series or bind data on Layer/Plot)"
            )))
        } else {
            crate::input::InputRoots::default().resolve_category_strict(v, role, 1, false)
        }
    };
    let mut overlay = match (view_target, split, split_row.zip(split_column)) {
        (Some(vt), None, None) => Overlay::target(vt),
        (None, Some(sp), None) => Overlay::split(resolve_cat(sp, "overlay split")?),
        (None, None, Some((sr, sc))) => {
            let (row_vals, col_vals) = if let Some(roots) = split_source {
                match roots.resolve_category_pair_strict(
                    sr,
                    "overlay split_row",
                    sc,
                    "overlay split_column",
                    split_copies,
                    split_row_scoped,
                ) {
                    Ok(pair) => pair,
                    Err(err) => {
                        if frozen_layer.is_some() {
                            (
                                resolve_cat(sr, "overlay split_row")?,
                                resolve_cat(sc, "overlay split_column")?,
                            )
                        } else {
                            return Err(err);
                        }
                    }
                }
            } else {
                (
                    resolve_cat(sr, "overlay split_row")?,
                    resolve_cat(sc, "overlay split_column")?,
                )
            };
            Overlay::split_grid(row_vals, col_vals)
        }
        (None, None, None) => Overlay::default(),
        _ => {
            return Err(PyValueError::new_err(
                "specify at most one of facet/target, split, or split_row/split_column",
            ));
        }
    };
    if let Some(sv) = source_view {
        if let Ok(pp) = sv.extract::<PyRef<'_, PyPanelPath>>() {
            overlay = overlay.source_panel(pp.native.clone());
        } else {
            overlay = overlay.source_view(crate::values::data::access::parse_facet_cell(sv)?);
        }
    }
    if let Some(ax) = x_axis {
        if let Ok(s) = ax.extract::<&str>() {
            overlay = match s {
                "x" => overlay.x_axis(AxisRef::X),
                "y" => overlay.x_axis(AxisRef::Y),
                "top" => overlay.x_axis(core::coordinates::AxisSide::Top),
                "bottom" => overlay.x_axis(core::coordinates::AxisSide::Bottom),
                "left" => overlay.x_axis(core::coordinates::AxisSide::Left),
                "right" => overlay.x_axis(core::coordinates::AxisSide::Right),
                other => {
                    return Err(PyValueError::new_err(format!(
                        "axis must be 'x', 'y', 'top', 'bottom', 'left', 'right', or AxisRef; got {other:?}"
                    )));
                }
            };
        } else {
            overlay = overlay.x_axis(super::numeric::coords::extract_axis_ref(ax)?);
        }
    }
    if let Some(ay) = y_axis {
        if let Ok(s) = ay.extract::<&str>() {
            overlay = match s {
                "x" => overlay.y_axis(AxisRef::X),
                "y" => overlay.y_axis(AxisRef::Y),
                "top" => overlay.y_axis(core::coordinates::AxisSide::Top),
                "bottom" => overlay.y_axis(core::coordinates::AxisSide::Bottom),
                "left" => overlay.y_axis(core::coordinates::AxisSide::Left),
                "right" => overlay.y_axis(core::coordinates::AxisSide::Right),
                other => {
                    return Err(PyValueError::new_err(format!(
                        "axis must be 'x', 'y', 'top', 'bottom', 'left', 'right', or AxisRef; got {other:?}"
                    )));
                }
            };
        } else {
            overlay = overlay.y_axis(super::numeric::coords::extract_axis_ref(ay)?);
        }
    }
    if before.is_some() || after.is_some() || order.is_some() {
        let ord = extract_layer_order(before, after, order)?;
        overlay = overlay.order(ord);
    }
    if let Some(d) = domain {
        overlay = overlay.domain(DomainUse::parse_str(d).map_err(native_error)?);
    }
    if let Some(key) = key {
        overlay = overlay.key(key);
    }
    if let Some(c) = clip {
        if let Ok(s) = c.extract::<&str>() {
            let dc = match s {
                "panel" => DataClip::Panel,
                "visible" => DataClip::Visible,
                other => {
                    return Err(PyValueError::new_err(format!(
                        "clip string must be 'panel' or 'visible'; got {other:?}"
                    )));
                }
            };
            overlay = overlay.clip(dc);
        } else if let Ok(dc) = c.extract::<PyRef<'_, PyDataClip>>() {
            overlay = overlay.clip(dc.native.clone());
        } else {
            return Err(PyTypeError::new_err(
                "clip must be 'panel', 'visible', or DataClip",
            ));
        }
    }
    if let Some(n) = name {
        overlay = overlay.name(n);
    }
    Ok(overlay)
}

pub(crate) fn extract_breaks_seq(
    breaks: &Bound<'_, PyAny>,
) -> PyResult<Vec<core::coordinates::AxisInterval>> {
    if breaks.is_instance_of::<pyo3::types::PyString>()
        || breaks.is_instance_of::<pyo3::types::PyBytes>()
    {
        return Err(PyTypeError::new_err("axis breaks must not be str or bytes"));
    }
    let iter = breaks.try_iter()?;
    let mut out = Vec::new();
    for item in iter {
        let item = item?;
        if let Ok(iv) = item.extract::<PyRef<'_, super::numeric::scale::PyAxisInterval>>() {
            out.push(iv.native);
        } else if let Ok(tup) = item.cast::<PyTuple>() {
            if tup.len() != 2 {
                return Err(PyValueError::new_err(
                    "each axis break tuple must have 2 elements (lower, upper)",
                ));
            }
            let lo = numeric_argument(&tup.get_item(0)?)?;
            let hi = numeric_argument(&tup.get_item(1)?)?;
            out.push(core::coordinates::AxisInterval::open(lo, hi).map_err(native_error)?);
        } else {
            return Err(PyTypeError::new_err(
                "each axis break must be an AxisInterval or (lower, upper) 2-tuple",
            ));
        }
    }
    Ok(out)
}

pub(crate) fn measured_window(
    window: &Bound<'_, PyTuple>,
) -> PyResult<core::coordinates::AxisWindow> {
    if window.len() != 2 {
        return Err(PyValueError::new_err("window must be a (min, max) tuple"));
    }
    core::coordinates::AxisWindow::try_from((
        super::data::capture_axis_bound(&window.get_item(0)?)?,
        super::data::capture_axis_bound(&window.get_item(1)?)?,
    ))
    .map_err(native_error)
}

#[expect(
    clippy::too_many_arguments,
    reason = "shared Axis and Plot.axis_in keywords with typed temporal values and explicit clear flags"
)]
pub(crate) fn extract_axis_options(
    window: Option<&Bound<'_, PyAny>>,
    scale: Option<&Bound<'_, PyAny>>,
    reversed: Option<bool>,
    major: Option<&Bound<'_, PyAny>>,
    ticks: Option<&Bound<'_, PyAny>>,
    minor: Option<&Bound<'_, PyAny>>,
    minor_ticks: Option<&Bound<'_, PyAny>>,
    breaks: Option<&Bound<'_, PyAny>>,
    format: Option<&Bound<'_, PyAny>>,
    clear_format: bool,
    minor_format: Option<&Bound<'_, PyAny>>,
    clear_minor_format: bool,
    title: Option<&Bound<'_, PyAny>>,
    visible: Option<bool>,
    unit: Option<&Bound<'_, PyAny>>,
    target_unit: Option<&Bound<'_, PyAny>>,
    equivalency: Option<&crate::values::units::PyEquivalency>,
    clear_units: (bool, bool),
    result_unit: Option<&Bound<'_, PyAny>>,
    clear_result_unit: bool,
) -> PyResult<(core::coordinates::AxisOptions, super::numeric::AxisRoots)> {
    let mut opts = core::coordinates::AxisOptions::default();
    let mut roots = super::numeric::AxisRoots::default();
    if let Some(w) = window {
        if let Ok(s) = w.extract::<&str>() {
            if s != "auto" {
                return Err(PyValueError::new_err(format!(
                    "window string must be 'auto'; got {s:?}"
                )));
            }
            opts = opts.window_auto();
        } else {
            opts = opts
                .window(measured_window(w.cast::<PyTuple>()?)?)
                .map_err(native_error)?;
        }
    }
    if let Some(sc) = scale {
        let (parsed, sc_roots) = super::numeric::scale::extract_axis_scale(sc.py(), sc)?;
        opts = opts.scale(parsed);
        roots.scale = sc_roots;
    }
    if let Some(rev) = reversed {
        opts = opts.reversed(rev);
    }
    if major.is_some() && ticks.is_some() {
        return Err(PyValueError::new_err(
            "pass at most one of `major` or `ticks`",
        ));
    }
    if let Some(m) = major.or(ticks) {
        let py = m.py();
        if let Ok(s) = m.extract::<&str>() {
            if s != "auto" {
                return Err(PyValueError::new_err(format!(
                    "major/ticks string must be 'auto'; got {s:?}"
                )));
            }
            opts = opts.clear_ticks();
        } else if let Ok(gen) = m.extract::<PyRef<'_, crate::values::numeric::PyTickGeneration>>() {
            let (gnative, groots) = gen.snapshot(py)?;
            opts = opts.clear_ticks().generation(gnative);
            roots.generation = groots;
        } else if let Ok(tgen) = m.extract::<PyRef<'_, super::numeric::time::PyTimeTicks>>() {
            let (tnative, troots) = tgen.snapshot(py)?;
            opts = opts.clear_ticks().time_generation(tnative);
            roots.generation = troots;
        } else {
            let exact = crate::input::ticks(m)?;
            opts = opts.axis_ticks(exact).map_err(native_error)?;
        }
    }
    if minor.is_some() && minor_ticks.is_some() {
        return Err(PyValueError::new_err(
            "pass at most one of `minor` or `minor_ticks`",
        ));
    }
    if let Some(mn) = minor.or(minor_ticks) {
        let py_minor = mn.extract::<PyRef<'_, super::numeric::scale::PyMinorTicks>>()?;
        let (mnative, mroots) = py_minor.snapshot(mn.py())?;
        opts = opts.minor_ticks(mnative);
        roots.minor = mroots;
    }
    if let Some(br) = breaks {
        let list = extract_breaks_seq(br)?;
        opts = opts.breaks(list).map_err(native_error)?;
    }
    if clear_format {
        opts = opts.format(None);
    } else if let Some(fmt_obj) = format {
        let (fnative, froots) =
            crate::values::numeric::extract_numeric_format(fmt_obj.py(), fmt_obj)?;
        opts = opts.format(Some(fnative));
        roots.format = froots;
    }
    if clear_minor_format {
        opts = opts.minor_format(None);
        roots.minor.clear();
    } else if let Some(mfmt_obj) = minor_format {
        let (fnative, froots) =
            crate::values::numeric::extract_numeric_format(mfmt_obj.py(), mfmt_obj)?;
        opts = opts.minor_format(Some(fnative));
        roots.minor = froots;
    }
    if let Some(title) = title {
        opts = opts.label(super::text_value(title)?);
    }
    if let Some(vis) = visible {
        opts = opts.visible(vis);
    }
    let opts = apply_axis_units(
        opts,
        unit,
        target_unit,
        equivalency,
        clear_units,
        result_unit,
        clear_result_unit,
    )?;
    Ok((opts, roots))
}

fn apply_axis_units(
    mut opts: core::coordinates::AxisOptions,
    unit: Option<&Bound<'_, PyAny>>,
    target_unit: Option<&Bound<'_, PyAny>>,
    equivalency: Option<&crate::values::units::PyEquivalency>,
    (clear_unit, clear_target_unit): (bool, bool),
    result_unit: Option<&Bound<'_, PyAny>>,
    clear_result_unit: bool,
) -> PyResult<core::coordinates::AxisOptions> {
    if clear_target_unit {
        opts = opts.clear_target_unit();
    }
    if let Some(target) = target_unit {
        let policy = super::units::extract_target(target)?;
        opts = if let Some(relation) = equivalency {
            let fixed = policy
                .fixed_unit()
                .ok_or_else(|| PyValueError::new_err("equivalency requires a fixed target_unit"))?;
            opts.target_unit_with(fixed.clone(), relation.0)
        } else {
            opts.target_unit(policy)
        }
        .map_err(native_error)?;
    } else if equivalency.is_some() {
        return Err(PyValueError::new_err("equivalency requires target_unit"));
    }
    if clear_unit {
        opts = opts.clear_unit();
    } else if let Some(unit) = unit {
        opts = opts
            .unit(super::units::extract_unit(unit)?)
            .map_err(native_error)?;
    }
    if clear_result_unit {
        opts = opts.clear_result_unit();
    } else if let Some(ru) = result_unit {
        opts = opts
            .result_unit(super::units::extract_unit(ru)?)
            .map_err(native_error)?;
    }
    Ok(opts)
}

pub(crate) fn extract_target_refs(value: &Bound<'_, PyAny>) -> PyResult<Vec<ElementRef>> {
    const TARGET_MESSAGE: &str = "targets must be an ElementRef or iterable of ElementRef";
    if let Ok(single) = value.extract::<PyRef<'_, PyElementRef>>() {
        return Ok(vec![single.native.clone()]);
    }
    if value.is_instance_of::<PyString>()
        || value.is_instance_of::<PyBytes>()
        || value.is_instance_of::<PyByteArray>()
    {
        return Err(PyTypeError::new_err(TARGET_MESSAGE));
    }
    let mut out = Vec::new();
    // __iter__ itself can raise a user exception, including TypeError.
    for item in value.try_iter()? {
        let item = item?;
        let r = item
            .cast::<PyElementRef>()
            .map_err(|_| PyTypeError::new_err(TARGET_MESSAGE))?
            .try_borrow()?;
        out.try_reserve(1)
            .map_err(|e| pyo3::exceptions::PyMemoryError::new_err(e.to_string()))?;
        out.push(r.native.clone());
    }
    Ok(out)
}

pub(crate) fn extract_replacement_snapshot(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
) -> PyResult<(ElementSnapshot, callbacks::CallbackRoots)> {
    if let Ok(layer) = value.extract::<PyRef<'_, PyLayer>>() {
        let (native, r) = layer.snapshot_parts(py)?;
        return Ok((ElementSnapshot::Layer(native), r));
    }
    if let Ok(el) = value.extract::<PyRef<'_, PyElement>>() {
        let (native, r) = el.snapshot(py)?;
        return Ok((ElementSnapshot::Element(native), r));
    }
    if let Ok(drawn) = value.extract::<PyRef<'_, PyDrawnElement>>() {
        return Ok((drawn.native.clone().into(), Vec::new()));
    }
    Err(PyTypeError::new_err(
        "replace_element() expects a Layer, Element, or DrawnElement replacement",
    ))
}

pub(crate) fn extract_layer_order(
    before: Option<&Bound<'_, PyAny>>,
    after: Option<&Bound<'_, PyAny>>,
    to: Option<&str>,
) -> PyResult<LayerOrder> {
    let count =
        usize::from(before.is_some()) + usize::from(after.is_some()) + usize::from(to.is_some());
    if count != 1 {
        return Err(PyValueError::new_err(
            "move_elements() requires exactly one of before=, after=, or to='above'|'below'",
        ));
    }
    let parse_anchor_arg = |arg: &Bound<'_, PyAny>| -> PyResult<LayerAnchor> {
        if let Ok(r) = arg.extract::<PyRef<'_, PyElementRef>>() {
            return Ok(LayerAnchor::Ref(r.native.clone()));
        }
        Ok(LayerAnchor::Slot(super::data::access::layer_slot_from_py(
            arg,
        )?))
    };
    if let Some(b) = before {
        return Ok(LayerOrder::Before(parse_anchor_arg(b)?));
    }
    if let Some(a) = after {
        return Ok(LayerOrder::After(parse_anchor_arg(a)?));
    }
    match to.expect("one present") {
        "above" | "front" | "top" => Ok(LayerOrder::Above),
        "below" | "back" | "bottom" => Ok(LayerOrder::Below),
        other => Err(PyValueError::new_err(format!(
            "move_elements(to=...) must be 'above' or 'below'; got {other:?}"
        ))),
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "decodes all 53 strictly typed ElementEdit keywords into native ElementEdit values"
)]
pub(crate) fn extract_edits_dict(
    dict: &Bound<'_, PyDict>,
) -> PyResult<(Vec<ElementEdit>, callbacks::CallbackRoots)> {
    use ElementEditField as F;
    let py = dict.py();
    let mut edits = Vec::with_capacity(dict.len());
    let mut roots: callbacks::CallbackRoots = Vec::new();
    for (k, v) in dict.iter() {
        let key: String = k.extract()?;
        let edit = match key.as_str() {
            "point_color" => {
                if v.is_none() {
                    ElementEdit::clear(F::PointColor)
                } else {
                    let (ch, ch_roots) = extract_color_channel_with_roots(py, &v)?;
                    roots.extend(ch_roots);
                    ElementEdit::point_color(ch)
                }
            }
            "point_size" => {
                if v.is_none() {
                    ElementEdit::clear(F::PointSize)
                } else if let Ok(pair) = v.cast::<PyTuple>() {
                    if pair.len() != 2 {
                        return Err(PyValueError::new_err(
                            "mapped point_size must be (values, SizeScale)",
                        ));
                    }
                    let first = pair.get_item(0)?;
                    let nv = if let Ok(existing) = first.extract::<PyRef<'_, PyNumericValues>>() {
                        existing.native.clone()
                    } else {
                        let raw = callbacks::sequence_with_messages::<Option<f64>>(
                            &first,
                            "point_size values must not be str",
                            "point_size values must be numeric",
                        )?;
                        core::NumericValues::nullable("size", raw)
                    };
                    let sc = pair.get_item(1)?.extract::<PyRef<'_, PySizeScale>>()?;
                    ElementEdit::point_size_mapped(nv, sc.native.clone())
                } else {
                    ElementEdit::point_size(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "point_shape" => {
                if v.is_none() {
                    ElementEdit::clear(F::PointShape)
                } else {
                    ElementEdit::point_shape(Some(extract_point_shape(&v)?))
                }
            }
            "point_alpha" => {
                if v.is_none() {
                    ElementEdit::clear(F::PointAlpha)
                } else {
                    ElementEdit::point_alpha(Some(extract_alpha_encoding(&v)?))
                }
            }
            "point_outline" => {
                if v.is_none() {
                    ElementEdit::clear(F::PointOutline)
                } else {
                    ElementEdit::point_outline(extract_stroke_override(&v)?)
                }
            }
            "stroke" => {
                if v.is_none() {
                    ElementEdit::clear(F::Stroke)
                } else {
                    ElementEdit::stroke(extract_stroke_override(&v)?)
                }
            }
            "line_color" => {
                if v.is_none() {
                    ElementEdit::clear(F::LineColor)
                } else {
                    ElementEdit::line_color(Some(extract_color_channel(&v)?))
                }
            }
            "line_width" => {
                if v.is_none() {
                    ElementEdit::clear(F::LineWidth)
                } else if let Ok(pair) = v.cast::<PyTuple>() {
                    if pair.len() != 2 {
                        return Err(PyValueError::new_err(
                            "mapped line_width must be (values, WidthScale)",
                        ));
                    }
                    let first = pair.get_item(0)?;
                    let nv = if let Ok(existing) = first.extract::<PyRef<'_, PyNumericValues>>() {
                        existing.native.clone()
                    } else {
                        let raw = callbacks::sequence_with_messages::<Option<f64>>(
                            &first,
                            "line_width values must not be str",
                            "line_width values must be numeric",
                        )?;
                        core::NumericValues::nullable("width", raw)
                    };
                    let sc = pair.get_item(1)?.extract::<PyRef<'_, PyWidthScale>>()?;
                    ElementEdit::line_width_mapped(nv, sc.native.clone())
                } else {
                    ElementEdit::line_width(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "line_pattern" => {
                if v.is_none() {
                    ElementEdit::clear(F::LinePattern)
                } else {
                    ElementEdit::line_pattern(Some(extract_line_pattern(&v)?))
                }
            }
            "line_alpha" => {
                if v.is_none() {
                    ElementEdit::clear(F::LineAlpha)
                } else {
                    ElementEdit::line_alpha(Some(extract_alpha_encoding(&v)?))
                }
            }
            "fill" => {
                if v.is_none() {
                    ElementEdit::clear(F::Fill)
                } else {
                    ElementEdit::fill(parse_paint_override(&v)?)
                }
            }
            "fill_color" => {
                if v.is_none() {
                    ElementEdit::clear(F::FillColor)
                } else {
                    ElementEdit::fill_color(Some(extract_color_channel(&v)?))
                }
            }
            "fill_pattern" => {
                if v.is_none() {
                    ElementEdit::clear(F::FillPattern)
                } else {
                    let paint = parse_paint_or_hex(&v)?;
                    if !matches!(paint, core::style::Paint::Hatch(_)) {
                        return Err(native_error(core::Error::Data(
                            "fill_pattern only accepts Paint.hatch(...); use fill for solid, gradient, or tile paints"
                                .into(),
                        )));
                    }
                    ElementEdit::fill_pattern(Some(paint))
                }
            }
            "fill_alpha" => {
                if v.is_none() {
                    ElementEdit::clear(F::FillAlpha)
                } else {
                    ElementEdit::fill_alpha(Some(extract_alpha_encoding(&v)?))
                }
            }
            "outline" => {
                if v.is_none() {
                    ElementEdit::clear(F::Outline)
                } else {
                    ElementEdit::outline(extract_stroke_override(&v)?)
                }
            }
            "edge_color" => {
                if v.is_none() {
                    ElementEdit::clear(F::EdgeColor)
                } else {
                    ElementEdit::edge_color(Some(extract_color_channel(&v)?))
                }
            }
            "edge_width" => {
                if v.is_none() {
                    ElementEdit::clear(F::EdgeWidth)
                } else {
                    ElementEdit::edge_width(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "edge_alpha" => {
                if v.is_none() {
                    ElementEdit::clear(F::EdgeAlpha)
                } else {
                    ElementEdit::edge_alpha(Some(extract_alpha_encoding(&v)?))
                }
            }
            "text_color" => {
                if v.is_none() {
                    ElementEdit::clear(F::TextColor)
                } else {
                    ElementEdit::text_color(Some(extract_color_channel(&v)?))
                }
            }
            "text_alpha" => {
                if v.is_none() {
                    ElementEdit::clear(F::TextAlpha)
                } else {
                    ElementEdit::text_alpha(Some(extract_alpha_encoding(&v)?))
                }
            }
            "font_size" => {
                if v.is_none() {
                    ElementEdit::clear(F::FontSize)
                } else {
                    ElementEdit::font_size(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "rotation" => {
                if v.is_none() {
                    ElementEdit::clear(F::Rotation)
                } else {
                    ElementEdit::rotation(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "hatch_spacing" => {
                if v.is_none() {
                    ElementEdit::clear(F::HatchSpacing)
                } else {
                    ElementEdit::hatch_spacing(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "visible" => {
                if v.is_none() {
                    ElementEdit::clear(F::Visible)
                } else if let Ok(b) = v.cast::<PyBool>() {
                    ElementEdit::visible(b.is_true())
                } else {
                    return Err(PyTypeError::new_err("visible must be bool or None"));
                }
            }
            "line_cap" => {
                if v.is_none() {
                    ElementEdit::clear(F::LineCap)
                } else {
                    ElementEdit::line_cap(parse_line_cap(v.extract::<&str>()?)?)
                }
            }
            "line_join" => {
                if v.is_none() {
                    ElementEdit::clear(F::LineJoin)
                } else {
                    ElementEdit::line_join(parse_line_join(v.extract::<&str>()?)?)
                }
            }
            "miter_limit" => {
                if v.is_none() {
                    ElementEdit::clear(F::MiterLimit)
                } else {
                    ElementEdit::miter_limit(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "fill_rule" => {
                if v.is_none() {
                    ElementEdit::clear(F::FillRule)
                } else {
                    ElementEdit::fill_rule(parse_fill_rule(v.extract::<&str>()?)?)
                }
            }
            "path_effects" => {
                if v.is_none() {
                    ElementEdit::clear(F::PathEffects)
                } else if v.is_instance_of::<PyString>() || v.is_instance_of::<PyBytes>() {
                    return Err(PyTypeError::new_err(
                        "path_effects must be a sequence of PathEffect, not str or bytes",
                    ));
                } else {
                    let mut list: Vec<PathEffect> = Vec::new();
                    for item in v.try_iter()? {
                        let pe = item?.extract::<PyRef<'_, PyPathEffect>>()?;
                        list.push(pe.native.clone());
                    }
                    if list.is_empty() {
                        ElementEdit::clear(F::PathEffects)
                    } else {
                        ElementEdit::path_effects(list)
                    }
                }
            }
            "opacity" => {
                if v.is_none() {
                    ElementEdit::clear(F::Opacity)
                } else {
                    ElementEdit::opacity(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "blend" => {
                if v.is_none() {
                    ElementEdit::clear(F::Blend)
                } else {
                    ElementEdit::blend(parse_blend(v.extract::<&str>()?)?)
                }
            }
            "isolation" => {
                if v.is_none() {
                    ElementEdit::clear(F::Isolation)
                } else {
                    ElementEdit::isolation(parse_isolation(v.extract::<&str>()?)?)
                }
            }
            "text_style" => {
                if v.is_none() {
                    ElementEdit::clear(F::TextStyle)
                } else {
                    let ts = v.extract::<PyRef<'_, PyTextTheme>>()?;
                    ElementEdit::text_style(ts.native.clone())
                }
            }
            "family" => {
                if v.is_none() {
                    ElementEdit::clear(F::Family)
                } else {
                    ElementEdit::family(super::font::font_stack(&v)?)
                }
            }
            "weight" => {
                if v.is_none() {
                    ElementEdit::clear(F::Weight)
                } else {
                    ElementEdit::weight(parse_weight(v.extract::<&str>()?)?)
                }
            }
            "line_height" => {
                if v.is_none() {
                    ElementEdit::clear(F::LineHeight)
                } else {
                    ElementEdit::line_height(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "text_layout" => {
                if v.is_none() {
                    ElementEdit::clear(F::TextLayout)
                } else {
                    let tl = v.extract::<PyRef<'_, PyTextLayout>>()?;
                    ElementEdit::text_layout(tl.native.clone())
                }
            }
            "point_layer_color" => {
                if v.is_none() {
                    ElementEdit::clear(F::PointLayerColor)
                } else {
                    ElementEdit::point_layer_color(parse_color_or_hex(&v)?)
                }
            }
            "point_layer_radius" => {
                if v.is_none() {
                    ElementEdit::clear(F::PointLayerRadius)
                } else {
                    let r: u32 = numeric_argument(&v)?;
                    ElementEdit::point_layer_radius(r).map_err(native_error)?
                }
            }
            "point_layer_alpha" => {
                if v.is_none() {
                    ElementEdit::clear(F::PointLayerAlpha)
                } else {
                    ElementEdit::point_layer_alpha(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "significance_mark_style" => {
                if v.is_none() {
                    ElementEdit::clear(F::SignificanceMarkStyle)
                } else {
                    let sm = v.extract::<PyRef<'_, PySignificanceMarkStyle>>()?;
                    ElementEdit::significance_mark_style(sm.native)
                }
            }
            "bar_width" => {
                if v.is_none() {
                    ElementEdit::clear(F::BarWidth)
                } else {
                    ElementEdit::bar_width(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "body_width" => {
                if v.is_none() {
                    ElementEdit::clear(F::BodyWidth)
                } else {
                    ElementEdit::body_width(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "arrow" => {
                if v.is_none() {
                    ElementEdit::clear(F::Arrow)
                } else {
                    let ar = v.extract::<PyRef<'_, PyArrowStyle>>()?;
                    ElementEdit::arrow(ar.native)
                }
            }
            "bracket_depth_px" => {
                if v.is_none() {
                    ElementEdit::clear(F::BracketDepthPx)
                } else {
                    ElementEdit::bracket_depth_px(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "bracket_offset_px" => {
                if v.is_none() {
                    ElementEdit::clear(F::BracketOffsetPx)
                } else {
                    ElementEdit::bracket_offset_px(numeric_argument(&v)?).map_err(native_error)?
                }
            }
            "text" => {
                if v.is_none() {
                    ElementEdit::clear(F::Text)
                } else if let Ok(t) = v.extract::<PyRef<'_, PyText>>() {
                    ElementEdit::text(t.native.clone())
                } else {
                    ElementEdit::text(core::Text::new(v.extract::<String>()?))
                }
            }
            "text_anchor" => {
                if v.is_none() {
                    ElementEdit::clear(F::TextAnchor)
                } else {
                    ElementEdit::text_anchor(parse_anchor(&v)?)
                }
            }
            "text_offset" => {
                if v.is_none() {
                    ElementEdit::clear(F::TextOffset)
                } else {
                    ElementEdit::text_offset(extract_offset_pair(&v, "text_offset")?)
                        .map_err(native_error)?
                }
            }
            "transform" => {
                if v.is_none() {
                    ElementEdit::clear(F::Transform)
                } else if let Ok(s) = v.extract::<String>() {
                    let tf = match s.as_str() {
                        "data" => core::coordinates::Transform2D::data(),
                        "panel" => core::coordinates::Transform2D::panel(),
                        "figure" => core::coordinates::Transform2D::figure(),
                        _ => {
                            return Err(native_error(core::Error::Data(
                                format!(
                                    "unknown transform shorthand {s:?}; expected 'data', 'panel', 'figure', or Transform2D"
                                )
                                .into(),
                            )));
                        }
                    };
                    ElementEdit::transform(tf)
                } else {
                    let tf = v.extract::<PyRef<'_, PyTransform2D>>()?;
                    ElementEdit::transform(tf.native.clone())
                }
            }
            "placement_anchor" => {
                if v.is_none() {
                    ElementEdit::clear(F::PlacementAnchor)
                } else {
                    ElementEdit::placement_anchor(parse_anchor(&v)?)
                }
            }
            "placement_offset" => {
                if v.is_none() {
                    ElementEdit::clear(F::PlacementOffset)
                } else {
                    ElementEdit::placement_offset(extract_offset_pair(&v, "placement_offset")?)
                        .map_err(native_error)?
                }
            }
            "clip" => {
                if v.is_none() {
                    ElementEdit::clear(F::Clip)
                } else if let Ok(s) = v.extract::<String>() {
                    let cl = match s.as_str() {
                        "panel" => core::coordinates::DataClip::Panel,
                        "visible" => core::coordinates::DataClip::Visible,
                        _ => {
                            return Err(native_error(core::Error::Data(
                                format!(
                                    "unknown clip shorthand {s:?}; expected 'panel', 'visible', or DataClip"
                                )
                                .into(),
                            )));
                        }
                    };
                    ElementEdit::clip(cl)
                } else {
                    let cl = v.extract::<PyRef<'_, PyDataClip>>()?;
                    ElementEdit::clip(cl.native.clone())
                }
            }
            other => {
                return Err(PyTypeError::new_err(format!(
                    "edit_elements() got an unexpected keyword argument {other:?}"
                )));
            }
        };
        edits.push(edit);
    }
    Ok((edits, roots))
}

// ── Picking types (canonical module: lichtung_plot.elements) ─────────────────

#[pyclass(
    name = "FrameId",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PyFrameId {
    pub(crate) native: FrameId,
}

#[pyclass(
    name = "PickedPart",
    module = "lichtung_plot.elements",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyPickedPart {
    pub(crate) native: PickedPart,
}

#[pymethods]
impl PyPickedPart {
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        geometry_kind_object(py, self.native.kind())
    }

    #[getter]
    fn member_key(&self) -> Option<PyMemberKey> {
        self.native
            .member_key()
            .cloned()
            .map(|native| PyMemberKey { native })
    }

    #[getter]
    fn axis(&self) -> Option<PyAxisRef> {
        self.native
            .axis()
            .cloned()
            .map(|native| PyAxisRef { native })
    }

    #[getter]
    fn side(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        side_enum_object(py, self.native.side())
    }

    #[getter]
    fn ink_bounds(&self) -> Option<PyRect> {
        self.native.ink_bounds().map(|native| PyRect { native })
    }

    #[getter]
    fn visible_bounds(&self) -> Option<PyRect> {
        self.native.visible_bounds().map(|native| PyRect { native })
    }
}

fn data_position_to_py(
    py: Python<'_>,
    pos: Option<&core::coordinates::DataPosition>,
) -> PyResult<Py<PyAny>> {
    match pos {
        Some(p) => Ok(Py::new(
            py,
            crate::values::text::PyDataPosition { native: p.clone() },
        )?
        .into_any()),
        None => Ok(py.None()),
    }
}

fn capture_pick_coordinate(
    value: &Bound<'_, PyAny>,
    kind: core::elements::PickAxisKind,
) -> PyResult<core::coordinates::DataCoordinate> {
    if let Ok(coord) = value.extract::<PyRef<'_, crate::values::text::PyDataCoordinate>>() {
        return Ok(coord.native.clone());
    }
    match kind {
        core::elements::PickAxisKind::Numeric => {
            let num = super::units::coordinate(value)?;
            core::coordinates::DataCoordinate::numeric(num).map_err(native_error)
        }
        core::elements::PickAxisKind::Date => match crate::values::data::capture_axis_value(value)?
        {
            core::coordinates::AxisValue::Date(d) => Ok(core::coordinates::DataCoordinate::date(d)),
            _ => Err(PyTypeError::new_err("expected datetime.date for date axis")),
        },
        core::elements::PickAxisKind::Instant => {
            match crate::values::data::capture_axis_value(value)? {
                core::coordinates::AxisValue::Instant(ts) => {
                    Ok(core::coordinates::DataCoordinate::instant(ts))
                }
                _ => Err(PyTypeError::new_err(
                    "expected Timestamp or timezone-aware datetime for instant axis",
                )),
            }
        }
        core::elements::PickAxisKind::Duration => {
            match crate::values::data::capture_axis_value(value)? {
                core::coordinates::AxisValue::Duration(dur) => {
                    Ok(core::coordinates::DataCoordinate::duration(dur))
                }
                _ => Err(PyTypeError::new_err(
                    "expected Duration or datetime.timedelta for duration axis",
                )),
            }
        }
        core::elements::PickAxisKind::Categorical => Ok(core::coordinates::DataCoordinate::key(
            crate::values::data::capture_key(value)?,
        )),
    }
}

#[pyclass(
    name = "PickedElement",
    module = "lichtung_plot.elements",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyPickedElement {
    pub(crate) native: PickedElement,
}

#[pymethods]
impl PyPickedElement {
    #[getter]
    fn placement_index(&self) -> Option<usize> {
        self.native.placement_index()
    }

    #[getter]
    fn frame_id(&self) -> PyFrameId {
        PyFrameId {
            native: self.native.frame_id().clone(),
        }
    }

    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.panel().clone(),
        }
    }

    #[getter]
    fn layer_slot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.layer_slot() {
            Some(s) => layer_slot_object(py, s),
            None => Ok(py.None()),
        }
    }

    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        role_enum_object(py, self.native.role())
    }

    #[getter]
    fn geometry_kinds<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let items: Vec<_> = self
            .native
            .geometry_kinds()
            .iter()
            .map(|&k| geometry_kind_object(py, k))
            .collect::<PyResult<_>>()?;
        PyTuple::new(py, items)
    }

    #[getter]
    fn declaration(&self) -> Option<PyElementRef> {
        self.native
            .declaration()
            .cloned()
            .map(|native| PyElementRef { native })
    }

    #[getter]
    fn reference(&self) -> Option<PyElementRef> {
        self.native
            .reference()
            .cloned()
            .map(|native| PyElementRef { native })
    }

    #[getter]
    fn group_key(&self) -> Option<PyGroupKey> {
        self.native
            .group_key()
            .cloned()
            .map(|native| PyGroupKey { native })
    }

    #[getter]
    fn member_key(&self) -> Option<PyMemberKey> {
        self.native
            .member_key()
            .cloned()
            .map(|native| PyMemberKey { native })
    }

    #[getter]
    fn source_members(&self) -> Option<crate::values::data::access::PySourceMembers> {
        self.native
            .source_members()
            .cloned()
            .map(|native| crate::values::data::access::PySourceMembers { native })
    }

    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match self.native.source_rows() {
            Some(sr) => Ok(Some(PyTuple::new(py, sr.as_slice().iter().copied())?)),
            None => Ok(None),
        }
    }

    #[getter]
    fn data_position(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        data_position_to_py(py, self.native.data_position())
    }

    #[getter]
    fn draw_order(&self) -> usize {
        self.native.draw_order()
    }

    #[getter]
    fn ink_bounds(&self) -> Option<PyRect> {
        self.native.ink_bounds().map(|native| PyRect { native })
    }

    #[getter]
    fn visible_bounds(&self) -> Option<PyRect> {
        self.native.visible_bounds().map(|native| PyRect { native })
    }

    #[getter]
    fn parts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .parts()
                .iter()
                .cloned()
                .map(|native| PyPickedPart { native }),
        )
    }
}

#[pyclass(
    name = "Hit",
    module = "lichtung_plot.elements",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyHit {
    pub(crate) native: Hit,
}

#[pymethods]
impl PyHit {
    #[getter]
    fn placement_index(&self) -> Option<usize> {
        self.native.placement_index()
    }

    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.panel().clone(),
        }
    }

    #[getter]
    fn layer_slot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.layer_slot() {
            Some(s) => layer_slot_object(py, s),
            None => Ok(py.None()),
        }
    }

    #[getter]
    fn source_members(&self) -> Option<crate::values::data::access::PySourceMembers> {
        self.native
            .source_members()
            .cloned()
            .map(|native| crate::values::data::access::PySourceMembers { native })
    }

    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match self.native.source_rows() {
            Some(sr) => Ok(Some(PyTuple::new(py, sr.as_slice().iter().copied())?)),
            None => Ok(None),
        }
    }

    #[getter]
    fn data_position(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        data_position_to_py(py, self.native.data_position())
    }

    #[getter]
    fn element(&self) -> Option<PyPickedElement> {
        self.native
            .element()
            .cloned()
            .map(|native| PyPickedElement { native })
    }

    /// Guide ink from this frame, or None for an element hit.
    #[getter]
    fn guide(&self) -> Option<PyGuideHit> {
        self.native.guide().cloned().map(PyGuideHit)
    }

    /// Table cell from this frame, or None for an element or guide hit.
    #[getter]
    fn cell(&self) -> Option<PyCellHit> {
        self.native.cell().cloned().map(PyCellHit::from_native)
    }

    #[getter]
    fn css_position(&self) -> (f64, f64) {
        self.native.css_position()
    }
}

#[pyclass(
    name = "DrawnSelector",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyDrawnSelector {
    pub(crate) native: core::elements::DrawnSelector,
}

#[pymethods]
impl PyDrawnSelector {
    #[new]
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors full 36a DrawnSelector narrowing fields"
    )]
    #[pyo3(signature = (
        *,
        panel = None,
        slot = None,
        name = None,
        role = None,
        side = None,
        axis = None,
        element_path = None,
        row_id = None,
        row_slot = None,
        group = None,
        member = None,
    ))]
    fn new(
        panel: Option<&Bound<'_, PyAny>>,
        slot: Option<&Bound<'_, PyAny>>,
        name: Option<String>,
        role: Option<&Bound<'_, PyAny>>,
        side: Option<&Bound<'_, PyAny>>,
        axis: Option<&Bound<'_, PyAny>>,
        element_path: Option<Vec<usize>>,
        row_id: Option<usize>,
        row_slot: Option<usize>,
        group: Option<&Bound<'_, PyAny>>,
        member: Option<&PyMemberKey>,
    ) -> PyResult<Self> {
        let mut sel = core::elements::DrawnSelector::new();
        if let Some(p) = panel {
            sel.panel = Some(super::data::access::panel_selector(p)?);
        }
        if let Some(s) = slot {
            if let Ok(raw) = s.extract::<&str>() {
                if raw == "primary" {
                    sel.slot = Some(LayerSlot::Primary);
                } else {
                    return Err(PyValueError::new_err(format!(
                        "DrawnSelector slot must be 'primary', LayerSlot, or non-negative int; got {raw:?}"
                    )));
                }
            } else {
                sel.slot = Some(super::data::access::layer_slot_from_py(s)?);
            }
        }
        if let Some(n) = name {
            if n.is_empty() {
                return Err(PyValueError::new_err(
                    "DrawnSelector name must not be empty",
                ));
            }
            sel.name = Some(n);
        }
        if let Some(r) = role {
            let raw = if let Ok(s) = r.extract::<String>() {
                s
            } else {
                enum_value(r, "lichtung_plot.elements", "ElementRole")?
            };
            sel.role =
                Some(core::elements::ElementRole::from_name(&raw).ok_or_else(|| {
                    PyValueError::new_err(format!("unknown ElementRole {raw:?}"))
                })?);
        }
        if let Some(sd) = side {
            let raw = if let Ok(s) = sd.extract::<String>() {
                s
            } else {
                enum_value(sd, "lichtung_plot.elements", "ElementSide")?
            };
            sel.side =
                Some(core::elements::ElementSide::from_name(&raw).ok_or_else(|| {
                    PyValueError::new_err(format!("unknown ElementSide {raw:?}"))
                })?);
        }
        if let Some(ax) = axis {
            sel.axis = Some(super::numeric::coords::extract_axis_ref(ax)?);
        }
        if let Some(ep) = element_path {
            if ep.is_empty() {
                return Err(PyValueError::new_err(
                    "DrawnSelector element_path must not be empty when supplied",
                ));
            }
            sel.element_path = ep;
        }
        let sel_count = usize::from(row_id.is_some())
            + usize::from(row_slot.is_some())
            + usize::from(group.is_some())
            + usize::from(member.is_some());
        if sel_count > 1 {
            return Err(PyValueError::new_err(
                "DrawnSelector row_id, row_slot, group, and member are mutually exclusive",
            ));
        }
        if let Some(id) = row_id {
            sel.selection = Some(ElementSelection::RowId(id));
        } else if let Some(slot_idx) = row_slot {
            sel.selection = Some(ElementSelection::RowSlot(slot_idx));
        } else if let Some(g) = group {
            sel.selection = Some(ElementSelection::Group(extract_group_key(g)?));
        } else if let Some(m) = member {
            sel.selection = Some(ElementSelection::Member(m.native.clone()));
        }
        if !sel.is_non_empty() {
            return Err(PyValueError::new_err(
                "DrawnSelector requires at least one narrowing constraint",
            ));
        }
        Ok(Self { native: sel })
    }

    #[getter]
    fn name(&self) -> Option<&str> {
        self.native.name.as_deref()
    }

    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .role
            .map(|r| role_enum_object(py, r))
            .transpose()
    }

    #[getter]
    fn side(&self) -> Option<&'static str> {
        self.native.side.map(core::elements::ElementSide::as_str)
    }

    #[getter]
    fn element_path(&self) -> Vec<usize> {
        self.native.element_path.clone()
    }

    #[getter]
    fn row_id(&self) -> Option<usize> {
        match &self.native.selection {
            Some(ElementSelection::RowId(id)) => Some(*id),
            _ => None,
        }
    }

    #[getter]
    fn row_slot(&self) -> Option<usize> {
        match &self.native.selection {
            Some(ElementSelection::RowSlot(s)) => Some(*s),
            _ => None,
        }
    }

    #[getter]
    fn is_non_empty(&self) -> bool {
        self.native.is_non_empty()
    }
}

#[pyclass(name = "PickFrame", module = "lichtung_plot.elements", weakref)]
pub(crate) struct PyPickFrame {
    pub(crate) native: PickFrame,
    pub(crate) roots: callbacks::CallbackRoots,
}

impl PyPickFrame {
    pub(crate) fn with_roots(native: PickFrame, roots: callbacks::CallbackRoots) -> Self {
        Self { native, roots }
    }
}

#[pymethods]
impl PyPickFrame {
    #[getter]
    fn frame_id(&self) -> PyFrameId {
        PyFrameId {
            native: self.native.frame_id().clone(),
        }
    }

    #[getter]
    fn output(&self, py: Python<'_>) -> PyResult<PyOutput> {
        let roots = callbacks::clone_roots(py, &self.roots)?;
        Ok(PyOutput::with_roots(self.native.output().clone(), roots))
    }

    #[getter]
    fn elements<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .elements()
                .iter()
                .cloned()
                .map(|native| PyPickedElement { native }),
        )
    }

    #[pyo3(signature = (x, y, *, radius=0.0))]
    fn hit_test<'py>(
        &self,
        py: Python<'py>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] x: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] y: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] radius: f64,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let hits = self
            .native
            .hit_test_with_radius((x, y), radius)
            .map_err(native_error)?;
        PyTuple::new(py, hits.into_iter().map(|native| PyHit { native }))
    }

    #[pyo3(signature = (x, y=None, *, panel=None))]
    fn project(
        slf: &Bound<'_, Self>,
        x: &Bound<'_, PyAny>,
        y: Option<&Bound<'_, PyAny>>,
        panel: Option<&PyPanelPath>,
    ) -> PyResult<Option<(f64, f64)>> {
        let py = slf.py();
        let (native, pins) = {
            let inner = slf.try_borrow()?;
            callbacks::ensure_live(py, &inner.roots)?;
            (
                inner.native.clone(),
                callbacks::clone_roots(py, &inner.roots)?,
            )
        };
        let panel_owned = panel.map(|p| p.native.clone());
        let position = if let Some(y_val) = y {
            let kinds = native
                .axis_kinds(panel_owned.as_ref())
                .map_err(native_error)?;
            core::coordinates::DataPosition::new(
                capture_pick_coordinate(x, kinds[0])?,
                capture_pick_coordinate(y_val, kinds[1])?,
            )
        } else if let Ok(pos) = x.extract::<PyRef<'_, crate::values::text::PyDataPosition>>() {
            pos.native.clone()
        } else {
            return Err(PyTypeError::new_err(
                "project() expects (x, y) coordinates or a single DataPosition argument",
            ));
        };
        callbacks::with_operation(
            py,
            pins,
            None,
            core::operation::OperationOptions::default(),
            move |_| match &panel_owned {
                Some(p) => native.project_in(p, &position),
                None => native.project(&position),
            },
        )
    }

    #[pyo3(signature = (x, y, *, panel=None))]
    fn unproject(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] x: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] y: f64,
        panel: Option<&PyPanelPath>,
    ) -> PyResult<PyInverse2D> {
        let py = slf.py();
        let (native, pins) = {
            let inner = slf.try_borrow()?;
            callbacks::ensure_live(py, &inner.roots)?;
            (
                inner.native.clone(),
                callbacks::clone_roots(py, &inner.roots)?,
            )
        };
        let panel_owned = panel.map(|p| p.native.clone());
        let inv = callbacks::with_operation(
            py,
            pins,
            None,
            core::operation::OperationOptions::default(),
            move |_| match &panel_owned {
                Some(p) => native.unproject_in(p, (x, y)),
                None => native.unproject((x, y)),
            },
        )?;
        Ok(PyInverse2D::from_positioned(inv))
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = if let Ok(mut inner) = slf.try_borrow_mut() {
            Some(std::mem::take(&mut inner.roots))
        } else {
            None
        };
        drop(dropped);
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let _ = (
        AxisRef::X,
        DataClip::Panel,
        Transform2D::local,
        LayerSlot::Primary,
    );
    module.add_class::<PyColorChannel>()?;
    module.add_class::<PyMemberKey>()?;
    module.add_class::<super::intervals::PyIntervalSelection>()?;
    module.add_class::<PyElementSelection>()?;
    module.add_class::<PyElementInfo>()?;
    module.add_class::<PyElementProperties>()?;
    module.add_class::<PyFrameId>()?;
    module.add_class::<PyPickedPart>()?;
    module.add_class::<PyPickedElement>()?;
    module.add_class::<PyHit>()?;
    module.add_class::<PyPickFrame>()?;
    module.add_class::<PyDrawnSelector>()?;
    module.add_class::<PyDrawnElement>()
}
