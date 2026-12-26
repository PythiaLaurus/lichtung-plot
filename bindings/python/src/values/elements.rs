//! Native vector geometry, paint, compositing, path effects, transforms, and elements (`01`/`03`/`03a`/`04`/`27bk`/`27bm`/`27cb`).

pub(crate) mod mapping;
mod path_text;

use lichtung_plot as core;
use lichtung_plot::{
    coordinates::{Affine2D, DataClip, DataCoordinate, DataPosition, Transform2D},
    data::{AxisValues, RawKey, SourceRows},
    elements::{
        AngleUnit, ArcEnd, BracketShape, BracketSide, BracketSpec, ConnectorSpec, CurveShape,
        CustomElementContext, CustomElementScope, Element, Geometry2D, GuideRangeEffect,
        ImageOrigin, ImageSampling, InterpolationStage, LineSpace, MultiPolygon, Path2D, PixelData,
        Polygon,
    },
    layout::Rect,
    style::{
        ArrowEnds, ArrowHead, ArrowStyle, BlendMode, ColorStop, DashUnit, FillRule, Isolation,
        LineCap, LineJoin, LinePattern, Paint, PaintSpace, PathEffect, PointShape, SpreadMode,
        Stroke, StrokeSpace, StyleOverride,
    },
    CategoryValues, NumericValues,
};
use pyo3::{
    exceptions::{PyRuntimeError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyBool, PyFloat, PyInt, PyString, PyTuple},
    PyTraverseError, PyVisit,
};

use super::composition::PyImageAsset;
use super::data::{
    access::PyAxisValues, key_object, PyCategoryValues, PyDateValues, PyDurationValues,
    PyNumericValues, PyTimeValues,
};
use super::layout_report::{PyInkExtent, PyRect};
use super::numeric::coords::extract_axis_ref;
use super::placement::{parse_anchor, PyPlacePoint};
use super::text::{PyDataCoordinate, PyDataPosition};
use super::theme::PyColor;
use super::units::{coordinate, coordinate_pair, PyQuantity};
use super::{PyText, PyTextPosition};
use crate::callbacks::{self, CallbackRoots};
use crate::input::numeric_argument;
use crate::native_error;

const ELEMENTS: &str = "lichtung_plot.elements";
const STYLE: &str = "lichtung_plot.style";
const COORDS: &str = "lichtung_plot.coordinates";

fn cleared_element() -> PyErr {
    PyRuntimeError::new_err("this Element has been cleared by garbage collection")
}

fn extract_pair(value: &Bound<'_, PyAny>, label: &str) -> PyResult<(f64, f64)> {
    let items = super::units::coordinate_items(value, label)?;
    Ok((numeric_argument(&items[0])?, numeric_argument(&items[1])?))
}

fn extract_points(value: &Bound<'_, PyAny>, label: &str) -> PyResult<Vec<(f64, f64)>> {
    if value.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(format!("{label} must not be str")));
    }
    value
        .try_iter()
        .map_err(|_| PyTypeError::new_err(format!("{label} must be an iterable of (x, y) pairs")))?
        .map(|item| extract_pair(&item?, label))
        .collect()
}

fn extract_f64_vec(value: &Bound<'_, PyAny>, label: &str) -> PyResult<Vec<f64>> {
    if value.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(format!("{label} must not be str")));
    }
    value
        .try_iter()
        .map_err(|_| PyTypeError::new_err(format!("{label} must be an iterable of numbers")))?
        .map(|item| numeric_argument::<f64>(&item?))
        .collect()
}

fn extract_arc_end(stop: Option<f64>, sweep: Option<f64>) -> PyResult<ArcEnd> {
    match (stop, sweep) {
        (Some(v), None) => Ok(ArcEnd::stop(v)),
        (None, Some(v)) => Ok(ArcEnd::sweep(v)),
        (Some(_), Some(_)) => Err(PyValueError::new_err(
            "arc requires exactly one of stop= or sweep=, not both",
        )),
        (None, None) => Err(PyValueError::new_err("arc requires either stop= or sweep=")),
    }
}

fn extract_color(value: &Bound<'_, PyAny>) -> PyResult<core::Color> {
    super::color_scales::extract_color_any(value)
}

pub(crate) fn extract_paint(value: &Bound<'_, PyAny>) -> PyResult<Paint> {
    if let Ok(p) = value.extract::<PyRef<'_, PyPaint>>() {
        return Ok(p.native.clone());
    }
    if value.is_instance_of::<PyString>() {
        return extract_color(value).map(Paint::Solid);
    }
    if let Ok(c) = extract_color(value) {
        return Ok(Paint::Solid(c));
    }
    Err(PyTypeError::new_err(
        "expected Paint, Color, OpaqueColor, or hex/namespaced color string",
    ))
}

pub(crate) fn extract_line_pattern(value: &Bound<'_, PyAny>) -> PyResult<LinePattern> {
    if let Ok(p) = value.extract::<PyRef<'_, PyLinePattern>>() {
        return Ok(p.native.clone());
    }
    if let Ok(name) = value.extract::<&str>() {
        return super::policy::line_pattern(name);
    }
    Err(PyTypeError::new_err(
        "pattern must be a LinePattern or 'solid', 'short_dash', 'medium_dash', or 'dashed'",
    ))
}

pub(crate) fn extract_point_shape(value: &Bound<'_, PyAny>) -> PyResult<PointShape> {
    if let Ok(s) = value.extract::<PyRef<'_, PyPointShape>>() {
        return Ok(s.native.clone());
    }
    if let Ok(name) = value.extract::<&str>() {
        return super::policy::point_shape(name);
    }
    Err(PyTypeError::new_err(
        "point shape must be a PointShape or one of 'circle', 'square', 'diamond', 'triangle_up', 'triangle_down', 'plus', 'cross', 'asterisk', 'hollow_circle', 'hollow_square', 'hollow_triangle_up', 'hollow_diamond'",
    ))
}

pub(crate) fn extract_transform(value: &Bound<'_, PyAny>) -> PyResult<Transform2D> {
    if let Ok(t) = value.extract::<PyRef<'_, PyTransform2D>>() {
        return Ok(t.native.clone());
    }
    if let Ok(name) = value.extract::<&str>() {
        return Transform2D::from_name(name).map_err(native_error);
    }
    Err(PyTypeError::new_err(
        "transform must be a Transform2D or one of 'data', 'panel', 'figure', 'panel_px', 'figure_px', 'local'",
    ))
}

pub(crate) fn extract_clip(value: &Bound<'_, PyAny>) -> PyResult<DataClip> {
    if let Ok(c) = value.extract::<PyRef<'_, PyDataClip>>() {
        return Ok(c.native.clone());
    }
    if let Ok(name) = value.extract::<&str>() {
        return match name {
            "panel" => Ok(DataClip::Panel),
            "visible" => Ok(DataClip::Visible),
            other => Err(PyValueError::new_err(format!(
                "clip string must be 'panel' or 'visible'; got {other:?}"
            ))),
        };
    }
    Err(PyTypeError::new_err(
        "clip must be a DataClip, 'panel', or 'visible'",
    ))
}

pub(crate) fn extract_geometry(value: &Bound<'_, PyAny>) -> PyResult<Geometry2D> {
    if let Ok(g) = value.extract::<PyRef<'_, PyGeometry2D>>() {
        return Ok(g.native.clone());
    }
    if let Ok(p) = value.extract::<PyRef<'_, PyPolygon>>() {
        return Ok(Geometry2D::Polygon(p.native.clone()));
    }
    if let Ok(mp) = value.extract::<PyRef<'_, PyMultiPolygon>>() {
        return Ok(Geometry2D::MultiPolygon(mp.native.clone()));
    }
    if let Ok(path) = value.extract::<PyRef<'_, PyPath2D>>() {
        return Ok(Geometry2D::Path(path.native.clone()));
    }
    Err(PyTypeError::new_err(
        "expected Path2D, Polygon, MultiPolygon, or Geometry2D",
    ))
}

/// Convert a direct Python geometry wrapper through the same Element snapshot
/// route used by native geometry declarations, preserving its exact geometry kind.
pub(crate) fn extract_geometry_snapshot(
    value: &Bound<'_, PyAny>,
) -> PyResult<Option<core::elements::ElementSnapshot>> {
    macro_rules! geometry_snapshot {
        ($ty:ty) => {
            if value.is_instance_of::<$ty>() {
                let geometry = value.extract::<PyRef<'_, $ty>>()?.native.clone();
                return Ok(Some(core::elements::ElementSnapshot::from(geometry)));
            }
        };
    }
    geometry_snapshot!(PyGeometry2D);
    geometry_snapshot!(PyPolygon);
    geometry_snapshot!(PyMultiPolygon);
    geometry_snapshot!(PyPath2D);
    Ok(None)
}

fn apply_paint_template_args(
    py: Python<'_>,
    mut element: Element,
    roots: &mut CallbackRoots,
    fill: Option<&Bound<'_, PyAny>>,
    line_color: Option<&Bound<'_, PyAny>>,
) -> PyResult<Element> {
    if let Some(value) = line_color {
        if let Ok(expression) = value.extract::<PyRef<'_, mapping::PyMappingExpression>>() {
            roots.extend(callbacks::clone_live_roots(py, &expression.roots)?);
            element = element.line_color(expression.native.clone());
        } else {
            element = element.line_color(super::color_scales::extract_color_any(value)?);
        }
    }
    if let Some(value) = fill {
        if let Ok(expression) = value.extract::<PyRef<'_, mapping::PyMappingExpression>>() {
            roots.extend(callbacks::clone_live_roots(py, &expression.roots)?);
            element = element.fill(expression.native.clone());
        } else {
            element = element.fill(extract_fill_override(value)?);
        }
    }
    Ok(element)
}

fn with_paint_template_args(
    py: Python<'_>,
    mut element: PyElement,
    fill: Option<&Bound<'_, PyAny>>,
    line_color: Option<&Bound<'_, PyAny>>,
) -> PyResult<PyElement> {
    if fill.is_none() && line_color.is_none() {
        return Ok(element);
    }
    let native = element
        .native
        .take()
        .ok_or_else(|| PyRuntimeError::new_err("element snapshot is no longer live"))?;
    let mut roots = element.roots;
    let updated = apply_paint_template_args(py, native, &mut roots, fill, line_color)?;
    let (selected, _) = callbacks::ElementCallbacks::index(py, &roots)?.select(py, &updated)?;
    Ok(PyElement {
        native: Some(updated),
        roots: selected,
        layout_root: element.layout_root,
        crossbar_columns: element.crossbar_columns,
    })
}

pub(crate) fn extract_fill_override(value: &Bound<'_, PyAny>) -> PyResult<StyleOverride<Paint>> {
    if value.is_none() {
        return Ok(StyleOverride::Inherited);
    }
    if let Ok(b) = value.cast::<PyBool>() {
        return if b.is_true() {
            Err(PyValueError::new_err(
                "fill accepts Paint, Color, OpaqueColor, color string, False (disable), or None (inherit)",
            ))
        } else {
            Ok(StyleOverride::Disabled)
        };
    }
    Ok(StyleOverride::Set(extract_paint(value)?))
}

pub(crate) fn extract_stroke_override(value: &Bound<'_, PyAny>) -> PyResult<StyleOverride<Stroke>> {
    if value.is_none() {
        return Ok(StyleOverride::Inherited);
    }
    if let Ok(b) = value.cast::<PyBool>() {
        return if b.is_true() {
            Err(PyValueError::new_err(
                "stroke accepts Stroke, Paint, Color, OpaqueColor, color string, False (disable), or None (inherit)",
            ))
        } else {
            Ok(StyleOverride::Disabled)
        };
    }
    if let Ok(st) = value.extract::<PyRef<'_, PyStroke>>() {
        return Ok(StyleOverride::Set(st.native.clone()));
    }
    let paint = extract_paint(value)?;
    Ok(StyleOverride::Set(
        Stroke::new(paint, 1.0).map_err(native_error)?,
    ))
}

fn parse_line_space(value: &str) -> PyResult<LineSpace> {
    match value {
        "data" => Ok(LineSpace::Data),
        "projected" => Ok(LineSpace::Projected),
        other => Err(PyValueError::new_err(format!(
            "line space must be 'data' or 'projected'; got {other:?}"
        ))),
    }
}

fn extract_text(value: &Bound<'_, PyAny>) -> PyResult<core::Text> {
    if let Ok(t) = value.extract::<PyRef<'_, PyText>>() {
        return Ok(t.native.clone());
    }
    if let Ok(s) = value.extract::<String>() {
        return Ok(core::Text::new(s));
    }
    Err(PyTypeError::new_err("text must be str or Text"))
}

fn extract_data_coordinate(value: &Bound<'_, PyAny>) -> PyResult<DataCoordinate> {
    if let Ok(coord) = value.extract::<PyRef<'_, PyDataCoordinate>>() {
        return Ok(coord.native.clone());
    }
    if let Ok(numeric) = coordinate(value) {
        return DataCoordinate::numeric(numeric).map_err(native_error);
    }
    Ok(match super::data::capture_key(value)? {
        RawKey::Date(date) => DataCoordinate::date(date),
        RawKey::Instant(instant) => DataCoordinate::instant(instant),
        RawKey::Duration(duration) => DataCoordinate::duration(duration),
        other => DataCoordinate::key(other),
    })
}

fn extract_data_position(value: &Bound<'_, PyAny>, label: &str) -> PyResult<DataPosition> {
    if let Ok(position) = value.extract::<PyRef<'_, PyDataPosition>>() {
        return Ok(position.native.clone());
    }
    if value.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(format!(
            "{label} must be a DataPosition or (x, y) coordinate pair"
        )));
    }
    let items = super::units::coordinate_items(value, label)?;
    Ok(DataPosition::new(
        extract_data_coordinate(&items[0])?,
        extract_data_coordinate(&items[1])?,
    ))
}

fn parse_bracket_shape(shape: &str) -> PyResult<BracketShape> {
    match shape {
        "curly" => Ok(BracketShape::Curly),
        "square" => Ok(BracketShape::Square),
        other => Err(PyValueError::new_err(format!(
            "bracket shape must be 'curly' or 'square'; got {other:?}"
        ))),
    }
}

fn parse_bracket_side(side: &str) -> PyResult<BracketSide> {
    match side {
        "left" => Ok(BracketSide::Left),
        "right" => Ok(BracketSide::Right),
        other => Err(PyValueError::new_err(format!(
            "bracket side must be 'left' or 'right'; got {other:?}"
        ))),
    }
}

fn bracket_shape_name(shape: BracketShape) -> &'static str {
    match shape {
        BracketShape::Curly => "curly",
        BracketShape::Square => "square",
    }
}

fn bracket_side_name(side: BracketSide) -> &'static str {
    match side {
        BracketSide::Left => "left",
        BracketSide::Right => "right",
    }
}

type MappingSelection = (core::data::RawKey, String, usize, usize);

fn resolve_column<'py>(
    data: Option<&Bound<'py, PyAny>>,
    mapping_ref: Option<&core::data::DataSourceRef>,
    spec: &Bound<'py, PyAny>,
    role: &str,
) -> PyResult<(String, Bound<'py, PyAny>, Option<MappingSelection>)> {
    if let Some(table) = data {
        let mapping_info =
            |key_obj: &Bound<'_, PyAny>, label: &str| -> PyResult<Option<MappingSelection>> {
                if mapping_ref.is_none() {
                    return Ok(None);
                }
                let raw_key = super::data::capture_key(key_obj)?;
                let keys_iter = table.call_method0("keys")?.try_iter()?;
                let mut slot = None;
                let mut total = 0_usize;
                for entry in keys_iter {
                    let entry = entry?;
                    if slot.is_none() && entry.eq(key_obj).unwrap_or(false) {
                        slot = Some(total);
                    }
                    total += 1;
                }
                Ok(slot.map(|idx| (raw_key, label.to_owned(), idx, total)))
            };
        if let Ok(col_name) = spec.extract::<String>() {
            let column = table.get_item(&col_name)?;
            let sel = mapping_info(spec, &col_name)?;
            return Ok((col_name, column, sel));
        }
        // Support positional integer column selectors (e.g. 2D numpy arrays or sequences of columns)
        // and arbitrary hashable mapping keys (e.g. int/tuple keys on dict or pandas DataFrame).
        if !spec.is_instance_of::<PyBool>() && spec.is_instance_of::<PyInt>() {
            let idx: isize = spec.extract()?;
            if let Ok(ndim_obj) = table.getattr("ndim") {
                if ndim_obj.extract::<usize>().ok() == Some(2) {
                    let py = table.py();
                    let full = pyo3::types::PySlice::full(py);
                    let col = table.get_item((full, idx))?;
                    return Ok((format!("column_{idx}"), col, None));
                }
            }
            let column = table.get_item(spec)?;
            let label = idx.to_string();
            let sel = mapping_info(spec, &label)?;
            return Ok((label, column, sel));
        }
        let mapping = PyModule::import(table.py(), "collections.abc")?.getattr("Mapping")?;
        let is_df = table.hasattr("columns")?;
        if (table.is_instance(&mapping)? || is_df)
            && !spec.is_instance_of::<pyo3::types::PyList>()
            && table.contains(spec).unwrap_or(false)
        {
            let column = table.get_item(spec)?;
            let label = spec.str()?.to_string();
            let sel = mapping_info(spec, &label)?;
            return Ok((label, column, sel));
        }
    }
    Ok((role.to_owned(), spec.clone(), None))
}

fn retain_mapping_selection<V: core::data::CapturedValue>(
    values: V,
    len: usize,
    mapping_ref: Option<&core::data::DataSourceRef>,
    selection: Option<MappingSelection>,
) -> PyResult<V> {
    let (Some(sref), Some((key, label, slot, width))) = (mapping_ref, selection) else {
        return Ok(values);
    };
    let origin = core::data::DataSourceInfo::selected(
        sref.clone(),
        core::data::BindingSelector::Key(key.clone()),
        Some(vec![key.clone()]),
        vec![slot],
        vec![len, width],
        vec![len],
    )
    .with_selected_names(vec![label.clone()])
    .map_err(native_error)?;
    values
        .retain(origin, 1, Some((key, label)))
        .map_err(native_error)
}

fn iter_items<'py>(value: &Bound<'py, PyAny>, role: &str) -> PyResult<Vec<Bound<'py, PyAny>>> {
    if value.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(format!(
            "{role} requires column values (pass data=... to select a column by name)"
        )));
    }
    if value.hasattr("to_list")? {
        let converted = value.call_method0("to_list")?;
        return converted.try_iter()?.collect::<PyResult<Vec<_>>>();
    }
    if value.hasattr("tolist")? {
        let converted = value.call_method0("tolist")?;
        return converted.try_iter()?.collect::<PyResult<Vec<_>>>();
    }
    value
        .try_iter()
        .map_err(|_| PyTypeError::new_err(format!("{role} must be a sequence or series")))?
        .collect()
}

pub(crate) fn bind_layer_numeric(
    data: Option<&Bound<'_, PyAny>>,
    mapping_ref: Option<&core::data::DataSourceRef>,
    spec: &Bound<'_, PyAny>,
    role: &str,
) -> PyResult<NumericValues> {
    if let Ok(v) = spec.extract::<PyRef<'_, PyNumericValues>>() {
        return Ok(v.native.clone());
    }
    let (name, col, selection) = resolve_column(data, mapping_ref, spec, role)?;
    if let Ok(v) = col.extract::<PyRef<'_, PyNumericValues>>() {
        let len = v.native.len();
        return retain_mapping_selection(v.native.clone(), len, mapping_ref, selection);
    }
    let items = iter_items(&col, role)?;
    let mut vals = Vec::with_capacity(items.len());
    for (idx, it) in items.iter().enumerate() {
        if it.is_none() {
            vals.push(None);
            continue;
        }
        if it.is_instance_of::<PyBool>()
            || !(it.is_instance_of::<PyInt>() || it.is_instance_of::<PyFloat>())
        {
            return Err(PyTypeError::new_err(format!(
                "{role}[{idx}] must be int, float, or None; bool is not numeric"
            )));
        }
        let f: f64 = it.extract()?;
        vals.push(Some(f));
    }
    let len = vals.len();
    retain_mapping_selection(
        NumericValues::nullable(name, vals),
        len,
        mapping_ref,
        selection,
    )
}

pub(crate) fn bind_layer_frequency(
    data: Option<&Bound<'_, PyAny>>,
    mapping_ref: Option<&core::data::DataSourceRef>,
    spec: &Bound<'_, PyAny>,
    role: &str,
) -> PyResult<core::data::IntegerValues> {
    use crate::values::data::PyIntegerValues;
    if let Ok(values) = spec.extract::<PyRef<'_, PyIntegerValues>>() {
        return Ok(values.native.clone());
    }
    let (name, col, selection) = resolve_column(data, mapping_ref, spec, role)?;
    if let Ok(values) = col.extract::<PyRef<'_, PyIntegerValues>>() {
        let len = values.native.len();
        return retain_mapping_selection(values.native.clone(), len, mapping_ref, selection);
    }
    if col.extract::<PyRef<'_, PyNumericValues>>().is_ok() {
        return Err(PyTypeError::new_err(format!(
            "{role}: frequency weights require exact integer values, not NumericValues"
        )));
    }
    let items = iter_items(&col, role)?;
    let len = items.len();
    let built = crate::input::integer_cells(items, &name, role)?;
    retain_mapping_selection(built, len, mapping_ref, selection)
}

pub(crate) fn bind_layer_category(
    data: Option<&Bound<'_, PyAny>>,
    mapping_ref: Option<&core::data::DataSourceRef>,
    spec: &Bound<'_, PyAny>,
    role: &'static str,
) -> PyResult<CategoryValues> {
    if let Ok(v) = spec.extract::<PyRef<'_, PyCategoryValues>>() {
        if matches!(role, "group" | "hue") {
            v.native
                .validate_discrete_keys(role)
                .map_err(native_error)?;
        }
        return Ok(v.native.clone());
    }
    let (name, col, selection) = resolve_column(data, mapping_ref, spec, role)?;
    if let Ok(v) = col.extract::<PyRef<'_, PyCategoryValues>>() {
        if matches!(role, "group" | "hue") {
            v.native
                .validate_discrete_keys(role)
                .map_err(native_error)?;
        }
        let len = v.native.len();
        return retain_mapping_selection(v.native.clone(), len, mapping_ref, selection);
    }
    if matches!(role, "group" | "hue") {
        let built = crate::input::discrete_key_layer_column(&col, &name, role)?;
        let len = built.len();
        return retain_mapping_selection(built, len, mapping_ref, selection);
    }
    if let Ok(v) = col.cast::<super::data::PyRawKeyValues>() {
        let built = v.get().native.to_categories().map_err(native_error)?;
        let len = built.len();
        return retain_mapping_selection(built, len, mapping_ref, selection);
    }
    let items = iter_items(&col, role)?;
    if role == "sampling_units"
        && items
            .iter()
            .any(|v| !v.is_none() && !v.is_instance_of::<PyString>())
    {
        let keys = items
            .iter()
            .map(|v| {
                (!v.is_none())
                    .then(|| super::data::capture_key(v))
                    .transpose()
            })
            .collect::<PyResult<Vec<_>>>()?;
        let built = core::data::RawKeyValues::nullable(name, keys)
            .and_then(|values| values.to_categories())
            .map_err(native_error)?;
        return retain_mapping_selection(built, items.len(), mapping_ref, selection);
    }
    let mut vals = Vec::with_capacity(items.len());
    for (idx, it) in items.iter().enumerate() {
        if it.is_none() {
            vals.push(None);
        } else {
            vals.push(Some(it.extract::<String>().map_err(|_| {
                PyTypeError::new_err(format!("{role}[{idx}] must be str or None"))
            })?));
        }
    }
    let built = CategoryValues::nullable(name, vals).map_err(native_error)?;
    let len = built.len();
    retain_mapping_selection(built, len, mapping_ref, selection)
}

#[expect(
    clippy::too_many_lines,
    reason = "dispatches native typed columns, datetime/date/timedelta, strings, and numeric values"
)]
pub(crate) fn bind_layer_axis(
    data: Option<&Bound<'_, PyAny>>,
    mapping_ref: Option<&core::data::DataSourceRef>,
    spec: &Bound<'_, PyAny>,
    role: &'static str,
) -> PyResult<AxisValues> {
    if let Ok(v) = spec.extract::<PyRef<'_, PyAxisValues>>() {
        return Ok(v.native.clone());
    }
    if let Ok(v) = spec.extract::<PyRef<'_, PyNumericValues>>() {
        return Ok(AxisValues::Numeric(v.native.clone()));
    }
    if let Ok(v) = spec.extract::<PyRef<'_, PyCategoryValues>>() {
        return Ok(AxisValues::Category(v.native.clone()));
    }
    if let Ok(v) = spec.extract::<PyRef<'_, PyDateValues>>() {
        return Ok(AxisValues::Date(v.native.clone()));
    }
    if let Ok(v) = spec.extract::<PyRef<'_, PyTimeValues>>() {
        return Ok(AxisValues::Instant(v.native.clone()));
    }
    if let Ok(v) = spec.extract::<PyRef<'_, PyDurationValues>>() {
        return Ok(AxisValues::Duration(v.native.clone()));
    }
    let (name, col, selection) = resolve_column(data, mapping_ref, spec, role)?;
    if let Ok(v) = col.cast::<super::data::PyRawKeyValues>() {
        let keys = v.get().native.clone();
        let len = keys.len();
        return retain_mapping_selection(AxisValues::Keys(keys), len, mapping_ref, selection);
    }
    if crate::input::instance(&col, "polars", "Series")?
        || crate::input::instance(&col, "pandas", "Series")?
        || crate::input::instance(&col, "numpy", "ndarray")?
    {
        if let Some(temporal) = crate::input::try_direct_temporal_axis(&col, role)? {
            let len = temporal.len();
            return retain_mapping_selection(temporal, len, mapping_ref, selection);
        }
    }
    if let Ok(v) = col.extract::<PyRef<'_, PyAxisValues>>() {
        let len = v.native.len();
        return retain_mapping_selection(v.native.clone(), len, mapping_ref, selection);
    }
    if let Ok(v) = col.extract::<PyRef<'_, PyNumericValues>>() {
        let len = v.native.len();
        return retain_mapping_selection(
            AxisValues::Numeric(v.native.clone()),
            len,
            mapping_ref,
            selection,
        );
    }
    if let Ok(v) = col.extract::<PyRef<'_, PyCategoryValues>>() {
        let len = v.native.len();
        return retain_mapping_selection(
            AxisValues::Category(v.native.clone()),
            len,
            mapping_ref,
            selection,
        );
    }
    if let Ok(v) = col.extract::<PyRef<'_, PyDateValues>>() {
        let len = v.native.len();
        return retain_mapping_selection(
            AxisValues::Date(v.native.clone()),
            len,
            mapping_ref,
            selection,
        );
    }
    if let Ok(v) = col.extract::<PyRef<'_, PyTimeValues>>() {
        let len = v.native.len();
        return retain_mapping_selection(
            AxisValues::Instant(v.native.clone()),
            len,
            mapping_ref,
            selection,
        );
    }
    if let Ok(v) = col.extract::<PyRef<'_, PyDurationValues>>() {
        let len = v.native.len();
        return retain_mapping_selection(
            AxisValues::Duration(v.native.clone()),
            len,
            mapping_ref,
            selection,
        );
    }
    let items = iter_items(&col, role)?;
    let first_non_none = items.iter().find(|it| !it.is_none());
    if let Some(sample) = first_non_none {
        let py = sample.py();
        let dt_mod = PyModule::import(py, "datetime")?;
        let py_datetime = dt_mod.getattr("datetime")?;
        let py_date = dt_mod.getattr("date")?;
        let py_timedelta = dt_mod.getattr("timedelta")?;
        if sample.is_instance(&py_datetime)? {
            let mut vals = Vec::with_capacity(items.len());
            for it in &items {
                if it.is_none() {
                    vals.push(None);
                } else {
                    vals.push(Some(super::data::temporal_instant(it)?));
                }
            }
            let built = core::data::TimeValues::nullable(name, vals)
                .map(AxisValues::Instant)
                .map_err(native_error)?;
            let len = built.len();
            return retain_mapping_selection(built, len, mapping_ref, selection);
        }
        if sample.is_instance_of::<super::data::PyCalendarDate>() || sample.is_instance(&py_date)? {
            let mut vals = Vec::with_capacity(items.len());
            for it in &items {
                if it.is_none() {
                    vals.push(None);
                } else {
                    vals.push(Some(super::data::temporal_date(it)?));
                }
            }
            let built = core::data::DateValues::nullable(name, vals)
                .map(AxisValues::Date)
                .map_err(native_error)?;
            let len = built.len();
            return retain_mapping_selection(built, len, mapping_ref, selection);
        }
        if sample.is_instance(&py_timedelta)? {
            let mut vals = Vec::with_capacity(items.len());
            for it in &items {
                if it.is_none() {
                    vals.push(None);
                } else {
                    vals.push(Some(super::data::temporal_duration(it)?));
                }
            }
            let built = core::data::DurationValues::nullable(
                name,
                core::data::DurationUnit::Nanosecond,
                vals,
            )
            .map(AxisValues::Duration)
            .map_err(native_error)?;
            let len = built.len();
            return retain_mapping_selection(built, len, mapping_ref, selection);
        }
        if sample.is_instance_of::<PyString>() {
            let mut vals = Vec::with_capacity(items.len());
            for (idx, it) in items.iter().enumerate() {
                if it.is_none() {
                    vals.push(None);
                } else {
                    vals.push(Some(it.extract::<String>().map_err(|_| {
                        PyTypeError::new_err(format!("{role}[{idx}] must be str or None"))
                    })?));
                }
            }
            let built = CategoryValues::nullable(name, vals)
                .map(AxisValues::Category)
                .map_err(native_error)?;
            let len = built.len();
            return retain_mapping_selection(built, len, mapping_ref, selection);
        }
    }
    let mut vals = Vec::with_capacity(items.len());
    for (idx, it) in items.iter().enumerate() {
        if it.is_none() {
            vals.push(None);
            continue;
        }
        if it.is_instance_of::<PyBool>()
            || !(it.is_instance_of::<PyInt>() || it.is_instance_of::<PyFloat>())
        {
            return Err(PyTypeError::new_err(format!(
                "{role}[{idx}] must be int, float, str, date, datetime, timedelta, or None"
            )));
        }
        let f: f64 = it.extract()?;
        vals.push(Some(f));
    }
    let len = vals.len();
    retain_mapping_selection(
        AxisValues::Numeric(NumericValues::nullable(name, vals)),
        len,
        mapping_ref,
        selection,
    )
}

pub(crate) fn bind_layer_source_rows(
    data: Option<&Bound<'_, PyAny>>,
    mapping_ref: Option<&core::data::DataSourceRef>,
    spec: &Bound<'_, PyAny>,
    role: &str,
) -> PyResult<SourceRows> {
    let (_name, col, selection) = resolve_column(data, mapping_ref, spec, role)?;
    let items = iter_items(&col, role)?;
    let mut rows = Vec::with_capacity(items.len());
    for (idx, it) in items.iter().enumerate() {
        if it.is_instance_of::<PyBool>() || !it.is_instance_of::<PyInt>() {
            return Err(PyTypeError::new_err(format!(
                "{role}[{idx}] must be a non-negative integer row identity"
            )));
        }
        if let Ok(neg) = it.lt(0_i32) {
            if neg {
                return Err(PyValueError::new_err(format!(
                    "{role}[{idx}] must be non-negative"
                )));
            }
        }
        let row_id: usize = it.extract().map_err(|_| {
            PyValueError::new_err(format!(
                "{role}[{idx}] row identity exceeds platform usize range"
            ))
        })?;
        rows.push(row_id);
    }
    let built = SourceRows::new(rows).map_err(native_error)?;
    let len = built.len();
    retain_mapping_selection(built, len, mapping_ref, selection)
}

// ============================================================================
// Geometry: Path2D, Polygon, MultiPolygon, Geometry2D, CurveShape
// ============================================================================

#[pyclass(
    name = "Path2D",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyPath2D {
    pub(crate) native: Path2D,
}

#[pymethods]
impl PyPath2D {
    fn get_fill_rule(&self) -> &'static str {
        self.native.get_fill_rule().as_str()
    }

    #[getter]
    fn commands(&self, py: Python<'_>) -> PyResult<Vec<Py<PyTuple>>> {
        use core::elements::PathCommand as Cmd;
        self.native
            .commands()
            .iter()
            .map(|cmd| {
                Ok(match *cmd {
                    Cmd::MoveTo(x, y) => ("M", x, y).into_pyobject(py)?.unbind(),
                    Cmd::LineTo(x, y) => ("L", x, y).into_pyobject(py)?.unbind(),
                    Cmd::QuadTo(a, b, x, y) => ("Q", a, b, x, y).into_pyobject(py)?.unbind(),
                    Cmd::CubicTo(cx1, cy1, cx2, cy2, x, y) => {
                        ("C", cx1, cy1, cx2, cy2, x, y).into_pyobject(py)?.unbind()
                    }
                    Cmd::Close => ("Z",).into_pyobject(py)?.unbind(),
                    Cmd::Arc(seg) => {
                        let (kind, end) = match seg.end() {
                            ArcEnd::Sweep(s) => ("sweep", s),
                            ArcEnd::Stop(s) => ("stop", s),
                        };
                        (
                            "A",
                            seg.center().0,
                            seg.center().1,
                            seg.radius(),
                            seg.start(),
                            kind,
                            end,
                            seg.unit().as_str(),
                        )
                            .into_pyobject(py)?
                            .unbind()
                    }
                    _ => return Err(PyValueError::new_err("unknown path command")),
                })
            })
            .collect()
    }
    #[new]
    #[pyo3(signature = (points=None, *, closed=false))]
    fn new(points: Option<&Bound<'_, PyAny>>, closed: bool) -> PyResult<Self> {
        let native = match points {
            None => Path2D::new(),
            Some(pts) => {
                Path2D::from_points(extract_points(pts, "points")?, closed).map_err(native_error)?
            }
        };
        Ok(Self { native })
    }

    #[staticmethod]
    fn rect(
        #[pyo3(from_py_with = numeric_argument)] x: f64,
        #[pyo3(from_py_with = numeric_argument)] y: f64,
        #[pyo3(from_py_with = numeric_argument)] width: f64,
        #[pyo3(from_py_with = numeric_argument)] height: f64,
    ) -> PyResult<Self> {
        Path2D::rect(x, y, width, height)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    fn circle(
        #[pyo3(from_py_with = numeric_argument)] cx: f64,
        #[pyo3(from_py_with = numeric_argument)] cy: f64,
        #[pyo3(from_py_with = numeric_argument)] radius: f64,
    ) -> PyResult<Self> {
        Path2D::circle(cx, cy, radius)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    fn ellipse(
        #[pyo3(from_py_with = numeric_argument)] cx: f64,
        #[pyo3(from_py_with = numeric_argument)] cy: f64,
        #[pyo3(from_py_with = numeric_argument)] rx: f64,
        #[pyo3(from_py_with = numeric_argument)] ry: f64,
    ) -> PyResult<Self> {
        Path2D::ellipse(cx, cy, rx, ry)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (center, radius, start, *, stop=None, sweep=None, angle_unit="degree"))]
    fn arc(
        center: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = numeric_argument)] radius: f64,
        #[pyo3(from_py_with = numeric_argument)] start: f64,
        #[pyo3(from_py_with = numeric_argument)] stop: Option<f64>,
        #[pyo3(from_py_with = numeric_argument)] sweep: Option<f64>,
        angle_unit: &str,
    ) -> PyResult<Self> {
        let center = extract_pair(center, "center")?;
        let end = extract_arc_end(stop, sweep)?;
        let unit = AngleUnit::parse_str(angle_unit).map_err(native_error)?;
        Path2D::arc(center, radius, start, end, unit)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn move_to(
        &self,
        #[pyo3(from_py_with = numeric_argument)] x: f64,
        #[pyo3(from_py_with = numeric_argument)] y: f64,
    ) -> PyResult<Self> {
        self.native
            .clone()
            .move_to(x, y)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn line_to(
        &self,
        #[pyo3(from_py_with = numeric_argument)] x: f64,
        #[pyo3(from_py_with = numeric_argument)] y: f64,
    ) -> PyResult<Self> {
        self.native
            .clone()
            .line_to(x, y)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn quad_to(
        &self,
        #[pyo3(from_py_with = numeric_argument)] cx: f64,
        #[pyo3(from_py_with = numeric_argument)] cy: f64,
        #[pyo3(from_py_with = numeric_argument)] x: f64,
        #[pyo3(from_py_with = numeric_argument)] y: f64,
    ) -> PyResult<Self> {
        self.native
            .clone()
            .quad_to(cx, cy, x, y)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn cubic_to(
        &self,
        #[pyo3(from_py_with = numeric_argument)] cx1: f64,
        #[pyo3(from_py_with = numeric_argument)] cy1: f64,
        #[pyo3(from_py_with = numeric_argument)] cx2: f64,
        #[pyo3(from_py_with = numeric_argument)] cy2: f64,
        #[pyo3(from_py_with = numeric_argument)] x: f64,
        #[pyo3(from_py_with = numeric_argument)] y: f64,
    ) -> PyResult<Self> {
        self.native
            .clone()
            .cubic_to(cx1, cy1, cx2, cy2, x, y)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[pyo3(signature = (center, radius, start, *, stop=None, sweep=None, angle_unit="degree"))]
    fn append_arc(
        &self,
        center: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = numeric_argument)] radius: f64,
        #[pyo3(from_py_with = numeric_argument)] start: f64,
        #[pyo3(from_py_with = numeric_argument)] stop: Option<f64>,
        #[pyo3(from_py_with = numeric_argument)] sweep: Option<f64>,
        angle_unit: &str,
    ) -> PyResult<Self> {
        let center = extract_pair(center, "center")?;
        let end = extract_arc_end(stop, sweep)?;
        let unit = AngleUnit::parse_str(angle_unit).map_err(native_error)?;
        self.native
            .clone()
            .append_arc(center, radius, start, end, unit)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn close(&self) -> Self {
        Self {
            native: self.native.clone().close(),
        }
    }

    fn extend_path(&self, other: &Self) -> Self {
        Self {
            native: self.native.clone().extend_path(&other.native),
        }
    }

    fn fill_rule(&self, rule: &str) -> PyResult<Self> {
        let rule = FillRule::parse_str(rule).map_err(native_error)?;
        Ok(Self {
            native: self.native.clone().fill_rule(rule),
        })
    }

    fn reference_area(&self, #[pyo3(from_py_with = numeric_argument)] area: f64) -> PyResult<Self> {
        self.native
            .clone()
            .reference_area(area)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[getter]
    fn arc_length(&self) -> f64 {
        self.native.arc_length()
    }

    fn offset_arc_length(
        &self,
        #[pyo3(from_py_with = numeric_argument)] radial_offset: f64,
    ) -> PyResult<f64> {
        let arcs = self.native.arcs();
        if arcs.is_empty() {
            return Err(PyValueError::new_err(
                "offset_arc_length requires a Path2D containing at least one directed arc",
            ));
        }
        let mut total = 0.0;
        for arc in arcs {
            total += arc.offset_arc_length(radial_offset).map_err(native_error)?;
        }
        Ok(total)
    }

    #[getter]
    fn sweep(&self) -> Option<f64> {
        let arcs = self.native.arcs();
        (arcs.len() == 1).then(|| arcs[0].sweep())
    }

    #[getter]
    fn stop(&self) -> Option<f64> {
        let arcs = self.native.arcs();
        (arcs.len() == 1).then(|| arcs[0].stop())
    }

    #[getter]
    fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        self.native.bounds()
    }

    #[getter]
    fn filled_area(&self) -> f64 {
        self.native.filled_area()
    }

    #[getter]
    fn has_closed_contour(&self) -> bool {
        self.native.has_closed_contour()
    }

    #[getter]
    fn is_empty(&self) -> bool {
        self.native.is_empty()
    }

    fn to_svg_d(&self) -> String {
        self.native.to_svg_d()
    }
}

#[pyclass(
    name = "Polygon",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyPolygon {
    pub(crate) native: Polygon,
}

#[pymethods]
impl PyPolygon {
    fn get_fill_rule(&self) -> &'static str {
        self.native.get_fill_rule().as_str()
    }

    #[new]
    #[pyo3(signature = (exterior, *, holes=None, fill_rule="evenodd"))]
    fn new(
        exterior: &Bound<'_, PyAny>,
        holes: Option<&Bound<'_, PyAny>>,
        fill_rule: &str,
    ) -> PyResult<Self> {
        let rule = FillRule::parse_str(fill_rule).map_err(native_error)?;
        let mut poly = Polygon::new(extract_points(exterior, "exterior")?).map_err(native_error)?;
        if let Some(rings) = holes {
            for ring in rings.try_iter()? {
                poly = poly
                    .hole(extract_points(&ring?, "hole ring")?)
                    .map_err(native_error)?;
            }
        }
        Ok(Self {
            native: poly.fill_rule(rule),
        })
    }

    fn hole(&self, ring: &Bound<'_, PyAny>) -> PyResult<Self> {
        self.native
            .clone()
            .hole(extract_points(ring, "hole ring")?)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn fill_rule(&self, rule: &str) -> PyResult<Self> {
        let rule = FillRule::parse_str(rule).map_err(native_error)?;
        Ok(Self {
            native: self.native.clone().fill_rule(rule),
        })
    }

    #[getter]
    fn exterior(&self) -> Vec<(f64, f64)> {
        self.native.exterior().to_vec()
    }

    #[getter]
    fn holes(&self) -> Vec<Vec<(f64, f64)>> {
        self.native.hole_rings().to_vec()
    }

    fn to_path2d(&self) -> PyPath2D {
        PyPath2D {
            native: self.native.to_path2d(),
        }
    }
}

#[pyclass(
    name = "MultiPolygon",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyMultiPolygon {
    pub(crate) native: MultiPolygon,
}

#[pymethods]
impl PyMultiPolygon {
    fn get_fill_rule(&self) -> &'static str {
        self.native.get_fill_rule().as_str()
    }

    #[getter]
    fn polygons(&self) -> Vec<PyPolygon> {
        self.native
            .polygons()
            .iter()
            .cloned()
            .map(|native| PyPolygon { native })
            .collect()
    }
    #[new]
    #[pyo3(signature = (polygons, *, fill_rule="evenodd"))]
    fn new(polygons: &Bound<'_, PyAny>, fill_rule: &str) -> PyResult<Self> {
        let rule = FillRule::parse_str(fill_rule).map_err(native_error)?;
        let mut list = Vec::new();
        for item in polygons.try_iter()? {
            let p = item?.extract::<PyRef<'_, PyPolygon>>()?;
            list.push(p.native.clone());
        }
        Ok(Self {
            native: MultiPolygon::new(list).fill_rule(rule),
        })
    }

    #[getter]
    fn is_empty(&self) -> bool {
        self.native.is_empty()
    }

    fn __len__(&self) -> usize {
        self.native.polygons().len()
    }

    fn to_path2d(&self) -> PyPath2D {
        PyPath2D {
            native: self.native.to_path2d(),
        }
    }
}

#[pyclass(
    name = "Geometry2D",
    module = "lichtung_plot.elements",
    eq,
    skip_from_py_object
)]
pub(crate) struct PyGeometry2D {
    pub(crate) native: Geometry2D,
    pub(crate) inputs: crate::input::InputRoots,
}

impl PartialEq for PyGeometry2D {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
    }
}

impl PyGeometry2D {
    pub(crate) fn owned(native: Geometry2D) -> Self {
        Self {
            native,
            inputs: crate::input::InputRoots::default(),
        }
    }

    fn bind<'py>(
        data: Option<&Bound<'py, PyAny>>,
        build: impl FnOnce(
            &mut dyn FnMut(&Bound<'py, PyAny>, &'static str) -> PyResult<AxisValues>,
        ) -> PyResult<Geometry2D>,
    ) -> PyResult<Self> {
        let mut table = data
            .map(crate::input::LayerBinder::try_new)
            .transpose()?
            .flatten();
        let mapping = if table.is_none() {
            data.map(crate::input::mapping_source_ref)
                .transpose()?
                .flatten()
        } else {
            None
        };
        let native = build(&mut |value, role| match &mut table {
            Some(binder) => binder.axis(value, role),
            None if data.is_none()
                && !value.is_instance_of::<PyNumericValues>()
                && !value.is_instance_of::<PyCategoryValues>()
                && !value.is_instance_of::<PyDateValues>()
                && !value.is_instance_of::<PyTimeValues>()
                && !value.is_instance_of::<PyDurationValues>() =>
            {
                crate::input::direct_axis(value)
            }
            None => bind_layer_axis(data, mapping.as_ref(), value, role),
        })?;
        let inputs = match table {
            Some(binder) => binder.finish()?,
            None => crate::input::InputRoots::from_source_with_ref(data, mapping),
        };
        Ok(Self { native, inputs })
    }
}

#[pyclass(
    name = "KeyedEllipses",
    module = "lichtung_plot.elements",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyKeyedEllipses {
    native: lichtung_plot::elements::KeyedEllipses,
}
#[pymethods]
impl PyKeyedEllipses {
    #[getter]
    fn keys(&self) -> super::data::PyRawKeyValues {
        super::data::PyRawKeyValues {
            native: self.native.keys().clone(),
        }
    }
    #[getter]
    fn centers(&self) -> super::data::PyNdArray {
        super::data::PyNdArray {
            native: lichtung_plot::data::ArrayValues::F64D2(self.native.centers().clone()),
        }
    }
    #[getter]
    fn semi_axes(&self) -> super::data::PyNdArray {
        super::data::PyNdArray {
            native: lichtung_plot::data::ArrayValues::F64D2(self.native.semi_axes().clone()),
        }
    }
    #[getter]
    fn rotation_deg(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.rotation_deg().clone(),
        }
    }
    #[getter]
    fn unit(&self) -> Option<super::units::PyUnit> {
        self.native.get_unit().cloned().map(super::units::PyUnit)
    }
}
#[pyclass(
    name = "KeyedPolygons",
    module = "lichtung_plot.elements",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyKeyedPolygons {
    native: lichtung_plot::elements::KeyedPolygons,
}
#[pymethods]
impl PyKeyedPolygons {
    #[getter]
    fn keys(&self) -> super::data::PyRawKeyValues {
        super::data::PyRawKeyValues {
            native: self.native.keys().clone(),
        }
    }
    #[getter]
    fn polygons(&self) -> Vec<PyMultiPolygon> {
        self.native
            .polygons()
            .iter()
            .cloned()
            .map(|native| PyMultiPolygon { native })
            .collect()
    }
    #[getter]
    fn unit(&self) -> Option<super::units::PyUnit> {
        self.native.get_unit().cloned().map(super::units::PyUnit)
    }
}

fn keyed_geometry(
    mut native: Geometry2D,
    unit: Option<&Bound<'_, PyAny>>,
) -> PyResult<PyGeometry2D> {
    if let Some(u) = unit {
        native = native
            .unit(super::units::extract_unit(u)?)
            .map_err(native_error)?;
    }
    Ok(PyGeometry2D::owned(native))
}

#[pymethods]
impl PyGeometry2D {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.inputs.traverse(&visit)
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let roots = slf
            .try_borrow_mut()
            .ok()
            .map(|mut obj| std::mem::take(&mut obj.inputs));
        drop(roots);
    }

    #[staticmethod]
    #[pyo3(signature=(x,y,*,data=None))]
    fn points<'py>(
        x: &Bound<'py, PyAny>,
        y: &Bound<'py, PyAny>,
        data: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Self> {
        Self::bind(data, |axis| {
            Geometry2D::points(axis(x, "x")?, axis(y, "y")?).map_err(native_error)
        })
    }

    #[staticmethod]
    #[pyo3(signature=(x0,y0,x1,y1,*,data=None))]
    fn segments<'py>(
        x0: &Bound<'py, PyAny>,
        y0: &Bound<'py, PyAny>,
        x1: &Bound<'py, PyAny>,
        y1: &Bound<'py, PyAny>,
        data: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Self> {
        Self::bind(data, |axis| {
            Geometry2D::segments(
                axis(x0, "x0")?,
                axis(y0, "y0")?,
                axis(x1, "x1")?,
                axis(y1, "y1")?,
            )
            .map_err(native_error)
        })
    }

    #[staticmethod]
    #[pyo3(signature=(x0,x1,y0,y1,*,data=None))]
    fn rects<'py>(
        x0: &Bound<'py, PyAny>,
        x1: &Bound<'py, PyAny>,
        y0: &Bound<'py, PyAny>,
        y1: &Bound<'py, PyAny>,
        data: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Self> {
        Self::bind(data, |axis| {
            Geometry2D::rects(
                axis(x0, "x0")?,
                axis(x1, "x1")?,
                axis(y0, "y0")?,
                axis(y1, "y1")?,
            )
            .map_err(native_error)
        })
    }

    #[staticmethod]
    fn paths(paths: &Bound<'_, PyAny>) -> PyResult<Self> {
        let mut records = Vec::new();
        let mut remaining = Geometry2D::MAX_COMPLEXITY;
        for path in paths.try_iter()? {
            if records.len() == Geometry2D::MAX_RECORDS {
                return Err(PyValueError::new_err("too many geometry paths"));
            }
            if records.len().is_multiple_of(1024) {
                paths.py().check_signals()?;
            }
            let path = path?.extract::<PyRef<'_, PyPath2D>>()?;
            remaining = remaining
                .checked_sub(path.native.commands().len())
                .ok_or_else(|| PyValueError::new_err("too many geometry path commands"))?;
            records
                .try_reserve(1)
                .map_err(|err| pyo3::exceptions::PyMemoryError::new_err(err.to_string()))?;
            records.push(path.native.clone());
        }
        Ok(Self::owned(Geometry2D::paths(records)))
    }

    #[staticmethod]
    fn polygons(polygons: &PyMultiPolygon) -> Self {
        Self::owned(Geometry2D::polygons(polygons.native.clone()))
    }

    fn __len__(&self) -> usize {
        self.native.len()
    }

    #[getter]
    fn columns<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
        let columns = pyo3::types::PyDict::new(py);
        for (name, v) in self.native.columns() {
            columns.set_item(name, PyAxisValues { native: v.clone() })?;
        }
        Ok(columns)
    }

    fn get_paths(&self) -> Option<Vec<PyPath2D>> {
        let Geometry2D::Paths(paths) = &self.native else {
            return None;
        };
        Some(
            paths
                .iter()
                .cloned()
                .map(|native| PyPath2D { native })
                .collect(),
        )
    }

    fn get_polygons(&self) -> Option<PyMultiPolygon> {
        let native = match &self.native {
            Geometry2D::Polygons(mp) => mp.as_ref().clone(),
            Geometry2D::MultiPolygon(mp) => mp.clone(),
            Geometry2D::Polygon(p) => {
                MultiPolygon::new(vec![p.clone()]).fill_rule(p.get_fill_rule())
            }
            _ => return None,
        };
        Some(PyMultiPolygon { native })
    }

    #[staticmethod]
    #[pyo3(signature=(keys,centers,semi_axes,rotation_deg,unit=None))]
    fn keyed_ellipses(
        keys: &Bound<'_, PyAny>,
        centers: &Bound<'_, PyAny>,
        semi_axes: &Bound<'_, PyAny>,
        rotation_deg: &Bound<'_, PyAny>,
        unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let g = Geometry2D::keyed_ellipses(
            super::data::access::parse_set_keys(keys)?,
            crate::input::interval_matrix(centers, "centers")?,
            crate::input::interval_matrix(semi_axes, "semi_axes")?,
            crate::input::direct_numeric(rotation_deg, "rotation_deg", "rotation_deg")?,
        )
        .map_err(native_error)?;
        keyed_geometry(g, unit)
    }
    #[staticmethod]
    #[pyo3(signature=(keys,polygons,unit=None))]
    fn keyed_polygons(
        keys: &Bound<'_, PyAny>,
        polygons: &Bound<'_, PyAny>,
        unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let keys = super::data::access::parse_set_keys(keys)?;
        let polys = polygons
            .try_iter()?
            .take(keys.len().saturating_add(1))
            .map(|entry| {
                let item = entry?;
                if let Ok(p) = item.extract::<PyRef<'_, PyPolygon>>() {
                    return Ok(MultiPolygon::from(p.native.clone()));
                }
                let multi = item.extract::<PyRef<'_, PyMultiPolygon>>()?;
                Ok(multi.native.clone())
            })
            .collect::<PyResult<Vec<_>>>()?;
        keyed_geometry(
            Geometry2D::keyed_polygons(keys, polys).map_err(native_error)?,
            unit,
        )
    }
    fn get_keyed_ellipses(&self) -> Option<PyKeyedEllipses> {
        self.native
            .get_keyed_ellipses()
            .cloned()
            .map(|native| PyKeyedEllipses { native })
    }
    fn get_keyed_polygons(&self) -> Option<PyKeyedPolygons> {
        self.native
            .get_keyed_polygons()
            .cloned()
            .map(|native| PyKeyedPolygons { native })
    }

    #[staticmethod]
    fn path(path: &PyPath2D) -> Self {
        Self::owned(Geometry2D::Path(path.native.clone()))
    }

    #[staticmethod]
    fn polygon(polygon: &PyPolygon) -> Self {
        Self::owned(Geometry2D::Polygon(polygon.native.clone()))
    }

    #[staticmethod]
    fn multi_polygon(multi_polygon: &PyMultiPolygon) -> Self {
        Self::owned(Geometry2D::MultiPolygon(multi_polygon.native.clone()))
    }

    #[getter]
    fn is_empty(&self) -> bool {
        self.native.is_empty()
    }

    fn to_path2d(&self) -> PyResult<PyPath2D> {
        Ok(PyPath2D {
            native: self.native.to_path2d().map_err(native_error)?,
        })
    }
}

#[pyclass(
    name = "CurveShape",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyCurveShape {
    pub(crate) native: CurveShape,
}

#[pymethods]
impl PyCurveShape {
    #[new]
    #[pyo3(signature = (*, curvature=0.5, angle=90.0, control_point_count=5, square=false, inflect=false, space="projected"))]
    fn new(
        #[pyo3(from_py_with = numeric_argument)] curvature: f64,
        #[pyo3(from_py_with = numeric_argument)] angle: f64,
        control_point_count: usize,
        square: bool,
        inflect: bool,
        space: &str,
    ) -> PyResult<Self> {
        let line_space = parse_line_space(space)?;
        let native = CurveShape::new(curvature, angle, control_point_count)
            .map_err(native_error)?
            .square(square)
            .inflect(inflect)
            .space(line_space);
        Ok(Self { native })
    }

    #[getter]
    fn curvature(&self) -> f64 {
        self.native.get_curvature()
    }

    #[getter]
    fn angle(&self) -> f64 {
        self.native.get_angle()
    }

    #[getter]
    fn control_point_count(&self) -> usize {
        self.native.get_control_point_count()
    }

    #[getter]
    fn space(&self) -> &'static str {
        match self.native.get_space() {
            LineSpace::Data => "data",
            LineSpace::Projected => "projected",
        }
    }

    fn sample_points(
        &self,
        start: &Bound<'_, PyAny>,
        end: &Bound<'_, PyAny>,
    ) -> PyResult<Vec<(f64, f64)>> {
        self.native
            .sample_points(extract_pair(start, "start")?, extract_pair(end, "end")?)
            .map_err(native_error)
    }
}

// ============================================================================
// Coordinates: Affine2D, Transform2D, DataClip
// ============================================================================

#[pyclass(
    name = "Affine2D",
    module = "lichtung_plot.coordinates",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyAffine2D {
    pub(crate) native: Affine2D,
}

#[pymethods]
impl PyAffine2D {
    #[staticmethod]
    fn identity() -> Self {
        Self {
            native: Affine2D::identity(),
        }
    }

    #[staticmethod]
    fn matrix(
        #[pyo3(from_py_with = numeric_argument)] a: f64,
        #[pyo3(from_py_with = numeric_argument)] b: f64,
        #[pyo3(from_py_with = numeric_argument)] c: f64,
        #[pyo3(from_py_with = numeric_argument)] d: f64,
        #[pyo3(from_py_with = numeric_argument)] tx: f64,
        #[pyo3(from_py_with = numeric_argument)] ty: f64,
    ) -> PyResult<Self> {
        Affine2D::matrix(a, b, c, d, tx, ty)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    fn translate(
        #[pyo3(from_py_with = numeric_argument)] tx: f64,
        #[pyo3(from_py_with = numeric_argument)] ty: f64,
    ) -> PyResult<Self> {
        Affine2D::translate(tx, ty)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (sx, sy=None))]
    fn scale(
        #[pyo3(from_py_with = numeric_argument)] sx: f64,
        #[pyo3(from_py_with = numeric_argument)] sy: Option<f64>,
    ) -> PyResult<Self> {
        Affine2D::scale(sx, sy.unwrap_or(sx))
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    fn rotate(#[pyo3(from_py_with = numeric_argument)] degrees: f64) -> PyResult<Self> {
        Affine2D::rotate_degrees(degrees)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    fn rotate_radians(#[pyo3(from_py_with = numeric_argument)] radians: f64) -> PyResult<Self> {
        Affine2D::rotate_radians(radians)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (x_degrees, y_degrees=0.0))]
    fn skew(
        #[pyo3(from_py_with = numeric_argument)] x_degrees: f64,
        #[pyo3(from_py_with = numeric_argument)] y_degrees: f64,
    ) -> PyResult<Self> {
        Affine2D::skew_degrees(x_degrees, y_degrees)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn then(&self, next: &Self) -> PyResult<Self> {
        self.native
            .then(next.native)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn apply(&self, point: &Bound<'_, PyAny>) -> PyResult<(f64, f64)> {
        Ok(self.native.apply(extract_pair(point, "point")?))
    }

    fn inverse(&self) -> Option<Self> {
        self.native.inverse().map(|native| Self { native })
    }

    #[getter]
    fn coeffs(&self) -> (f64, f64, f64, f64, f64, f64) {
        let [a, b, c, d, tx, ty] = self.native.coeffs();
        (a, b, c, d, tx, ty)
    }

    #[getter]
    fn is_identity(&self) -> bool {
        self.native.is_identity()
    }

    #[getter]
    fn mixes_axes(&self) -> bool {
        self.native.mixes_axes()
    }
}

#[pyclass(
    name = "Transform2D",
    module = "lichtung_plot.coordinates",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyTransform2D {
    pub(crate) native: Transform2D,
}

#[pymethods]
impl PyTransform2D {
    #[staticmethod]
    fn data() -> Self {
        Self {
            native: Transform2D::data(),
        }
    }

    #[staticmethod]
    fn panel() -> Self {
        Self {
            native: Transform2D::panel(),
        }
    }

    #[staticmethod]
    fn figure() -> Self {
        Self {
            native: Transform2D::figure(),
        }
    }

    #[staticmethod]
    fn panel_px() -> Self {
        Self {
            native: Transform2D::panel_px(),
        }
    }

    #[staticmethod]
    fn figure_px() -> Self {
        Self {
            native: Transform2D::figure_px(),
        }
    }

    #[staticmethod]
    fn local() -> Self {
        Self {
            native: Transform2D::local(),
        }
    }

    #[staticmethod]
    fn blend(x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>) -> PyResult<Self> {
        Transform2D::blend(extract_transform(x)?, extract_transform(y)?)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn before(&self, affine: &PyAffine2D) -> Self {
        Self {
            native: self.native.clone().before(affine.native),
        }
    }

    fn after(&self, affine: &PyAffine2D) -> Self {
        Self {
            native: self.native.clone().after(affine.native),
        }
    }

    fn x_axis(&self, axis: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.clone().x_axis(extract_axis_ref(axis)?),
        })
    }

    fn y_axis(&self, axis: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.clone().y_axis(extract_axis_ref(axis)?),
        })
    }
}

#[pyclass(
    name = "DataClip",
    module = "lichtung_plot.coordinates",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyDataClip {
    pub(crate) native: DataClip,
}

#[pymethods]
impl PyDataClip {
    #[staticmethod]
    fn panel() -> Self {
        Self {
            native: DataClip::Panel,
        }
    }

    #[staticmethod]
    fn visible() -> Self {
        Self {
            native: DataClip::Visible,
        }
    }

    #[staticmethod]
    #[pyo3(signature = (shape, *, transform=None))]
    fn path(shape: &Bound<'_, PyAny>, transform: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let geom = extract_geometry(shape)?;
        let mut clip = DataClip::path(geom).map_err(native_error)?;
        if let Some(tf) = transform {
            clip = clip
                .transform(extract_transform(tf)?)
                .map_err(native_error)?;
        }
        Ok(Self { native: clip })
    }
}

// ============================================================================
// Style: LinePattern, PointShape, ColorStop, Paint, Stroke, PathEffect, ArrowStyle
// ============================================================================

#[pyclass(
    name = "LinePattern",
    module = "lichtung_plot.style",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyLinePattern {
    pub(crate) native: LinePattern,
}

#[pymethods]
impl PyLinePattern {
    #[staticmethod]
    fn solid() -> Self {
        Self {
            native: LinePattern::Solid,
        }
    }

    #[staticmethod]
    fn short_dash() -> Self {
        Self {
            native: LinePattern::ShortDash,
        }
    }

    #[staticmethod]
    fn medium_dash() -> Self {
        Self {
            native: LinePattern::MediumDash,
        }
    }

    #[staticmethod]
    fn dashed() -> Self {
        Self {
            native: LinePattern::Dashed,
        }
    }

    #[staticmethod]
    #[pyo3(signature = (lengths, *, offset=0.0, unit="px", gap_paint=None))]
    fn dashes(
        lengths: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = numeric_argument)] offset: f64,
        unit: &str,
        gap_paint: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let unit = DashUnit::parse_str(unit).map_err(native_error)?;
        let mut pat = LinePattern::dashes(extract_f64_vec(lengths, "lengths")?, offset)
            .map_err(native_error)?;
        pat = pat.dash_unit(unit);
        if let Some(gp) = gap_paint {
            pat = pat.gap_paint(extract_paint(gp)?);
        }
        Ok(Self { native: pat })
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.native {
            LinePattern::Solid => "solid",
            LinePattern::ShortDash => "short_dash",
            LinePattern::MediumDash => "medium_dash",
            LinePattern::Dashed => "dashed",
            LinePattern::Dashes(_) => "dashes",
            _ => "other",
        }
    }

    #[getter]
    fn lengths(&self) -> Option<Vec<f64>> {
        self.native.dash_pattern().map(|p| p.lengths().to_vec())
    }

    #[getter]
    fn offset(&self) -> f64 {
        self.native
            .dash_pattern()
            .map_or(0.0, core::style::DashPattern::offset)
    }

    #[getter]
    fn unit(&self) -> &'static str {
        self.native
            .dash_pattern()
            .map_or("px", |p| p.unit().as_str())
    }
}

#[pyclass(
    name = "PointShape",
    module = "lichtung_plot.style",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyPointShape {
    pub(crate) native: PointShape,
}

#[pymethods]
impl PyPointShape {
    #[staticmethod]
    fn circle() -> Self {
        Self {
            native: PointShape::Circle,
        }
    }

    #[staticmethod]
    fn square() -> Self {
        Self {
            native: PointShape::Square,
        }
    }

    #[staticmethod]
    fn diamond() -> Self {
        Self {
            native: PointShape::Diamond,
        }
    }

    #[staticmethod]
    fn triangle_up() -> Self {
        Self {
            native: PointShape::TriangleUp,
        }
    }

    #[staticmethod]
    fn triangle_down() -> Self {
        Self {
            native: PointShape::TriangleDown,
        }
    }

    #[staticmethod]
    fn plus() -> Self {
        Self {
            native: PointShape::Plus,
        }
    }

    #[staticmethod]
    fn cross() -> Self {
        Self {
            native: PointShape::Cross,
        }
    }

    #[staticmethod]
    fn asterisk() -> Self {
        Self {
            native: PointShape::Asterisk,
        }
    }

    #[staticmethod]
    fn hollow_circle() -> Self {
        Self {
            native: PointShape::HollowCircle,
        }
    }

    #[staticmethod]
    fn hollow_square() -> Self {
        Self {
            native: PointShape::HollowSquare,
        }
    }

    #[staticmethod]
    fn hollow_triangle_up() -> Self {
        Self {
            native: PointShape::HollowTriangleUp,
        }
    }

    #[staticmethod]
    fn hollow_diamond() -> Self {
        Self {
            native: PointShape::HollowDiamond,
        }
    }

    #[staticmethod]
    fn path(path: &PyPath2D) -> PyResult<Self> {
        PointShape::path(path.native.clone())
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.native {
            PointShape::Circle => "circle",
            PointShape::Square => "square",
            PointShape::Diamond => "diamond",
            PointShape::TriangleUp => "triangle_up",
            PointShape::TriangleDown => "triangle_down",
            PointShape::Plus => "plus",
            PointShape::Cross => "cross",
            PointShape::Asterisk => "asterisk",
            PointShape::HollowCircle => "hollow_circle",
            PointShape::HollowSquare => "hollow_square",
            PointShape::HollowTriangleUp => "hollow_triangle_up",
            PointShape::HollowDiamond => "hollow_diamond",
            PointShape::Path(_) => "path",
            _ => "other",
        }
    }
}

#[pyclass(
    name = "PaintStop",
    module = "lichtung_plot.style",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyColorStop {
    pub(crate) native: ColorStop,
}

#[pymethods]
impl PyColorStop {
    #[new]
    fn new(
        #[pyo3(from_py_with = numeric_argument)] offset: f64,
        color: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        ColorStop::new(offset, extract_color(color)?)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[getter]
    fn offset(&self) -> f64 {
        self.native.offset()
    }

    #[getter]
    fn color(&self) -> PyColor {
        PyColor {
            native: self.native.color(),
        }
    }
}

fn extract_stops(value: &Bound<'_, PyAny>) -> PyResult<Vec<ColorStop>> {
    let mut stops = Vec::new();
    for item in value.try_iter()? {
        let item = item?;
        if let Ok(cs) = item.extract::<PyRef<'_, PyColorStop>>() {
            stops.push(cs.native);
        } else if let Ok(pair) = item.cast::<PyTuple>() {
            if pair.len() != 2 {
                return Err(PyValueError::new_err(
                    "gradient stop tuple must be (offset, color)",
                ));
            }
            let offset: f64 = numeric_argument(&pair.get_item(0)?)?;
            let color = extract_color(&pair.get_item(1)?)?;
            stops.push(ColorStop::new(offset, color).map_err(native_error)?);
        } else {
            return Err(PyTypeError::new_err(
                "gradient stops must be ColorStop or (offset, Color) tuples",
            ));
        }
    }
    Ok(stops)
}

fn extract_paint_space(value: &Bound<'_, PyAny>) -> PyResult<PaintSpace> {
    if let Ok(s) = value.extract::<&str>() {
        if s == "object" || s == "object_bounding_box" {
            return Ok(PaintSpace::ObjectBoundingBox);
        }
        return Ok(PaintSpace::Coordinates(Box::new(
            Transform2D::from_name(s).map_err(native_error)?,
        )));
    }
    if let Ok(tf) = value.extract::<PyRef<'_, PyTransform2D>>() {
        return Ok(PaintSpace::Coordinates(Box::new(tf.native.clone())));
    }
    Err(PyTypeError::new_err(
        "paint space must be 'object', a coordinate space name, or Transform2D",
    ))
}

#[pyclass(
    name = "Paint",
    module = "lichtung_plot.style",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyPaint {
    pub(crate) native: Paint,
}

#[pymethods]
impl PyPaint {
    #[staticmethod]
    fn solid(color: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: Paint::solid(extract_color(color)?),
        })
    }

    #[staticmethod]
    #[pyo3(signature = (start, end, stops, *, spread="pad", space=None, transform=None))]
    fn linear(
        start: &Bound<'_, PyAny>,
        end: &Bound<'_, PyAny>,
        stops: &Bound<'_, PyAny>,
        spread: &str,
        space: Option<&Bound<'_, PyAny>>,
        transform: Option<&PyAffine2D>,
    ) -> PyResult<Self> {
        let mut p = Paint::linear(
            extract_pair(start, "start")?,
            extract_pair(end, "end")?,
            extract_stops(stops)?,
        )
        .map_err(native_error)?;
        p = p
            .spread(SpreadMode::parse_str(spread).map_err(native_error)?)
            .map_err(native_error)?;
        if let Some(sp) = space {
            p = p.space(extract_paint_space(sp)?).map_err(native_error)?;
        }
        if let Some(tf) = transform {
            p = p.transform(tf.native).map_err(native_error)?;
        }
        Ok(Self { native: p })
    }

    #[staticmethod]
    #[allow(
        clippy::too_many_arguments,
        reason = "complete radial gradient paint parameters"
    )]
    #[pyo3(signature = (center, radius, stops, *, focal=None, spread="pad", space=None, transform=None))]
    fn radial(
        center: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = numeric_argument)] radius: f64,
        stops: &Bound<'_, PyAny>,
        focal: Option<&Bound<'_, PyAny>>,
        spread: &str,
        space: Option<&Bound<'_, PyAny>>,
        transform: Option<&PyAffine2D>,
    ) -> PyResult<Self> {
        let mut p = Paint::radial(
            extract_pair(center, "center")?,
            radius,
            extract_stops(stops)?,
        )
        .map_err(native_error)?;
        if let Some(f) = focal {
            let fp = extract_pair(f, "focal")?;
            if let Paint::Radial(ref mut r) = p {
                r.focal = Some(fp);
            }
        }
        p = p
            .spread(SpreadMode::parse_str(spread).map_err(native_error)?)
            .map_err(native_error)?;
        if let Some(sp) = space {
            p = p.space(extract_paint_space(sp)?).map_err(native_error)?;
        }
        if let Some(tf) = transform {
            p = p.transform(tf.native).map_err(native_error)?;
        }
        Ok(Self { native: p })
    }

    #[staticmethod]
    #[pyo3(signature = (angle, spacing, width, color, *, background=None, origin=None))]
    fn hatch(
        #[pyo3(from_py_with = numeric_argument)] angle: f64,
        #[pyo3(from_py_with = numeric_argument)] spacing: f64,
        #[pyo3(from_py_with = numeric_argument)] width: f64,
        color: &Bound<'_, PyAny>,
        background: Option<&Bound<'_, PyAny>>,
        origin: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut p =
            Paint::hatch(angle, spacing, width, extract_color(color)?).map_err(native_error)?;
        if let Some(bg) = background {
            p = p.background(extract_color(bg)?).map_err(native_error)?;
        }
        if let Some(orig) = origin {
            p = p
                .origin(extract_pair(orig, "origin")?)
                .map_err(native_error)?;
        }
        Ok(Self { native: p })
    }

    #[staticmethod]
    #[pyo3(signature = (source, size, *, origin=None, transform=None))]
    fn tile(
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
        size: &Bound<'_, PyAny>,
        origin: Option<&Bound<'_, PyAny>>,
        transform: Option<&PyAffine2D>,
    ) -> PyResult<Self> {
        let sz = extract_pair(size, "size")?;
        let mut p = if let Ok(asset) = source.extract::<PyRef<'_, PyImageAsset>>() {
            Paint::tile_image(asset.native.clone(), sz).map_err(native_error)?
        } else if let Ok(el) = source.extract::<PyRef<'_, PyElement>>() {
            let (native, roots) = el.snapshot(py)?;
            if native.has_custom_callback() || !roots.is_empty() {
                return Err(PyValueError::new_err(
                    "Paint.tile does not accept Element callbacks or callback-backed PixelData",
                ));
            }
            Paint::tile_element(native, sz).map_err(native_error)?
        } else {
            return Err(PyTypeError::new_err(
                "Paint.tile source must be ImageAsset or Element",
            ));
        };
        if let Some(orig) = origin {
            p = p
                .origin(extract_pair(orig, "origin")?)
                .map_err(native_error)?;
        }
        if let Some(tf) = transform {
            p = p.transform(tf.native).map_err(native_error)?;
        }
        Ok(Self { native: p })
    }

    fn spread(&self, spread: &str) -> PyResult<Self> {
        self.native
            .clone()
            .spread(SpreadMode::parse_str(spread).map_err(native_error)?)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn space(&self, space: &Bound<'_, PyAny>) -> PyResult<Self> {
        self.native
            .clone()
            .space(extract_paint_space(space)?)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn transform(&self, affine: &PyAffine2D) -> PyResult<Self> {
        self.native
            .clone()
            .transform(affine.native)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn background(&self, color: &Bound<'_, PyAny>) -> PyResult<Self> {
        self.native
            .clone()
            .background(extract_color(color)?)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn origin(&self, origin: &Bound<'_, PyAny>) -> PyResult<Self> {
        self.native
            .clone()
            .origin(extract_pair(origin, "origin")?)
            .map(|native| Self { native })
            .map_err(native_error)
    }
}

#[pyclass(
    name = "Stroke",
    module = "lichtung_plot.style",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyStroke {
    pub(crate) native: Stroke,
}

#[pymethods]
impl PyStroke {
    #[new]
    #[pyo3(signature = (paint, width=1.0, *, pattern=None, cap="butt", join="miter", miter_limit=4.0, space="screen"))]
    fn new(
        paint: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = numeric_argument)] width: f64,
        pattern: Option<&Bound<'_, PyAny>>,
        cap: &str,
        join: &str,
        #[pyo3(from_py_with = numeric_argument)] miter_limit: f64,
        space: &str,
    ) -> PyResult<Self> {
        let mut st = Stroke::new(extract_paint(paint)?, width).map_err(native_error)?;
        if let Some(pat) = pattern {
            st = st.pattern(extract_line_pattern(pat)?);
        }
        st = st
            .cap(LineCap::parse_str(cap).map_err(native_error)?)
            .join(LineJoin::parse_str(join).map_err(native_error)?)
            .miter_limit(miter_limit)
            .map_err(native_error)?
            .space(match space {
                "screen" => StrokeSpace::Screen,
                "local" => StrokeSpace::Local,
                other => {
                    return Err(PyValueError::new_err(format!(
                        "stroke space must be 'screen' or 'local'; got {other:?}"
                    )));
                }
            });
        Ok(Self { native: st })
    }

    #[getter]
    fn width(&self) -> f64 {
        self.native.get_width()
    }

    #[getter]
    fn cap(&self) -> &'static str {
        self.native.get_cap().as_str()
    }

    #[getter]
    fn join(&self) -> &'static str {
        self.native.get_join().as_str()
    }

    #[getter]
    fn miter_limit(&self) -> f64 {
        self.native.get_miter_limit()
    }

    #[getter]
    fn space(&self) -> &'static str {
        match self.native.get_space() {
            StrokeSpace::Local => "local",
            _ => "screen",
        }
    }

    #[getter]
    fn pattern(&self) -> PyLinePattern {
        PyLinePattern {
            native: self.native.get_pattern().clone(),
        }
    }

    #[getter]
    fn paint(&self) -> PyPaint {
        PyPaint {
            native: self.native.get_paint().clone(),
        }
    }
}

#[pyclass(
    name = "PathEffect",
    module = "lichtung_plot.style",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyPathEffect {
    pub(crate) native: PathEffect,
}

#[pymethods]
impl PyPathEffect {
    #[staticmethod]
    fn normal() -> Self {
        Self {
            native: PathEffect::normal(),
        }
    }

    #[staticmethod]
    #[pyo3(signature = (color, offset=(0.0, 0.0)))]
    fn shadow(color: &Bound<'_, PyAny>, offset: (f64, f64)) -> PyResult<Self> {
        PathEffect::shadow(extract_color(color)?, offset)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (stroke, *, offset=(0.0, 0.0)))]
    fn stroke(stroke: &PyStroke, offset: (f64, f64)) -> PyResult<Self> {
        PathEffect::stroke(stroke.native.clone())
            .offset(offset)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (*, fill=None, stroke=None, offset=(0.0, 0.0)))]
    fn paint(
        fill: Option<&Bound<'_, PyAny>>,
        stroke: Option<&PyStroke>,
        offset: (f64, f64),
    ) -> PyResult<Self> {
        let fill = fill.map(extract_paint).transpose()?;
        let stroke = stroke.map(|s| s.native.clone());
        PathEffect::paint(fill, stroke)
            .map_err(native_error)?
            .offset(offset)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn offset(
        &self,
        #[pyo3(from_py_with = numeric_argument)] dx: f64,
        #[pyo3(from_py_with = numeric_argument)] dy: f64,
    ) -> PyResult<Self> {
        self.native
            .clone()
            .offset((dx, dy))
            .map(|native| Self { native })
            .map_err(native_error)
    }
}

#[pyclass(
    name = "ArrowStyle",
    module = "lichtung_plot.style",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyArrowStyle {
    pub(crate) native: ArrowStyle,
}

#[pymethods]
impl PyArrowStyle {
    #[new]
    #[pyo3(signature = (head="open", ends="last", length=8.0, width=6.0))]
    fn new(
        head: &str,
        ends: &str,
        #[pyo3(from_py_with = numeric_argument)] length: f64,
        #[pyo3(from_py_with = numeric_argument)] width: f64,
    ) -> PyResult<Self> {
        ArrowStyle::new(
            ArrowHead::parse_str(head).map_err(native_error)?,
            ArrowEnds::parse_str(ends).map_err(native_error)?,
            length,
            width,
        )
        .map(|native| Self { native })
        .map_err(native_error)
    }

    #[staticmethod]
    fn open() -> Self {
        Self {
            native: ArrowStyle::open(),
        }
    }

    #[staticmethod]
    fn filled() -> Self {
        Self {
            native: ArrowStyle::filled(),
        }
    }

    fn ends(&self, ends: &str) -> PyResult<Self> {
        Ok(Self {
            native: self
                .native
                .ends(ArrowEnds::parse_str(ends).map_err(native_error)?),
        })
    }
}

// ============================================================================
// PixelData & CustomElementContext & Element
// ============================================================================

#[pyclass(
    name = "ConnectorSpec",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyConnectorSpec {
    pub(crate) native: ConnectorSpec,
    arrow: Option<ArrowStyle>,
}

impl PyConnectorSpec {
    fn from_element(element: &Element) -> Option<Self> {
        let spec = element.get_connector()?;
        Some(Self {
            native: spec.clone(),
            arrow: element.get_arrow(),
        })
    }
}

#[pymethods]
impl PyConnectorSpec {
    #[getter]
    fn start(&self) -> PyPlacePoint {
        PyPlacePoint {
            native: self.native.start.clone(),
        }
    }

    #[getter]
    fn end(&self) -> PyPlacePoint {
        PyPlacePoint {
            native: self.native.end.clone(),
        }
    }

    #[getter]
    fn shrink_start_px(&self) -> f64 {
        self.native.shrink_start_px
    }

    #[getter]
    fn shrink_end_px(&self) -> f64 {
        self.native.shrink_end_px
    }

    #[getter]
    fn curve(&self) -> Option<PyCurveShape> {
        self.native.curve.map(|native| PyCurveShape { native })
    }

    #[getter]
    fn arrow(&self) -> Option<PyArrowStyle> {
        self.arrow.map(|native| PyArrowStyle { native })
    }
}

#[pyclass(name = "PixelData", module = "lichtung_plot.elements", weakref)]
pub(crate) struct PyPixelData {
    pub(crate) native: PixelData,
    pub(crate) roots: CallbackRoots,
}

#[pymethods]
impl PyPixelData {
    #[staticmethod]
    #[allow(
        clippy::too_many_arguments,
        reason = "complete scalar pixel-data specification"
    )]
    #[pyo3(signature = (values, *, extent=None, origin="upper", sampling="nearest", stage="rgba", color_scale=None, missing_color=None))]
    fn scalar(
        py: Python<'_>,
        values: &Bound<'_, PyAny>,
        extent: Option<(f64, f64, f64, f64)>,
        origin: &str,
        sampling: &str,
        stage: &str,
        color_scale: Option<&Bound<'_, PyAny>>,
        missing_color: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let (width, height, flat) =
            if let Some((rows, cols, flat)) = crate::input::extract_pixel_numeric_grid(values)? {
                (cols, rows, flat)
            } else {
                let rows = iter_items(values, "scalar values")?;
                if rows.is_empty() {
                    return Err(PyValueError::new_err("scalar PixelData must be non-empty"));
                }
                let height = rows.len();
                let mut width: Option<usize> = None;
                let mut flat = Vec::new();
                for row in rows {
                    let cols = iter_items(&row, "scalar row")?;
                    match width {
                        None => {
                            if cols.is_empty() {
                                return Err(PyValueError::new_err(
                                    "scalar PixelData row must be non-empty",
                                ));
                            }
                            width = Some(cols.len());
                        }
                        Some(w) if cols.len() != w => {
                            return Err(PyValueError::new_err(format!(
                                "scalar PixelData rows must have uniform width {w}; got {}",
                                cols.len()
                            )));
                        }
                        _ => {}
                    }
                    for cell in cols {
                        if cell.is_none() {
                            flat.push(None);
                        } else {
                            // Preserve present NaN/inf so core validation rejects invalid science
                            // while `None` encodes true missingness.
                            let v: f64 = numeric_argument(&cell)?;
                            flat.push(Some(v));
                        }
                    }
                }
                (width.unwrap_or(0), height, flat)
            };
        let mut pd = PixelData::scalar(width, height, flat).map_err(native_error)?;
        if let Some((x0, x1, y0, y1)) = extent {
            pd = pd.extent(x0, x1, y0, y1).map_err(native_error)?;
        }
        pd = pd
            .origin(ImageOrigin::parse_str(origin).map_err(native_error)?)
            .sampling(ImageSampling::parse_str(sampling).map_err(native_error)?)
            .interpolation_stage(InterpolationStage::parse_str(stage).map_err(native_error)?)
            .map_err(native_error)?;
        let mut roots = Vec::new();
        if let Some(cs) = color_scale {
            let (cn, cr) = super::policy::extract_continuous_color_scale(py, cs)?;
            pd = pd.color_scale(cn).map_err(native_error)?;
            roots = cr;
        }
        if let Some(mc) = missing_color {
            pd = pd.missing_color(extract_color(mc)?).map_err(native_error)?;
        }
        Ok(Self { native: pd, roots })
    }

    #[staticmethod]
    #[pyo3(signature = (pixels, *, extent=None, origin="upper", sampling="nearest"))]
    fn rgba8(
        pixels: &Bound<'_, PyAny>,
        extent: Option<(f64, f64, f64, f64)>,
        origin: &str,
        sampling: &str,
    ) -> PyResult<Self> {
        let (width, height, bytes) =
            if let Some(parsed) = crate::input::extract_pixel_rgba8_array(pixels)? {
                parsed
            } else {
                let rows = iter_items(pixels, "rgba8 pixels")?;
                if rows.is_empty() {
                    return Err(PyValueError::new_err("rgba8 PixelData must be non-empty"));
                }
                let height = rows.len();
                let mut width: Option<usize> = None;
                let mut bytes = Vec::new();
                for row in rows {
                    let cols = iter_items(&row, "rgba8 row")?;
                    match width {
                        None => {
                            if cols.is_empty() {
                                return Err(PyValueError::new_err(
                                    "rgba8 PixelData row must be non-empty",
                                ));
                            }
                            width = Some(cols.len());
                        }
                        Some(w) if cols.len() != w => {
                            return Err(PyValueError::new_err(format!(
                                "rgba8 PixelData rows must have uniform width {w}; got {}",
                                cols.len()
                            )));
                        }
                        _ => {}
                    }
                    for px in cols {
                        let ch = iter_items(&px, "rgba8 pixel")?;
                        if ch.len() != 4 {
                            return Err(PyValueError::new_err(format!(
                                "rgba8 pixel must have 4 channels (R, G, B, A); got {}",
                                ch.len()
                            )));
                        }
                        for c in ch {
                            if c.is_instance_of::<pyo3::types::PyBool>() {
                                return Err(PyTypeError::new_err(
                                    "rgba8 pixel channel must be an int in 0..=255, not bool",
                                ));
                            }
                            bytes.push(c.extract::<u8>()?);
                        }
                    }
                }
                (width.unwrap_or(0), height, bytes)
            };
        let mut pd = PixelData::rgba8(width, height, bytes).map_err(native_error)?;
        if let Some((x0, x1, y0, y1)) = extent {
            pd = pd.extent(x0, x1, y0, y1).map_err(native_error)?;
        }
        pd = pd
            .origin(ImageOrigin::parse_str(origin).map_err(native_error)?)
            .sampling(ImageSampling::parse_str(sampling).map_err(native_error)?);
        Ok(Self {
            native: pd,
            roots: Vec::new(),
        })
    }

    #[staticmethod]
    #[pyo3(signature = (grids, scale, *, extent=None, origin="upper", sampling="nearest"))]
    fn components(
        py: Python<'_>,
        grids: &Bound<'_, PyAny>,
        scale: &super::color_scales::PyComponentColorScale,
        extent: Option<(f64, f64, f64, f64)>,
        origin: &str,
        sampling: &str,
    ) -> PyResult<Self> {
        let items = iter_items(grids, "component grids")?;
        let mut parsed = Vec::with_capacity(items.len());
        for (idx, grid) in items.iter().enumerate() {
            if let Some((height, width, flat)) = crate::input::extract_pixel_numeric_grid(grid)? {
                parsed.push((height, width, flat));
                continue;
            }
            let rows = iter_items(grid, &format!("component[{idx}] grid"))?;
            if rows.is_empty() {
                return Err(crate::data_error(format!(
                    "component[{idx}] grid must be non-empty"
                )));
            }
            let height = rows.len();
            let mut width: Option<usize> = None;
            let mut flat = Vec::new();
            for row in rows {
                let cols = iter_items(&row, &format!("component[{idx}] row"))?;
                match width {
                    None => {
                        if cols.is_empty() {
                            return Err(crate::data_error(format!(
                                "component[{idx}] grid row must be non-empty"
                            )));
                        }
                        width = Some(cols.len());
                    }
                    Some(w) if cols.len() != w => {
                        return Err(crate::data_error(format!(
                            "component[{idx}] grid rows must have uniform width {w}; got {}",
                            cols.len()
                        )));
                    }
                    _ => {}
                }
                for cell in cols {
                    if cell.is_none() {
                        flat.push(None);
                    } else {
                        // Preserve present NaN/inf so core validation rejects invalid science
                        // rather than masking it as missing (`22a`).
                        let v: f64 = numeric_argument(&cell)?;
                        flat.push(Some(v));
                    }
                }
            }
            parsed.push((height, width.unwrap_or(0), flat));
        }
        let (scale_native, scale_roots) = scale.snapshot(py)?;
        let mut pd = PixelData::components(parsed, scale_native).map_err(native_error)?;
        if let Some((x0, x1, y0, y1)) = extent {
            pd = pd.extent(x0, x1, y0, y1).map_err(native_error)?;
        }
        pd = pd
            .origin(ImageOrigin::parse_str(origin).map_err(native_error)?)
            .sampling(ImageSampling::parse_str(sampling).map_err(native_error)?);
        Ok(Self {
            native: pd,
            roots: scale_roots,
        })
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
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

    #[getter]
    fn width(&self) -> usize {
        self.native.dimensions().0
    }

    #[getter]
    fn height(&self) -> usize {
        self.native.dimensions().1
    }

    #[getter]
    fn extent(&self) -> (f64, f64, f64, f64) {
        self.native.resolved_extent()
    }
}

#[pyclass(
    name = "CustomElementContext",
    module = "lichtung_plot.elements",
    frozen
)]
pub(crate) struct PyCustomElementContext {
    pub(crate) native: CustomElementContext,
    pub(crate) alive: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) thread: std::thread::ThreadId,
}

impl PyCustomElementContext {
    fn check_live(&self) -> PyResult<()> {
        if !self.alive.load(std::sync::atomic::Ordering::Acquire) {
            return Err(PyRuntimeError::new_err(
                "CustomElementContext cannot be accessed after the Element.custom callback has returned",
            ));
        }
        if std::thread::current().id() != self.thread {
            return Err(PyRuntimeError::new_err(
                "CustomElementContext cannot be accessed from a different thread",
            ));
        }
        Ok(())
    }
}

#[pymethods]
impl PyCustomElementContext {
    #[getter]
    fn scope(&self) -> PyResult<&'static str> {
        self.check_live()?;
        Ok(self.native.scope.as_str())
    }

    #[getter]
    fn row_slots<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check_live()?;
        PyTuple::new(py, &self.native.row_slots)
    }

    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check_live()?;
        PyTuple::new(py, &self.native.source_rows)
    }

    #[getter]
    fn group(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.check_live()?;
        self.native
            .group
            .as_ref()
            .map(|k| key_object(py, k))
            .transpose()
    }

    #[getter]
    fn x<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check_live()?;
        PyTuple::new(py, &self.native.x)
    }

    #[getter]
    fn y<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check_live()?;
        PyTuple::new(py, &self.native.y)
    }

    #[getter]
    fn x_keys<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check_live()?;
        let items = self
            .native
            .x_keys
            .iter()
            .map(|opt| opt.as_ref().map(|k| key_object(py, k)).transpose())
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, items)
    }

    #[getter]
    fn y_keys<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check_live()?;
        let items = self
            .native
            .y_keys
            .iter()
            .map(|opt| opt.as_ref().map(|k| key_object(py, k)).transpose())
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, items)
    }

    #[getter]
    fn text<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check_live()?;
        PyTuple::new(py, &self.native.text)
    }
}

#[derive(Debug)]
pub(crate) struct CrossbarColumnSpecs {
    pub(crate) x: Option<Py<PyAny>>,
    pub(crate) lower: Option<Py<PyAny>>,
    pub(crate) middle: Option<Py<PyAny>>,
    pub(crate) upper: Option<Py<PyAny>>,
    pub(crate) notch_lower: Option<Py<PyAny>>,
    pub(crate) notch_upper: Option<Py<PyAny>>,
    pub(crate) body_width: Option<Py<PyAny>>,
}

impl CrossbarColumnSpecs {
    fn clone_ref(&self, py: Python<'_>) -> Self {
        Self {
            x: self.x.as_ref().map(|v| v.clone_ref(py)),
            lower: self.lower.as_ref().map(|v| v.clone_ref(py)),
            middle: self.middle.as_ref().map(|v| v.clone_ref(py)),
            upper: self.upper.as_ref().map(|v| v.clone_ref(py)),
            notch_lower: self.notch_lower.as_ref().map(|v| v.clone_ref(py)),
            notch_upper: self.notch_upper.as_ref().map(|v| v.clone_ref(py)),
            body_width: self.body_width.as_ref().map(|v| v.clone_ref(py)),
        }
    }

    fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        for item in [
            &self.x,
            &self.lower,
            &self.middle,
            &self.upper,
            &self.notch_lower,
            &self.notch_upper,
            &self.body_width,
        ]
        .into_iter()
        .flatten()
        {
            visit.call(item)?;
        }
        Ok(())
    }
}

pub(crate) fn extract_crossbar_body_width(
    value: &Bound<'_, PyAny>,
) -> PyResult<lichtung_plot::plots::MarkWidth> {
    if let Ok(mw) = value.extract::<PyRef<'_, crate::values::bar::PyMarkWidth>>() {
        return Ok(mw.native.clone());
    }
    let width: f64 = numeric_argument(value)?;
    lichtung_plot::plots::MarkWidth::slot(width).map_err(native_error)
}

#[pyclass(name = "Element", module = "lichtung_plot", weakref)]
pub(crate) struct PyElement {
    native: Option<Element>,
    roots: CallbackRoots,
    layout_root: Option<Py<callbacks::CallbackHolder>>,
    crossbar_columns: Option<CrossbarColumnSpecs>,
}

impl PyElement {
    pub(crate) fn plain(native: Element) -> Self {
        Self {
            native: Some(native),
            roots: Vec::new(),
            layout_root: None,
            crossbar_columns: None,
        }
    }

    pub(crate) fn from_parts(native: Element, roots: CallbackRoots) -> Self {
        Self {
            native: Some(native),
            roots,
            layout_root: None,
            crossbar_columns: None,
        }
    }

    pub(crate) fn crossbar_columns(&self, py: Python<'_>) -> Option<CrossbarColumnSpecs> {
        self.crossbar_columns.as_ref().map(|c| c.clone_ref(py))
    }

    /// Local panels and rails have no scientific data bindings. Their
    /// layout holders are resolved from the selected native subtree alone.
    pub(crate) fn local_snapshot(py: Python<'_>, native: Element) -> PyResult<Self> {
        Self::selected(py, native, &callbacks::ElementCallbacks::default())
    }

    pub(crate) fn selected(
        py: Python<'_>,
        native: Element,
        callbacks: &callbacks::ElementCallbacks<'_>,
    ) -> PyResult<Self> {
        let (roots, layout) = callbacks.select(py, &native)?;
        Ok(Self::from_parts_with_layout(native, roots, layout))
    }

    pub(crate) fn selected_children<'py>(
        py: Python<'py>,
        children: Option<&[Element]>,
        roots: &CallbackRoots,
    ) -> PyResult<Option<Bound<'py, PyTuple>>> {
        let Some(children) = children else {
            return Ok(None);
        };
        let index = callbacks::ElementCallbacks::index(py, roots)?;
        let mut wrapped = Vec::new();
        wrapped
            .try_reserve(children.len())
            .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
        for child in children {
            wrapped.push(Self::selected(py, child.clone(), &index)?);
        }
        Ok(Some(PyTuple::new(py, wrapped)?))
    }

    pub(super) fn from_parts_with_layout(
        native: Element,
        roots: CallbackRoots,
        layout_root: Option<Py<callbacks::CallbackHolder>>,
    ) -> Self {
        Self {
            native: Some(native),
            roots,
            layout_root,
            crossbar_columns: None,
        }
    }

    fn ensure_live_native(&self, py: Python<'_>) -> PyResult<&Element> {
        let native = self.native.as_ref().ok_or_else(cleared_element)?;
        callbacks::ensure_live(py, &self.roots)?;
        if let Some(root) = &self.layout_root {
            callbacks::ensure_live(py, std::slice::from_ref(root))?;
        }
        Ok(native)
    }

    fn snapshot_owned(
        &self,
        py: Python<'_>,
    ) -> PyResult<(
        Element,
        CallbackRoots,
        Option<Py<callbacks::CallbackHolder>>,
    )> {
        let native = self.ensure_live_native(py)?.clone();
        let roots = callbacks::clone_roots(py, &self.roots)?;
        let layout_root = self.layout_root.as_ref().map(|root| root.clone_ref(py));
        Ok((native, roots, layout_root))
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<(Element, CallbackRoots)> {
        let (native, mut roots, layout_root) = self.snapshot_owned(py)?;
        if let Some(layout_root) = layout_root {
            roots
                .try_reserve(1)
                .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
            roots.push(layout_root);
        }
        Ok((native, roots))
    }
}

#[pyclass(
    name = "PointLabels",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyPointLabels(pub(crate) lichtung_plot::elements::PointLabels);

#[pymethods]
impl PyPointLabels {
    #[getter]
    fn layout(&self) -> Option<super::PyTextLayout> {
        self.0
            .get_layout()
            .cloned()
            .map(|native| super::PyTextLayout { native })
    }
    #[getter]
    fn color(&self) -> Option<super::PyColor> {
        self.0.get_color().map(|native| super::PyColor { native })
    }
    #[getter]
    fn alpha(&self) -> Option<f64> {
        self.0.get_alpha()
    }
    #[getter]
    fn syntax(&self) -> Option<&'static str> {
        self.0.get_syntax().map(lichtung_plot::TextSyntax::as_str)
    }
    #[getter]
    fn repel(&self) -> Option<super::PyLabelRepel> {
        self.0
            .get_repel()
            .cloned()
            .map(|native| super::PyLabelRepel { native })
    }
}

#[pyclass(
    name = "BracketSpec",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyBracketSpec(pub(crate) BracketSpec);

#[pymethods]
impl PyBracketSpec {
    #[getter]
    fn endpoints<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.0
            .endpoints
            .as_ref()
            .map(|[start, end]| {
                PyTuple::new(
                    py,
                    [
                        PyDataPosition {
                            native: start.clone(),
                        },
                        PyDataPosition {
                            native: end.clone(),
                        },
                    ],
                )
            })
            .transpose()
    }

    #[getter]
    fn shape(&self) -> &'static str {
        bracket_shape_name(self.0.shape)
    }

    #[getter]
    fn side(&self) -> &'static str {
        bracket_side_name(self.0.side)
    }

    #[getter]
    fn bracket_depth_px(&self) -> Option<f64> {
        self.0.bracket_depth_px
    }

    #[getter]
    fn bracket_offset_px(&self) -> Option<f64> {
        self.0.bracket_offset_px
    }

    #[getter]
    fn text(&self) -> Option<PyText> {
        self.0.get_text().map(PyText::from)
    }
}

#[pymethods]
impl PyElement {
    fn get_point_labels(&self, py: Python<'_>) -> PyResult<Option<PyPointLabels>> {
        let (native, _) = self.snapshot(py)?;
        Ok(native.get_point_labels().cloned().map(PyPointLabels))
    }

    fn get_text(&self, py: Python<'_>) -> PyResult<Option<PyText>> {
        let (native, _) = self.snapshot(py)?;
        if let Some(spec) = native.get_bracket() {
            return Ok(spec.get_text().map(PyText::from));
        }
        Ok(native.get_text().map(PyText::from))
    }

    fn get_at(&self, py: Python<'_>) -> PyResult<Option<PyTextPosition>> {
        let (native, _) = self.snapshot(py)?;
        Ok(native
            .get_at()
            .cloned()
            .map(|native| PyTextPosition { native }))
    }

    /// Authored x length, captured reference and panel corner.
    fn get_scale_bar(
        &self,
        py: Python<'_>,
    ) -> PyResult<Option<(f64, Option<super::units::PyUnit>, &'static str)>> {
        use core::coordinates::DataAreaCorner;
        let (native, _) = self.snapshot(py)?;
        let Some(guide) = native.get_guide() else {
            return Ok(None);
        };
        let core::elements::GuideGeometry::ScaleBar { length, anchor } = *guide.geometry() else {
            return Ok(None);
        };
        let anchor = match anchor {
            DataAreaCorner::BottomLeft => "bottom_left",
            DataAreaCorner::BottomRight => "bottom_right",
            DataAreaCorner::TopLeft => "top_left",
            DataAreaCorner::TopRight => "top_right",
        };
        Ok(Some((
            length,
            guide.get_scale_bar_unit().map(Into::into),
            anchor,
        )))
    }

    fn get_bracket(&self, py: Python<'_>) -> PyResult<Option<PyBracketSpec>> {
        let (native, _) = self.snapshot(py)?;
        Ok(native.get_bracket().cloned().map(PyBracketSpec))
    }

    fn get_bracket_depth_px(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(self.ensure_live_native(py)?.get_bracket_depth_px())
    }

    fn get_bracket_offset_px(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(self.ensure_live_native(py)?.get_bracket_offset_px())
    }

    #[staticmethod]
    #[pyo3(signature = (start, end, *, text=None, shape="curly", side="left", bracket_depth_px=None, bracket_offset_px=None))]
    fn bracket(
        start: &Bound<'_, PyAny>,
        end: &Bound<'_, PyAny>,
        text: Option<&Bound<'_, PyAny>>,
        shape: &str,
        side: &str,
        #[pyo3(from_py_with = numeric_argument)] bracket_depth_px: Option<f64>,
        #[pyo3(from_py_with = numeric_argument)] bracket_offset_px: Option<f64>,
    ) -> PyResult<Self> {
        let shape = parse_bracket_shape(shape)?;
        let side = parse_bracket_side(side)?;
        let mut element = Element::bracket(
            extract_data_position(start, "bracket start")?,
            extract_data_position(end, "bracket end")?,
        )
        .map_err(native_error)?;
        element = element
            .bracket_shape(shape)
            .map_err(native_error)?
            .bracket_side(side)
            .map_err(native_error)?;
        if let Some(text) = text {
            element = element
                .bracket_text(extract_text(text)?)
                .map_err(native_error)?;
        }
        if let Some(depth) = bracket_depth_px {
            element = element.bracket_depth_px(depth).map_err(native_error)?;
        }
        if let Some(offset) = bracket_offset_px {
            element = element.bracket_offset_px(offset).map_err(native_error)?;
        }
        Ok(Self::plain(element))
    }

    fn get_mappings<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let native = self.ensure_live_native(py)?;
        let index = callbacks::ElementCallbacks::index(py, &self.roots)?;
        let result = native
            .get_mappings()
            .into_iter()
            .map(|mapping| {
                let roots = index.mapping(py, mapping.expression())?;
                Ok(mapping::PyElementMapping {
                    native: mapping,
                    roots,
                })
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, result)
    }

    #[staticmethod]
    fn bracket_template() -> Self {
        Self::plain(Element::bracket_template())
    }

    #[staticmethod]
    #[pyo3(signature = (*, x=None, y=None, line_color=None, fill=None))]
    fn point(
        py: Python<'_>,
        x: Option<&Bound<'_, PyAny>>,
        y: Option<&Bound<'_, PyAny>>,
        line_color: Option<&Bound<'_, PyAny>>,
        fill: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let element = if let Some(el) = mapping::template(Element::point(), [x, y])? {
            el
        } else {
            match (x, y) {
                (None, None) => Self::plain(Element::point()),
                (Some(xv), Some(yv)) => {
                    if (xv.is_instance_of::<PyInt>()
                        || xv.is_instance_of::<PyFloat>()
                        || xv.is_instance_of::<PyQuantity>())
                        && !xv.is_instance_of::<PyBool>()
                    {
                        let fx = coordinate(xv)?;
                        let fy = coordinate(yv)?;
                        Element::point_at(fx, fy)
                            .map(Self::plain)
                            .map_err(native_error)?
                    } else {
                        Element::points(extract_f64_vec(xv, "x")?, extract_f64_vec(yv, "y")?)
                            .map(Self::plain)
                            .map_err(native_error)?
                    }
                }
                _ => return Err(PyValueError::new_err(
                    "Element.point requires both x and y, or neither for a layer-bound template",
                )),
            }
        };
        with_paint_template_args(py, element, fill, line_color)
    }

    #[staticmethod]
    #[pyo3(signature = (*, x=None, y=None, group=None, connection=None, line_color=None, fill=None))]
    fn line(
        py: Python<'_>,
        x: Option<&Bound<'_, PyAny>>,
        y: Option<&Bound<'_, PyAny>>,
        group: Option<&mapping::PyMappingExpression>,
        connection: Option<&Bound<'_, PyAny>>,
        line_color: Option<&Bound<'_, PyAny>>,
        fill: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        use lichtung_plot::elements::LineGrouping;
        let template = mapping::template(Element::line(), [x, y])?;
        let mut element =
            if let Some(group) = group {
                if template.is_none() && (x.is_some() || y.is_some()) {
                    return Err(PyTypeError::new_err(
                        "cannot combine inline coordinates with a statistical group",
                    ));
                }
                let mut element = template.unwrap_or_else(|| Self::plain(Element::line()));
                element
                    .roots
                    .extend(callbacks::clone_live_roots(py, &group.roots)?);
                element.native = Some(
                    element
                        .native
                        .take()
                        .expect("new line template")
                        .group(group.native.clone()),
                );
                element
            } else if let Some(el) = template {
                el
            } else {
                match (x, y) {
                    (None, None) => Self::plain(Element::line()),
                    (Some(xv), Some(yv)) => {
                        Element::line_xy(extract_f64_vec(xv, "x")?, extract_f64_vec(yv, "y")?)
                            .map(Self::plain)
                            .map_err(native_error)?
                    }
                    _ => return Err(PyValueError::new_err(
                        "Element.line requires both x and y, or neither for a layer-bound template",
                    )),
                }
            };
        if let Some(connection) = connection {
            let template = super::connection::extract(connection)?;
            let line = element.native.take().expect("new line");
            element.native = Some(line.connection(template).map_err(native_error)?);
        }
        with_paint_template_args(py, element, fill, line_color)
    }

    #[staticmethod]
    #[pyo3(signature = (start=None, end=None, *, x0=None, y0=None, x1=None, y1=None))]
    fn segment(
        start: Option<&Bound<'_, PyAny>>,
        end: Option<&Bound<'_, PyAny>>,
        x0: Option<&Bound<'_, PyAny>>,
        y0: Option<&Bound<'_, PyAny>>,
        x1: Option<&Bound<'_, PyAny>>,
        y1: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        if [x0, y0, x1, y1]
            .iter()
            .flatten()
            .any(|v| v.is_instance_of::<mapping::PyMappingExpression>())
        {
            if start.is_some() || end.is_some() {
                return Err(PyTypeError::new_err(
                    "cannot combine start/end coordinates with statistical mappings",
                ));
            }
            let [Some(a), Some(b), Some(c), Some(d)] = [x0, y0, x1, y1] else {
                return Err(PyTypeError::new_err(
                    "Element.segment requires all four x0, y0, x1, y1 statistical mappings",
                ));
            };
            let mut roots = Vec::new();
            let mut expr = |value| mapping::coordinate(value, &mut roots);
            let segment = Element::segment(expr(a)?, expr(b)?, expr(c)?, expr(d)?);
            return Ok(Self::from_parts(segment, roots));
        }
        if let (Some(s), Some(e)) = (start, end) {
            if x0.is_some() || y0.is_some() || x1.is_some() || y1.is_some() {
                return Err(PyValueError::new_err(
                    "pass either (start, end) or (x0, y0, x1, y1), not both",
                ));
            }
            let (ax, ay) = coordinate_pair(s)?;
            let (bx, by) = coordinate_pair(e)?;
            return Element::segment_xy(ax, ay, bx, by)
                .map(Self::plain)
                .map_err(native_error);
        }
        if start.is_some() || end.is_some() {
            return Err(PyValueError::new_err(
                "Element.segment requires both start and end",
            ));
        }
        match (x0, y0, x1, y1) {
            (None, None, None, None) => Ok(Self::plain(Element::segment_template())),
            (Some(a), Some(b), Some(c), Some(d)) => {
                if (a.is_instance_of::<PyInt>() || a.is_instance_of::<PyFloat>() || a.is_instance_of::<PyQuantity>())
                    && !a.is_instance_of::<PyBool>()
                {
                    Element::segment_xy(
                        coordinate(a)?,
                        coordinate(b)?,
                        coordinate(c)?,
                        coordinate(d)?,
                    )
                    .map(Self::plain)
                    .map_err(native_error)
                } else {
                    Element::segments(
                        extract_f64_vec(a, "x0")?,
                        extract_f64_vec(b, "y0")?,
                        extract_f64_vec(c, "x1")?,
                        extract_f64_vec(d, "y1")?,
                    )
                    .map(Self::plain)
                    .map_err(native_error)
                }
            }
            _ => Err(PyValueError::new_err(
                "Element.segment requires all of x0, y0, x1, y1, or none for a layer-bound template",
            )),
        }
    }

    #[staticmethod]
    fn path(path: &PyPath2D) -> Self {
        Self::plain(Element::path(path.native.clone()))
    }

    #[staticmethod]
    #[pyo3(signature = (center=None, radius=None, start=None, *, stop=None, sweep=None, angle_unit="degree"))]
    fn arc(
        center: Option<&Bound<'_, PyAny>>,
        #[pyo3(from_py_with = numeric_argument)] radius: Option<f64>,
        #[pyo3(from_py_with = numeric_argument)] start: Option<f64>,
        #[pyo3(from_py_with = numeric_argument)] stop: Option<f64>,
        #[pyo3(from_py_with = numeric_argument)] sweep: Option<f64>,
        angle_unit: &str,
    ) -> PyResult<Self> {
        if center.is_none()
            && radius.is_none()
            && start.is_none()
            && stop.is_none()
            && sweep.is_none()
        {
            return Ok(Self::plain(Element::arc()));
        }
        let c = center.ok_or_else(|| PyValueError::new_err("Element.arc requires center"))?;
        let r = radius.ok_or_else(|| PyValueError::new_err("Element.arc requires radius"))?;
        let s = start.ok_or_else(|| PyValueError::new_err("Element.arc requires start"))?;
        let end = extract_arc_end(stop, sweep)?;
        let unit = AngleUnit::parse_str(angle_unit).map_err(native_error)?;
        let path =
            Path2D::arc(extract_pair(c, "center")?, r, s, end, unit).map_err(native_error)?;
        Ok(Self::plain(Element::path(path)))
    }

    #[staticmethod]
    #[allow(
        clippy::too_many_arguments,
        reason = "complete 27cb CurveShape and endpoint keywords"
    )]
    #[pyo3(signature = (start=None, end=None, *, curvature=0.5, angle=90.0, control_point_count=5, square=false, inflect=false, space="projected", shape=None, x0=None, y0=None, x1=None, y1=None))]
    fn curve(
        start: Option<&Bound<'_, PyAny>>,
        end: Option<&Bound<'_, PyAny>>,
        #[pyo3(from_py_with = numeric_argument)] curvature: f64,
        #[pyo3(from_py_with = numeric_argument)] angle: f64,
        control_point_count: usize,
        square: bool,
        inflect: bool,
        space: &str,
        shape: Option<&PyCurveShape>,
        x0: Option<&Bound<'_, PyAny>>,
        y0: Option<&Bound<'_, PyAny>>,
        x1: Option<&Bound<'_, PyAny>>,
        y1: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let curve_shape = match shape {
            Some(s) => s.native,
            None => CurveShape::new(curvature, angle, control_point_count)
                .map_err(native_error)?
                .square(square)
                .inflect(inflect)
                .space(parse_line_space(space)?),
        };
        if let (Some(s), Some(e)) = (start, end) {
            return Element::curve(coordinate_pair(s)?, coordinate_pair(e)?, curve_shape)
                .map(Self::plain)
                .map_err(native_error);
        }
        if start.is_some() || end.is_some() {
            return Err(PyValueError::new_err(
                "Element.curve requires both start and end",
            ));
        }
        match (x0, y0, x1, y1) {
            (None, None, None, None) => Ok(Self::plain(Element::curve_template(curve_shape))),
            (Some(a), Some(b), Some(c), Some(d)) => Element::curves(
                extract_f64_vec(a, "x0")?,
                extract_f64_vec(b, "y0")?,
                extract_f64_vec(c, "x1")?,
                extract_f64_vec(d, "y1")?,
                curve_shape,
            )
            .map(Self::plain)
            .map_err(native_error),
            _ => Err(PyValueError::new_err(
                "Element.curve requires all of x0, y0, x1, y1, or none for a layer-bound template",
            )),
        }
    }

    #[staticmethod]
    #[expect(
        clippy::too_many_arguments,
        reason = "complete connector endpoints, curvature, arrow, stroke and authored name"
    )]
    #[pyo3(signature = (start, end, *, shrink_start_px=0.0, shrink_end_px=0.0, curve=None, arrow=None, stroke=None, name=None))]
    fn connector(
        start: &PyPlacePoint,
        end: &PyPlacePoint,
        #[pyo3(from_py_with = numeric_argument)] shrink_start_px: f64,
        #[pyo3(from_py_with = numeric_argument)] shrink_end_px: f64,
        curve: Option<&PyCurveShape>,
        arrow: Option<&PyArrowStyle>,
        stroke: Option<&Bound<'_, PyAny>>,
        name: Option<String>,
    ) -> PyResult<Self> {
        let mut link = Element::connector(start.native.clone(), end.native.clone())
            .and_then(|link| link.shrink_px(shrink_start_px, shrink_end_px))
            .map_err(native_error)?;
        if let Some(curve) = curve {
            link = link.with_curve(curve.native).map_err(native_error)?;
        }
        if let Some(arrow) = arrow {
            link = link.arrow(arrow.native);
        }
        if let Some(stroke) = stroke {
            link = link.stroke(extract_stroke_override(stroke)?);
        }
        if let Some(name) = name {
            link = link.name(name).map_err(native_error)?;
        }
        Ok(Self::plain(link))
    }

    #[staticmethod]
    fn rect(
        x: &Bound<'_, PyAny>,
        y: &Bound<'_, PyAny>,
        width: &Bound<'_, PyAny>,
        height: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        Element::rect(
            coordinate(x)?,
            coordinate(y)?,
            coordinate(width)?,
            coordinate(height)?,
        )
        .map(Self::plain)
        .map_err(native_error)
    }

    #[staticmethod]
    fn polygon(geometry: &Bound<'_, PyAny>) -> PyResult<Self> {
        if let Ok(g) = extract_geometry(geometry) {
            return Ok(Self::plain(Element::polygon(g)));
        }
        let poly = Polygon::new(extract_points(geometry, "polygon")?).map_err(native_error)?;
        Ok(Self::plain(Element::polygon(poly)))
    }

    #[staticmethod]
    #[pyo3(signature = (*, x=None, lower=None, upper=None, line_color=None, fill=None))]
    fn ribbon(
        py: Python<'_>,
        x: Option<&Bound<'_, PyAny>>,
        lower: Option<&Bound<'_, PyAny>>,
        upper: Option<&Bound<'_, PyAny>>,
        line_color: Option<&Bound<'_, PyAny>>,
        fill: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let element = if let Some(el) =
            mapping::template(Element::ribbon_template(), [x, lower, upper])?
        {
            el
        } else {
            match (x, lower, upper) {
                (None, None, None) => Self::plain(Element::ribbon_template()),
                (Some(xv), Some(lo), Some(hi)) => Element::ribbon_xy(
                    extract_f64_vec(xv, "x")?,
                    extract_f64_vec(lo, "lower")?,
                    extract_f64_vec(hi, "upper")?,
                )
                .map(Self::plain)
                .map_err(native_error)?,
                _ => return Err(PyValueError::new_err(
                    "Element.ribbon requires x, lower, and upper together, or none for a layer-bound template",
                )),
            }
        };
        with_paint_template_args(py, element, fill, line_color)
    }

    #[staticmethod]
    fn crossbar_template() -> Self {
        Self::plain(Element::crossbar_template())
    }

    #[staticmethod]
    #[allow(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "public Element.crossbar keyword arguments match native options"
    )]
    #[pyo3(signature = (
        *,
        x=None,
        lower=None,
        middle=None,
        upper=None,
        notch_lower=None,
        notch_upper=None,
        body_width=None,
        orientation="vertical",
        notch_width_ratio=0.5,
        notches_enabled=true,
        fill=None,
        line_color=None,
        stroke=None,
        middle_stroke=None,
        middle_color=None,
        middle_width=None,
        position=None,
    ))]
    fn crossbar(
        py: Python<'_>,
        x: Option<&Bound<'_, PyAny>>,
        lower: Option<&Bound<'_, PyAny>>,
        middle: Option<&Bound<'_, PyAny>>,
        upper: Option<&Bound<'_, PyAny>>,
        notch_lower: Option<&Bound<'_, PyAny>>,
        notch_upper: Option<&Bound<'_, PyAny>>,
        body_width: Option<&Bound<'_, PyAny>>,
        orientation: &str,
        #[pyo3(from_py_with = numeric_argument)] notch_width_ratio: f64,
        notches_enabled: bool,
        fill: Option<&Bound<'_, PyAny>>,
        line_color: Option<&Bound<'_, PyAny>>,
        stroke: Option<&Bound<'_, PyAny>>,
        middle_stroke: Option<&Bound<'_, PyAny>>,
        middle_color: Option<&Bound<'_, PyAny>>,
        middle_width: Option<&Bound<'_, PyAny>>,
        position: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        if notch_lower.is_some() != notch_upper.is_some() {
            let missing = if notch_lower.is_none() {
                "notch_lower"
            } else {
                "notch_upper"
            };
            return Err(PyValueError::new_err(format!(
                "crossbar notches require both notch_lower and notch_upper (missing role `{missing}`)"
            )));
        }
        let is_col_selector = |v: &Bound<'_, PyAny>| -> bool {
            v.is_instance_of::<pyo3::types::PyString>()
                || (v.is_instance_of::<pyo3::types::PyInt>()
                    && !v.is_instance_of::<pyo3::types::PyBool>())
        };
        let mut pending_cols: Option<CrossbarColumnSpecs> = None;
        let mut element = if let Some(el) = mapping::template_crossbar(
            Element::crossbar_template(),
            [x, lower, middle, upper, notch_lower, notch_upper],
        )? {
            el
        } else {
            match (x, lower, middle, upper) {
                (None, None, None, None) => Self::plain(Element::crossbar_template()),
                (Some(xv), Some(lo), Some(mid), Some(hi)) => {
                    if is_col_selector(xv)
                        || is_col_selector(lo)
                        || is_col_selector(mid)
                        || is_col_selector(hi)
                        || notch_lower.is_some_and(is_col_selector)
                        || notch_upper.is_some_and(is_col_selector)
                    {
                        pending_cols = Some(CrossbarColumnSpecs {
                            x: Some(xv.clone().unbind()),
                            lower: Some(lo.clone().unbind()),
                            middle: Some(mid.clone().unbind()),
                            upper: Some(hi.clone().unbind()),
                            notch_lower: notch_lower.map(|v| v.clone().unbind()),
                            notch_upper: notch_upper.map(|v| v.clone().unbind()),
                            body_width: body_width
                                .filter(|v| is_col_selector(v))
                                .map(|v| v.clone().unbind()),
                        });
                        Self::plain(Element::crossbar_template())
                    } else {
                        let x_vals = bind_layer_axis(None, None, xv, "x")?;
                        let lo_vals = bind_layer_numeric(None, None, lo, "lower")?;
                        let mid_vals = bind_layer_numeric(None, None, mid, "middle")?;
                        let hi_vals = bind_layer_numeric(None, None, hi, "upper")?;
                        let mut el = Element::crossbar(x_vals, lo_vals, mid_vals, hi_vals)
                            .map_err(native_error)?;
                        if let (Some(nlo), Some(nhi)) = (notch_lower, notch_upper) {
                            let nlo_vals = bind_layer_numeric(None, None, nlo, "notch_lower")?;
                            let nhi_vals = bind_layer_numeric(None, None, nhi, "notch_upper")?;
                            el = el.notches(nlo_vals, nhi_vals).map_err(native_error)?;
                        }
                        Self::plain(el)
                    }
                }
                _ => {
                    return Err(PyValueError::new_err(
                        "Element.crossbar requires x, lower, middle, and upper together, or none for a layer-bound template",
                    ));
                }
            }
        };
        let orient = lichtung_plot::coordinates::Orientation::from_name(orientation)
            .ok_or_else(|| {
                PyValueError::new_err(format!(
                    "unknown crossbar orientation {orientation:?}; expected 'vertical' or 'horizontal'"
                ))
            })?;
        let mut native = element.native.take().expect("fresh crossbar element");
        native = native
            .orientation(orient)
            .and_then(|e| e.notch_width_ratio(notch_width_ratio))
            .and_then(|e| e.notches_enabled(notches_enabled))
            .map_err(native_error)?;
        if let Some(bw) = body_width {
            if !is_col_selector(bw) {
                let mw = extract_crossbar_body_width(bw)?;
                native = native.body_width(mw).map_err(native_error)?;
            }
        }
        if let Some(st) = stroke {
            native = native.stroke(extract_stroke_override(st)?);
        }
        if let Some(ms) = middle_stroke {
            native = native
                .middle_stroke(extract_stroke_override(ms)?)
                .map_err(native_error)?;
        } else if middle_color.is_some() || middle_width.is_some() {
            let color = match middle_color {
                Some(c) => extract_color(c)?,
                None => lichtung_plot::Color::rgb(0, 0, 0),
            };
            let width = match middle_width {
                Some(w) => numeric_argument(w)?,
                None => 2.0,
            };
            let st = lichtung_plot::style::Stroke::new(color, width).map_err(native_error)?;
            native = native.middle_stroke(st).map_err(native_error)?;
        }
        if let Some(pos) = position {
            let pos_ref = pos.extract::<PyRef<'_, crate::values::moves::PyPosition>>()?;
            native = native.position(pos_ref.0.clone()).map_err(native_error)?;
        }
        element.native = Some(native);
        element.crossbar_columns = pending_cols;
        with_paint_template_args(py, element, fill, line_color)
    }

    #[staticmethod]
    fn text(text: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self::plain(Element::text(extract_text(text)?)))
    }

    /// Place a Text on a Path2D, a live ElementRef or the owning Layer's "layer_xy".
    /// Set bend=True to curve outlines continuously instead of rotating rigid units.
    #[staticmethod]
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "independent native path label keyword options"
    )]
    #[pyo3(signature = (path, text, *, align="start", at=None, part=0, continue_parts=false,
        line_parts=None, visible_only=false, reverse=false, normal_offset=0.0,
        upright=false, bend=false, repeat_groups=false, gap=None, transform=None))]
    fn pathtext(
        path: &Bound<'_, PyAny>,
        text: &Bound<'_, PyAny>,
        align: &str,
        at: Option<&Bound<'_, PyAny>>,
        #[pyo3(from_py_with = numeric_argument)] part: usize,
        continue_parts: bool,
        line_parts: Option<&Bound<'_, PyAny>>,
        visible_only: bool,
        reverse: bool,
        #[pyo3(from_py_with = numeric_argument)] normal_offset: f64,
        upright: bool,
        bend: bool,
        repeat_groups: bool,
        gap: Option<&Bound<'_, PyAny>>,
        transform: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut label = Element::pathtext(path_text::carrier(path)?, extract_text(text)?)
            .align(path_text::align(align)?)
            .part(part)
            .continue_parts(continue_parts)
            .visible_only(visible_only)
            .reverse(reverse)
            .upright(upright)
            .bend(bend)
            .repeat_groups(repeat_groups)
            .normal_offset(normal_offset)
            .map_err(native_error)?;
        if let Some(parts) = line_parts {
            let parts = parts
                .try_iter()?
                .map(|item| numeric_argument::<usize>(&item?))
                .collect::<PyResult<Vec<_>>>()?;
            label = label.line_parts(parts).map_err(native_error)?;
        }
        if let Some(value) = at {
            label = label.at(path_text::station(value)?).map_err(native_error)?;
        }
        if let Some(value) = gap {
            label = label.gap(numeric_argument(value)?).map_err(native_error)?;
        }
        if let Some(value) = transform {
            label = label.transform(extract_transform(value)?);
        }
        Ok(Self::plain(label.into()))
    }

    fn get_path_text(&self, py: Python<'_>) -> PyResult<Option<path_text::PyPathText>> {
        let native = self.ensure_live_native(py)?;
        Ok(path_text::PyPathText::from_element(native))
    }

    #[staticmethod]
    #[pyo3(signature = (source, *, width=None, height=None, rendering="auto"))]
    fn image(
        source: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = numeric_argument)] width: Option<f64>,
        #[pyo3(from_py_with = numeric_argument)] height: Option<f64>,
        rendering: &str,
    ) -> PyResult<Self> {
        if let Ok(asset) = source.extract::<PyRef<'_, PyImageAsset>>() {
            let mut el = Element::image_asset(asset.native.clone());
            if let Some(w) = width {
                el = el.width(w).map_err(native_error)?;
            }
            if let Some(h) = height {
                el = el.height(h).map_err(native_error)?;
            }
            let r = match rendering {
                "auto" => core::composition::ImageRendering::Auto,
                "crisp_edges" => core::composition::ImageRendering::CrispEdges,
                other => {
                    return Err(PyValueError::new_err(format!(
                        "image rendering must be 'auto' or 'crisp_edges'; got {other:?}"
                    )));
                }
            };
            el = el.image_rendering(r).map_err(native_error)?;
            return Ok(Self::plain(el));
        }
        if let Ok(pd) = source.extract::<PyRef<'_, PyPixelData>>() {
            if width.is_some() || height.is_some() {
                return Err(PyValueError::new_err(
                    "PixelData uses extent= rather than fixed width=/height=",
                ));
            }
            let py = source.py();
            callbacks::ensure_live(py, &pd.roots)?;
            let roots = callbacks::clone_roots(py, &pd.roots)?;
            return Ok(Self::from_parts(Element::image(pd.native.clone()), roots));
        }
        Err(PyTypeError::new_err(
            "Element.image source must be ImageAsset or PixelData",
        ))
    }

    #[staticmethod]
    fn frozen(fragment: &super::object_model::PyDrawnElement) -> Self {
        Self::plain(Element::frozen(fragment.native.clone()))
    }

    #[staticmethod]
    fn group(py: Python<'_>, children: &Bound<'_, PyAny>) -> PyResult<Self> {
        let mut native_children = Vec::new();
        let mut roots = Vec::new();
        for item in children.try_iter()? {
            let child = item?.extract::<PyRef<'_, Self>>()?;
            let (native, child_roots) = child.snapshot(py)?;
            native_children.push(native);
            roots.extend(child_roots);
        }
        Ok(Self::from_parts(Element::group(native_children), roots))
    }

    #[staticmethod]
    #[pyo3(signature = (x, y, symbol, *, source_rows=None))]
    fn markers(
        py: Python<'_>,
        x: &Bound<'_, PyAny>,
        y: &Bound<'_, PyAny>,
        symbol: &Self,
        source_rows: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let (sym_native, sym_roots) = symbol.snapshot(py)?;
        let xv = bind_layer_axis(None, None, x, "markers x")?;
        let yv = bind_layer_axis(None, None, y, "markers y")?;
        let mut el = Element::markers(xv, yv, sym_native).map_err(native_error)?;
        if let Some(sr) = source_rows {
            el = el
                .marker_source_rows(bind_layer_source_rows(
                    None,
                    None,
                    sr,
                    "marker source_rows",
                )?)
                .map_err(native_error)?;
        }
        Ok(Self::from_parts(el, sym_roots))
    }

    #[staticmethod]
    #[pyo3(signature = (*, per="row", build))]
    fn custom(py: Python<'_>, per: &str, build: &Bound<'_, PyAny>) -> PyResult<Self> {
        let scope = CustomElementScope::parse_str(per).map_err(native_error)?;
        let (cb, roots) = callbacks::custom_element_function(py, build)?;
        Ok(Self::from_parts(Element::custom(scope, cb), roots))
    }

    // ---- Immutable modifiers ----

    fn connection(&self, py: Python<'_>, connection: &Bound<'_, PyAny>) -> PyResult<Self> {
        let template = super::connection::extract(connection)?;
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.connection(template).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn get_connection(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let (native, _) = self.snapshot(py)?;
        native
            .get_connection()
            .map(|template| super::connection::to_object(py, template))
            .transpose()
    }

    fn layout(&self, py: Python<'_>, layout: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, _old_layout_root) = self.snapshot_owned(py)?;
        let (updated, layout_root) = callbacks::attach_component_layout(py, native, layout)?;
        Ok(Self::from_parts_with_layout(updated, roots, layout_root))
    }

    fn name(&self, py: Python<'_>, name: String) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.name(name).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn visible(&self, py: Python<'_>, visible: bool) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.visible(visible),
            roots,
            layout_root,
        ))
    }

    fn transform(&self, py: Python<'_>, transform: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.transform(extract_transform(transform)?),
            roots,
            layout_root,
        ))
    }

    #[pyo3(signature = (point, *, transform=None))]
    fn at(
        &self,
        py: Python<'_>,
        point: &Bound<'_, PyAny>,
        transform: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let pt = coordinate_pair(point)?;
        let tf = match transform {
            Some(t) => extract_transform(t)?,
            None => native
                .get_transform()
                .cloned()
                .unwrap_or_else(Transform2D::data),
        };
        Ok(Self::from_parts_with_layout(
            native.at(pt, tf).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn anchor(&self, py: Python<'_>, anchor: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.anchor(parse_anchor(anchor)?),
            roots,
            layout_root,
        ))
    }

    fn offset(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] dx: f64,
        #[pyo3(from_py_with = numeric_argument)] dy: f64,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.offset(dx, dy).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn clip(&self, py: Python<'_>, clip: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.clip(extract_clip(clip)?),
            roots,
            layout_root,
        ))
    }

    #[pyo3(signature = (*, opacity=1.0, blend="normal"))]
    fn composite(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] opacity: f64,
        blend: &str,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let mode = BlendMode::parse_str(blend).map_err(native_error)?;
        Ok(Self::from_parts_with_layout(
            native.composite(opacity, mode).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn opacity(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] opacity: f64,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.opacity(opacity).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn blend(&self, py: Python<'_>, blend: &str) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.blend(BlendMode::parse_str(blend).map_err(native_error)?),
            roots,
            layout_root,
        ))
    }

    fn isolation(&self, py: Python<'_>, isolation: &str) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.isolation(Isolation::parse_str(isolation).map_err(native_error)?),
            roots,
            layout_root,
        ))
    }

    fn path_effects(&self, py: Python<'_>, effects: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let mut list = Vec::new();
        for item in effects.try_iter()? {
            let eff = item?.extract::<PyRef<'_, PyPathEffect>>()?;
            list.push(eff.native.clone());
        }
        Ok(Self::from_parts_with_layout(
            native.path_effects(list),
            roots,
            layout_root,
        ))
    }

    fn fill(&self, py: Python<'_>, fill: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, mut roots, layout_root) = self.snapshot_owned(py)?;
        if let Ok(expression) = fill.extract::<PyRef<'_, mapping::PyMappingExpression>>() {
            roots.extend(callbacks::clone_live_roots(py, &expression.roots)?);
            let updated = native.fill(expression.native.clone());
            let (selected, _) =
                callbacks::ElementCallbacks::index(py, &roots)?.select(py, &updated)?;
            Ok(Self::from_parts_with_layout(updated, selected, layout_root))
        } else {
            Ok(Self::from_parts_with_layout(
                native.fill(extract_fill_override(fill)?),
                roots,
                layout_root,
            ))
        }
    }

    fn line_color(&self, py: Python<'_>, color: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, mut roots, layout_root) = self.snapshot_owned(py)?;
        if let Ok(expression) = color.extract::<PyRef<'_, mapping::PyMappingExpression>>() {
            roots.extend(callbacks::clone_live_roots(py, &expression.roots)?);
            let updated = native.line_color(expression.native.clone());
            let (selected, _) =
                callbacks::ElementCallbacks::index(py, &roots)?.select(py, &updated)?;
            Ok(Self::from_parts_with_layout(updated, selected, layout_root))
        } else {
            Ok(Self::from_parts_with_layout(
                native.line_color(super::color_scales::extract_color_any(color)?),
                roots,
                layout_root,
            ))
        }
    }

    fn fill_color(&self, py: Python<'_>, color: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, mut roots, layout_root) = self.snapshot_owned(py)?;
        if let Ok(expression) = color.extract::<PyRef<'_, mapping::PyMappingExpression>>() {
            roots.extend(callbacks::clone_live_roots(py, &expression.roots)?);
            let updated = native.fill_color(expression.native.clone());
            let (selected, _) =
                callbacks::ElementCallbacks::index(py, &roots)?.select(py, &updated)?;
            Ok(Self::from_parts_with_layout(updated, selected, layout_root))
        } else {
            Ok(Self::from_parts_with_layout(
                native.fill_color(super::color_scales::extract_color_any(color)?),
                roots,
                layout_root,
            ))
        }
    }

    fn point_color(&self, py: Python<'_>, color: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, mut roots, layout_root) = self.snapshot_owned(py)?;
        if let Ok(expression) = color.extract::<PyRef<'_, mapping::PyMappingExpression>>() {
            roots.extend(callbacks::clone_live_roots(py, &expression.roots)?);
            let updated = native.point_color(expression.native.clone());
            let (selected, _) =
                callbacks::ElementCallbacks::index(py, &roots)?.select(py, &updated)?;
            Ok(Self::from_parts_with_layout(updated, selected, layout_root))
        } else {
            Ok(Self::from_parts_with_layout(
                native.point_color(super::color_scales::extract_color_any(color)?),
                roots,
                layout_root,
            ))
        }
    }

    fn fill_rule(&self, py: Python<'_>, rule: &str) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.fill_rule(FillRule::parse_str(rule).map_err(native_error)?),
            roots,
            layout_root,
        ))
    }

    fn stroke(&self, py: Python<'_>, stroke: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.stroke(extract_stroke_override(stroke)?),
            roots,
            layout_root,
        ))
    }

    fn point_shape(&self, py: Python<'_>, shape: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.point_shape(extract_point_shape(shape)?),
            roots,
            layout_root,
        ))
    }

    #[pyo3(signature=(expression,/,*,scale))]
    fn point_size(
        &self,
        py: Python<'_>,
        expression: &mapping::PyMappingExpression,
        scale: &crate::values::numeric::coords::PySizeScale,
    ) -> PyResult<Self> {
        let (native, mut roots, layout_root) = self.snapshot_owned(py)?;
        roots.extend(callbacks::clone_live_roots(py, &expression.roots)?);
        let native = native.point_size(expression.native.clone(), scale.native.clone());
        let (selected, _) = callbacks::ElementCallbacks::index(py, &roots)?.select(py, &native)?;
        Ok(Self::from_parts_with_layout(native, selected, layout_root))
    }

    fn point_radius(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] radius: f64,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.point_radius(radius).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn point_outline(&self, py: Python<'_>, stroke: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.point_outline(extract_stroke_override(stroke)?),
            roots,
            layout_root,
        ))
    }

    fn arrow(&self, py: Python<'_>, arrow: &PyArrowStyle) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.arrow(arrow.native),
            roots,
            layout_root,
        ))
    }

    fn bracket_text(&self, py: Python<'_>, text: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let text = extract_text(text)?;
        Ok(Self::from_parts_with_layout(
            native.bracket_text(text).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn bracket_shape(&self, py: Python<'_>, shape: &str) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let shape = parse_bracket_shape(shape)?;
        Ok(Self::from_parts_with_layout(
            native.bracket_shape(shape).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn bracket_side(&self, py: Python<'_>, side: &str) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let side = parse_bracket_side(side)?;
        Ok(Self::from_parts_with_layout(
            native.bracket_side(side).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn bracket_depth_px(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] depth: f64,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.bracket_depth_px(depth).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn bracket_offset_px(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] offset: f64,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.bracket_offset_px(offset).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn notches(
        &self,
        py: Python<'_>,
        lower: &Bound<'_, PyAny>,
        upper: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let lo = bind_layer_numeric(None, None, lower, "notch_lower")?;
        let hi = bind_layer_numeric(None, None, upper, "notch_upper")?;
        let mut out = Self::from_parts_with_layout(
            native.notches(lo, hi).map_err(native_error)?,
            roots,
            layout_root,
        );
        out.crossbar_columns = self.crossbar_columns(py);
        Ok(out)
    }

    fn body_width(&self, py: Python<'_>, width: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let mw = extract_crossbar_body_width(width)?;
        let mut out = Self::from_parts_with_layout(
            native.body_width(mw).map_err(native_error)?,
            roots,
            layout_root,
        );
        out.crossbar_columns = self.crossbar_columns(py);
        Ok(out)
    }

    fn orientation(&self, py: Python<'_>, orientation: &str) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let orient = lichtung_plot::coordinates::Orientation::from_name(orientation)
            .ok_or_else(|| {
                PyValueError::new_err(format!(
                    "unknown crossbar orientation {orientation:?}; expected 'vertical' or 'horizontal'"
                ))
            })?;
        let mut out = Self::from_parts_with_layout(
            native.orientation(orient).map_err(native_error)?,
            roots,
            layout_root,
        );
        out.crossbar_columns = self.crossbar_columns(py);
        Ok(out)
    }

    fn notch_width_ratio(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] ratio: f64,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let mut out = Self::from_parts_with_layout(
            native.notch_width_ratio(ratio).map_err(native_error)?,
            roots,
            layout_root,
        );
        out.crossbar_columns = self.crossbar_columns(py);
        Ok(out)
    }

    fn notches_enabled(&self, py: Python<'_>, enabled: bool) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let mut out = Self::from_parts_with_layout(
            native.notches_enabled(enabled).map_err(native_error)?,
            roots,
            layout_root,
        );
        out.crossbar_columns = self.crossbar_columns(py);
        Ok(out)
    }

    fn middle_stroke(&self, py: Python<'_>, stroke: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let st = extract_stroke_override(stroke)?;
        let mut out = Self::from_parts_with_layout(
            native.middle_stroke(st).map_err(native_error)?,
            roots,
            layout_root,
        );
        out.crossbar_columns = self.crossbar_columns(py);
        Ok(out)
    }

    fn position(&self, py: Python<'_>, position: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let pos_ref = position.extract::<PyRef<'_, crate::values::moves::PyPosition>>()?;
        let mut out = Self::from_parts_with_layout(
            native.position(pos_ref.0.clone()).map_err(native_error)?,
            roots,
            layout_root,
        );
        out.crossbar_columns = self.crossbar_columns(py);
        Ok(out)
    }

    fn viewport(&self, py: Python<'_>, rect: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let r = if let Ok(pr) = rect.extract::<PyRef<'_, PyRect>>() {
            pr.native
        } else {
            let (l, t, w, h): (f64, f64, f64, f64) = rect.extract()?;
            Rect::new(l, t, w, h).map_err(native_error)?
        };
        Ok(Self::from_parts_with_layout(
            native.viewport(r),
            roots,
            layout_root,
        ))
    }

    fn range_effect(&self, py: Python<'_>, effect: &str) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let eff = match effect {
            "exclude" => GuideRangeEffect::Exclude,
            "include" => GuideRangeEffect::Include,
            other => {
                return Err(PyValueError::new_err(format!(
                    "range_effect must be 'exclude' or 'include'; got {other:?}"
                )));
            }
        };
        Ok(Self::from_parts_with_layout(
            native.range_effect(eff),
            roots,
            layout_root,
        ))
    }

    fn width(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] width: f64,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.width(width).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    fn height(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] height: f64,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        Ok(Self::from_parts_with_layout(
            native.height(height).map_err(native_error)?,
            roots,
            layout_root,
        ))
    }

    #[getter]
    fn local_ink_bounds(&self, py: Python<'_>) -> PyResult<PyInkExtent> {
        let (native, _) = self.snapshot(py)?;
        Ok(PyInkExtent {
            native: native.local_ink_bounds().map_err(native_error)?,
        })
    }

    #[getter(get_name)]
    fn get_name(&self, py: Python<'_>) -> PyResult<Option<String>> {
        let (native, _) = self.snapshot(py)?;
        Ok(native.get_name().map(str::to_owned))
    }

    #[getter]
    fn has_custom_callback(&self, py: Python<'_>) -> PyResult<bool> {
        let (native, _) = self.snapshot(py)?;
        Ok(native.has_custom_callback())
    }

    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let (native, _) = self.snapshot(py)?;
        super::object_model::role_enum_object(py, native.role())
    }

    fn get_elements<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        let native = self.native.as_ref().ok_or_else(cleared_element)?;
        Self::selected_children(py, native.get_elements(), &self.roots)
    }

    fn get_symbol(&self, py: Python<'_>) -> PyResult<Option<Self>> {
        let native = self.native.as_ref().ok_or_else(cleared_element)?;
        let Some(symbol) = native.get_symbol() else {
            return Ok(None);
        };
        let index = callbacks::ElementCallbacks::index(py, &self.roots)?;
        Self::selected(py, symbol.clone(), &index).map(Some)
    }

    fn get_path(&self, py: Python<'_>) -> PyResult<Option<PyPath2D>> {
        let (native, _) = self.snapshot(py)?;
        Ok(native.get_path().cloned().map(|native| PyPath2D { native }))
    }

    fn get_connector(&self, py: Python<'_>) -> PyResult<Option<PyConnectorSpec>> {
        let native = self.ensure_live_native(py)?;
        Ok(PyConnectorSpec::from_element(native))
    }

    fn with_path(&self, py: Python<'_>, path: &PyPath2D) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let updated = native
            .with_path(path.native.clone())
            .map_err(native_error)?;
        Ok(Self::from_parts_with_layout(updated, roots, layout_root))
    }

    #[pyo3(signature = (start, end))]
    fn with_endpoints(
        &self,
        py: Python<'_>,
        start: &PyPlacePoint,
        end: &PyPlacePoint,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let updated = native
            .with_endpoints(start.native.clone(), end.native.clone())
            .map_err(native_error)?;
        Ok(Self::from_parts_with_layout(updated, roots, layout_root))
    }

    fn with_curve(&self, py: Python<'_>, curve: &PyCurveShape) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let updated = native.with_curve(curve.native).map_err(native_error)?;
        Ok(Self::from_parts_with_layout(updated, roots, layout_root))
    }

    fn shrink_px(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = numeric_argument)] start: f64,
        #[pyo3(from_py_with = numeric_argument)] end: f64,
    ) -> PyResult<Self> {
        let (native, roots, layout_root) = self.snapshot_owned(py)?;
        let updated = native.shrink_px(start, end).map_err(native_error)?;
        Ok(Self::from_parts_with_layout(updated, roots, layout_root))
    }

    fn properties(&self, py: Python<'_>) -> PyResult<super::object_model::PyElementProperties> {
        let props = self.ensure_live_native(py)?.properties();
        let kept = callbacks::ElementCallbacks::properties(py, &props, || Ok(&self.roots))?;
        Ok(super::object_model::PyElementProperties::from_parts(
            props, kept,
        ))
    }

    #[pyo3(signature=(*, role=None))]
    fn data_roles<'py>(
        &self,
        py: Python<'py>,
        role: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let (native, _) = self.snapshot(py)?;
        super::data::access::roles_tuple(py, native.data_roles(), role)
    }

    fn values(
        &self,
        py: Python<'_>,
        value: &Bound<'_, PyAny>,
    ) -> PyResult<super::data::access::PyDataValue> {
        let (native, _) = self.snapshot(py)?;
        let sel = super::data::access::selector(value)?;
        Ok(super::data::access::PyDataValue {
            native: native.values(sel).map_err(native_error)?,
        })
    }

    fn numeric(
        &self,
        py: Python<'_>,
        value: &Bound<'_, PyAny>,
    ) -> PyResult<super::data::PyNumericValues> {
        let (native, _) = self.snapshot(py)?;
        let sel = super::data::access::selector(value)?;
        Ok(super::data::PyNumericValues {
            native: native.numeric(sel).map_err(native_error)?,
        })
    }

    fn category(
        &self,
        py: Python<'_>,
        value: &Bound<'_, PyAny>,
    ) -> PyResult<super::data::PyCategoryValues> {
        let (native, _) = self.snapshot(py)?;
        let sel = super::data::access::selector(value)?;
        Ok(super::data::PyCategoryValues {
            native: native.category(sel).map_err(native_error)?,
        })
    }

    fn boolean(
        &self,
        py: Python<'_>,
        value: &Bound<'_, PyAny>,
    ) -> PyResult<super::data::PyBooleanValues> {
        let (native, _) = self.snapshot(py)?;
        let sel = super::data::access::selector(value)?;
        Ok(super::data::PyBooleanValues {
            native: native.boolean(sel).map_err(native_error)?,
        })
    }

    fn axis(
        &self,
        py: Python<'_>,
        value: &Bound<'_, PyAny>,
    ) -> PyResult<super::data::access::PyAxisValues> {
        let (native, _) = self.snapshot(py)?;
        let sel = super::data::access::selector(value)?;
        Ok(super::data::access::PyAxisValues {
            native: native.axis(sel).map_err(native_error)?,
        })
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        if let Some(layout_root) = &self.layout_root {
            visit.call(layout_root)?;
        }
        if let Some(cols) = &self.crossbar_columns {
            cols.traverse(&visit)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = if let Ok(mut inner) = slf.try_borrow_mut() {
            Some((
                inner.native.take(),
                std::mem::take(&mut inner.roots),
                inner.layout_root.take(),
                inner.crossbar_columns.take(),
            ))
        } else {
            None
        };
        drop(dropped);
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let _ = (ELEMENTS, STYLE, COORDS);
    module.add_class::<PyPath2D>()?;
    module.add_class::<path_text::PyPathFraction>()?;
    module.add_class::<path_text::PyPathText>()?;
    module.add_class::<PyPolygon>()?;
    module.add_class::<PyMultiPolygon>()?;
    module.add_class::<PyGeometry2D>()?;
    module.add_class::<PyKeyedEllipses>()?;
    module.add_class::<PyKeyedPolygons>()?;
    module.add_class::<PyCurveShape>()?;
    module.add_class::<PyAffine2D>()?;
    module.add_class::<PyTransform2D>()?;
    module.add_class::<PyDataClip>()?;
    module.add_class::<PyLinePattern>()?;
    module.add_class::<PyPointShape>()?;
    module.add_class::<PyColorStop>()?;
    module.add_class::<PyPaint>()?;
    module.add_class::<PyStroke>()?;
    module.add_class::<PyPathEffect>()?;
    module.add_class::<PyArrowStyle>()?;
    module.add_class::<PyConnectorSpec>()?;
    module.add_class::<PyPixelData>()?;
    module.add_class::<PyCustomElementContext>()?;
    module.add_class::<PyPointLabels>()?;
    module.add_class::<PyBracketSpec>()?;
    mapping::register(module)?;
    module.add_class::<PyElement>()
}
