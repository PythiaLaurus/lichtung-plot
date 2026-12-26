//! Internal mother-table capture bridge for Python panel bindings.

mod collection;
mod composite;
pub(crate) use collection::{PreparedColumns, PreparedTemporal};
mod recipe;
pub(crate) use composite::Composite;

use std::collections::{HashMap, HashSet};

use lichtung_plot::{
    data::{
        AxisValues, CapturedValue, DataSourceInfo, DataSourceRef, EstimateStatus,
        EstimateStatusBinding, ExactInteger, IntegerValues, KeyValues, PanelDraw, PanelInputs,
        RawKey, RawKeyValues, SourceRows, TextValues,
    },
    BooleanValues, CategoryValues, NumericValues,
};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyList, PyTuple};

use super::array::{self, Role, Scratch};
use super::binding::{self, Data, Direct, Source};
use super::channels::Booleans;
use super::columns::Scalar;
use super::{pandas, InputRoots};

pub(crate) struct Captured {
    pub(crate) roots: InputRoots,
    pub(crate) len: usize,
    pub(crate) rows: Vec<CategoryValues>,
    pub(crate) columns: Vec<CategoryValues>,
    pub(crate) inputs: PanelInputs,
}

pub(crate) fn capture(
    data: &Bound<'_, PyAny>,
    rows: &Bound<'_, PyTuple>,
    columns: &Bound<'_, PyTuple>,
    fields: &Bound<'_, PyAny>,
    draw: Option<&mut PanelDraw>,
    composite: &mut Composite,
) -> PyResult<Captured> {
    let source = Source::new(data)?;
    source.verify()?;
    let length = source.shape().0;
    let mut roots = InputRoots::from_source_with_ref(Some(data), Some(DataSourceRef::capture()));
    let mut aliases = Vec::new();
    let row_values = capture_axis(&source, rows, "facet row", length, &mut roots, &mut aliases)?;
    let column_values = capture_axis(
        &source,
        columns,
        "facet column",
        length,
        &mut roots,
        &mut aliases,
    )?;
    let inputs = capture_fields(
        Some(&source),
        fields,
        draw,
        composite,
        None,
        &mut roots,
        &mut aliases,
    )?;
    source.verify()?;
    Ok(Captured {
        roots,
        len: length,
        rows: row_values,
        columns: column_values,
        inputs,
    })
}

pub(crate) fn fields(
    base: &InputRoots,
    fields: &Bound<'_, PyAny>,
    draw: Option<&mut PanelDraw>,
    composite: &mut Composite,
    parent: Option<&PanelInputs>,
) -> PyResult<(InputRoots, PanelInputs)> {
    let py = fields.py();
    // A function without extra fields or a role-only recipe can be
    // attached even after the source table has changed shape or schema.
    let selects_table = draw.as_ref().is_some_and(|draw| {
        draw.recipe_bindings()
            .iter()
            .any(|(_, role)| *role == lichtung_plot::data::PanelRole::Data)
    });
    if fields.cast::<PyTuple>()?.is_empty() && !selects_table {
        return Ok((base.clone_ref(py), PanelInputs::new()));
    }
    let mut staged = base.stage(py)?;
    let source = retained_source(&staged, py)?;
    if let Some(source) = &source {
        source.verify()?;
    }
    let inputs = capture_fields(
        source.as_ref(),
        fields,
        draw,
        composite,
        parent,
        &mut staged,
        &mut Vec::new(),
    )?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok((staged, inputs))
}

fn wide_arg<'py>(value: &Bound<'py, PyAny>) -> PyResult<Option<(String, Bound<'py, PyAny>)>> {
    if super::instance(value, "lichtung_plot.data", "Wide")? {
        Ok(Some((
            value.getattr("_mode")?.extract()?,
            value.getattr("_value")?,
        )))
    } else {
        Ok(None)
    }
}

pub(crate) fn source_rows(
    base: &InputRoots,
    value: &Bound<'_, PyAny>,
    parent: Option<&PanelInputs>,
) -> PyResult<(InputRoots, SourceRows)> {
    let mut staged = base.stage(value.py())?;
    let wide = parent.and_then(PanelInputs::rectangle_source);
    let scope = if wide.is_some() {
        wide_arg(value)?
    } else {
        None
    };
    let value = match &scope {
        Some((mode, cells)) if mode == "cells" => cells,
        Some(_) => {
            return Err(PyTypeError::new_err(
                "use Wide.cells(ids) on a wide panel split",
            ))
        }
        None => value,
    };
    if wide.is_none() {
        reject_direct_1d(value, "source_rows", false)?;
    }
    let ids = binding::capture_rows(&mut staged, value, &mut Vec::new(), |origin| {
        match (
            origin.selected_shape(),
            wide.map(DataSourceInfo::selected_shape),
        ) {
            ([_, _], Some(expected)) if origin.selected_shape() == expected => Ok(()),
            ([_], Some([_, width])) if scope.is_none() && *width != 1 => Err(crate::data_error(
                "provide unique per-cell IDs with Wide.cells(ids)",
            )),
            ([_], _) => Ok(()),
            (shape, Some(expected)) => Err(crate::data_error(format!(
                "source rows require cell shape {expected:?}, got {shape:?}"
            ))),
            _ => Err(PyTypeError::new_err(
                "source_rows requires one variable, not a collection",
            )),
        }
    })?;
    Ok((staged, ids))
}

fn align_field<T: CapturedValue>(column: T, copies: Option<usize>) -> PyResult<T> {
    match copies {
        None => Ok(column),
        Some(n) => column.repeat_rows(n).map_err(crate::native_error),
    }
}

fn align_axis(axis: AxisValues, copies: Option<usize>) -> PyResult<AxisValues> {
    // Repeating the captured vector preserves its selector and source
    // slots. Materializing the axis values alone would lose both.
    match (axis, copies) {
        (AxisValues::Numeric(v), _) => align_field(v, copies).map(AxisValues::Numeric),
        (AxisValues::Category(v), _) => align_field(v, copies).map(AxisValues::Category),
        (axis, Some(n)) => axis
            .repeat_rows(n)
            .map(CapturedValue::row_scoped)
            .map_err(crate::native_error),
        (axis, None) => Ok(axis),
    }
}

fn copies(wide: Option<&DataSourceInfo>) -> Option<usize> {
    wide.and_then(|s| s.selected_shape().get(1).copied())
}

fn retained_source<'py>(roots: &InputRoots, py: Python<'py>) -> PyResult<Option<Source<'py>>> {
    roots
        .source
        .as_ref()
        .map(|source| Source::new(source.bind(py)))
        .transpose()
}

fn capture_axis(
    source: &Source<'_>,
    axis: &Bound<'_, PyTuple>,
    role: &str,
    expected: usize,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Vec<CategoryValues>> {
    let mut values = Vec::with_capacity(axis.len());
    for index in 0..axis.len() {
        let item = axis.get_item(index)?;
        let field_role = format!("{role} field {}", index + 1);
        let fallback = if axis.len() == 1 {
            role.to_owned()
        } else {
            format!("{role} {}", index + 1)
        };
        if item.is_none() {
            return Err(PyTypeError::new_err(format!("{field_role} cannot be None")));
        }
        let category =
            capture_category(Some(source), &item, &field_role, &fallback, roots, aliases)?;
        if category.len() != expected {
            return Err(crate::data_error(format!(
                "{field_role} has {} rows, expected {expected}",
                category.len()
            )));
        }
        values.push(category);
    }
    Ok(values)
}

enum FieldScope<'py> {
    Columns(CategoryValues),
    Vector(Bound<'py, PyAny>, Option<usize>),
}

fn field_scope<'py>(
    selector: Bound<'py, PyAny>,
    wide: Option<&DataSourceInfo>,
    kind: &str,
    role: &str,
) -> PyResult<FieldScope<'py>> {
    use crate::values::data::{
        access::PyAxisValues, PyBooleanValues, PyCategoryValues, PyDateValues, PyDurationValues,
        PyEstimateStatusBinding, PyIntegerValues, PyNumericValues, PyRawKeyValues, PyTextValues,
        PyTimeValues,
    };
    let Some(wide) = wide else {
        return Ok(FieldScope::Vector(selector, None));
    };
    match wide_arg(&selector)? {
        Some((mode, value)) if mode == "cells" => Ok(FieldScope::Vector(value, None)),
        Some((mode, _)) if mode == "columns" && matches!(kind, "category" | "axis") => wide
            .generated_column_values()
            .map(FieldScope::Columns)
            .map_err(crate::native_error),
        Some(_) => Err(PyTypeError::new_err(format!(
            "{role}: Wide.columns supplies a categorical field, or use Wide.cells(values)"
        ))),
        None => {
            let native = selector.is_instance_of::<PyNumericValues>()
                || selector.is_instance_of::<PyCategoryValues>()
                || selector.is_instance_of::<PyRawKeyValues>()
                || selector.is_instance_of::<PyAxisValues>()
                || selector.is_instance_of::<PyDateValues>()
                || selector.is_instance_of::<PyDurationValues>()
                || selector.is_instance_of::<PyTimeValues>()
                || selector.is_instance_of::<PyTextValues>()
                || selector.is_instance_of::<PyEstimateStatusBinding>()
                || selector.is_instance_of::<PyBooleanValues>()
                || selector.is_instance_of::<PyIntegerValues>();
            Ok(FieldScope::Vector(
                selector,
                if native { None } else { copies(Some(wide)) },
            ))
        }
    }
}

fn parse_field<'py>(
    entry: &Bound<'py, PyAny>,
    index: usize,
    seen: &mut HashSet<String>,
) -> PyResult<(String, String, Bound<'py, PyAny>)> {
    let entry = entry.cast::<PyTuple>().map_err(|_| {
        PyTypeError::new_err(format!(
            "panel field {index} must be a (kind, alias, selector) tuple"
        ))
    })?;
    if entry.len() != 3 {
        return Err(PyTypeError::new_err(format!(
            "panel field {index} must have exactly three items (kind, alias, selector)"
        )));
    }
    let kind = entry
        .get_item(0)?
        .extract::<String>()
        .map_err(|_| PyTypeError::new_err(format!("panel field {index} kind must be str")))?;
    let alias = entry
        .get_item(1)?
        .extract::<String>()
        .map_err(|_| PyTypeError::new_err(format!("panel field {index} alias must be str")))?;
    if alias.trim().is_empty() {
        return Err(crate::data_error(format!(
            "panel field {index} alias must be nonempty"
        )));
    }
    if !seen.insert(alias.clone()) {
        return Err(crate::data_error(format!(
            "duplicate panel field alias {alias:?}"
        )));
    }
    let selector = entry.get_item(2)?;
    if selector.is_none() {
        return Err(PyTypeError::new_err(format!(
            "panel field {alias:?} cannot be None"
        )));
    }
    let kind = match kind.as_str() {
        "series" | "collection"
            if selector.is_instance_of::<super::selectors::ColumnsSelector>() =>
        {
            "collection".to_owned()
        }
        "series" | "collection" if rectangle(&selector, false)? => "rectangle".to_owned(),
        "variables" if alias == "variables" && rectangle(&selector, false)? => {
            "rectangle".to_owned()
        }
        "series" if alias == "y" => "axis".to_owned(),
        "series" => "numeric".to_owned(),
        "collection" => {
            return Err(PyTypeError::new_err(
                "expected an ordered column collection or rectangle",
            ))
        }
        _ => kind,
    };
    Ok((kind, alias, selector))
}

#[allow(
    clippy::too_many_lines,
    reason = "captures composite, recipe and direct panel field declarations in one pass"
)]
fn capture_fields(
    source: Option<&Source<'_>>,
    fields: &Bound<'_, PyAny>,
    draw: Option<&mut PanelDraw>,
    composite: &mut Composite,
    parent: Option<&PanelInputs>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<PanelInputs> {
    let entries = fields.cast::<PyTuple>().map_err(|_| {
        PyTypeError::new_err("fields must be a tuple of (kind, alias, selector) entries")
    })?;
    if let Some(draw) = draw {
        if !entries.is_empty() {
            return Err(PyTypeError::new_err(
                "recipe fields come from its binding requirements",
            ));
        }
        // A restored map can only use its declared mother roles and columns.
        // The native bind checks those against the actual requirements.
        return match source {
            Some(source) => recipe::capture(source, fields.py(), draw, parent, roots, aliases),
            None => recipe::restored(draw, parent),
        };
    }
    let wide = parent.and_then(PanelInputs::rectangle_source);
    let mut inputs = parent.map_or_else(
        || source.map_or_else(PanelInputs::new, |s| PanelInputs::observations(s.shape().0)),
        |p| PanelInputs::observations(p.len()),
    );
    let mut seen = HashSet::new();
    for (index, entry) in entries.iter().enumerate() {
        let (kind, alias, selector) = parse_field(&entry, index, &mut seen)?;
        let role = format!("panel field {alias:?}");
        if (composite.active() || collection::is_collection(&kind))
            && composite.capture(
                source,
                &selector,
                &kind,
                &alias,
                &mut inputs,
                parent,
                roots,
                aliases,
            )?
        {
            continue;
        }
        let (selector, repeat) = match field_scope(selector, wide, &kind, &role)? {
            FieldScope::Columns(v) => {
                inputs = inputs
                    .category(alias.as_str(), v)
                    .map_err(crate::native_error)?;
                continue;
            }
            FieldScope::Vector(selector, repeat) => (selector, repeat),
        };
        inputs = match kind.as_str() {
            "baseline" => {
                use lichtung_plot::data::QuantityValues;
                let baseline = super::bar_controls::capture_baseline(
                    &selector, source, roots, aliases,
                )?;
                // Constants stay on the child configuration. Only observation
                // vectors participate in the panel's captured row domain.
                match baseline.get_values() {
                    None | Some(QuantityValues::Scalar(_)) => continue,
                    Some(QuantityValues::Vector(axis)) => {
                        inputs.axis(alias.as_str(), align_axis(axis.clone(), repeat)?)
                    }
                    Some(_) => return Err(PyTypeError::new_err(
                        "panel baseline requires a constant or one observation column",
                    )),
                }
            }
            "axis" => {
                let axis = align_axis(
                    super::columns::axis(source, &selector, &alias, roots, aliases)?,
                    repeat,
                )?;
                inputs.axis(alias.as_str(), axis)
            }
            "numeric" => inputs.numeric(
                alias.as_str(),
                align_field(
                    capture_numeric(source, &selector, &alias, &role, roots, aliases)?,
                    repeat,
                )?,
            ),
            "category" => inputs.category(
                alias.as_str(),
                align_field(
                    capture_category(source, &selector, &role, &alias, roots, aliases)?,
                    repeat,
                )?,
            ),
            "boolean" => inputs.boolean(
                &alias,
                align_field(
                    capture_boolean(source, &selector, &alias, &role, roots, aliases)?,
                    repeat,
                )?,
            ),
            "id" => inputs.id(
                &alias,
                align_field(
                    capture_id(source, &selector, &alias, &role, roots, aliases)?,
                    repeat,
                )?,
            ),
            "text_values" => inputs.text_values(
                alias.as_str(),
                capture_text_values(&selector, &alias, &role, repeat)?,
            ),
            "estimate_status" => inputs.estimate_status(
                alias.as_str(),
                capture_estimate_status(
                    source,
                    &selector,
                    &alias,
                    &role,
                    roots,
                    aliases,
                    repeat,
                    wide.filter(|_| repeat.is_some()),
                )?,
            ),
            _ => {
                return Err(PyTypeError::new_err(format!(
                    "unknown panel field kind {kind:?}; expected numeric, category, axis, boolean, id, text_values, or estimate_status"
                )))
            }
        }
        .map_err(crate::native_error)?;
    }
    Ok(inputs)
}

pub(crate) fn markers_at<K: lichtung_plot::kind::Markers>(
    config: &super::Config<K>,
    roots: &InputRoots,
    rule: &str,
    value: &Bound<'_, PyAny>,
    by_series: bool,
) -> PyResult<super::Prepared<K>> {
    use lichtung_plot::elements::{IntervalSelection, MarkerSelection};
    let mut staged = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    let mut next = config.clone();
    next.native = match rule {
        "clear" => next.native.clear_markers_at(),
        "distance" => next
            .native
            .markers_at(MarkerSelection::Distance(value.extract()?)),
        _ => {
            let mut selection = match rule {
                "selection" => value
                    .extract::<PyRef<'_, crate::values::intervals::PyIntervalSelection>>()?
                    .native
                    .clone(),
                "every" => {
                    let (step, start) = value.extract::<(usize, usize)>()?;
                    IntervalSelection::every(step)
                        .map_err(crate::native_error)?
                        .start(start)
                }
                "slice" => {
                    let (start, end, step) = value.extract::<(usize, usize, usize)>()?;
                    IntervalSelection::slice(start, end, step).map_err(crate::native_error)?
                }
                "indices" => IntervalSelection::indices(value.extract::<Vec<usize>>()?),
                "source_rows" => IntervalSelection::source_rows(value.extract::<Vec<usize>>()?),
                "mask" => {
                    let source = retained_source(&staged, value.py())?;
                    IntervalSelection::mask(capture_boolean(
                        source.as_ref(),
                        value,
                        "marker_mask",
                        "markers_at mask",
                        &mut staged,
                        &mut aliases,
                    )?)
                }
                _ => {
                    return Err(pyo3::exceptions::PyValueError::new_err(
                        "unknown marker selection",
                    ))
                }
            };
            if by_series {
                selection = selection.by_series().map_err(crate::native_error)?;
            }
            next.native.markers_at(selection)
        }
    };
    Ok(super::families::finish(next, staged, aliases))
}

pub(crate) fn interval_selection<K: lichtung_plot::kind::IntervalArms>(
    config: &super::Config<K>,
    roots: &InputRoots,
    rule: &str,
    value: &Bound<'_, PyAny>,
    by_series: bool,
    drawn: bool,
) -> PyResult<super::Prepared<K>> {
    use lichtung_plot::elements::{IntervalDomain, IntervalSelection};
    let mut staged = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    let mut next = config.clone();
    let domain = if drawn {
        IntervalDomain::Drawn
    } else {
        IntervalDomain::Full
    };
    let mut selection = match rule {
        "clear" => {
            next.native = next.native.clear_interval_selection();
            return Ok(super::families::finish(next, staged, aliases));
        }
        "selection" => {
            let selected =
                value.extract::<PyRef<'_, crate::values::intervals::PyIntervalSelection>>()?;
            if let lichtung_plot::elements::IntervalRule::Mask(mask) = selected.native.get_rule() {
                next.native = next
                    .native
                    .interval_selection_mask(mask.clone())
                    .map_err(crate::native_error)?;
            }
            next.native = next.native.interval_selection(selected.native.clone());
            return Ok(super::families::finish(next, staged, aliases));
        }
        "mask" => {
            let source = retained_source(&staged, value.py())?;
            let mask = capture_boolean(
                source.as_ref(),
                value,
                "interval_mask",
                "interval_selection mask",
                &mut staged,
                &mut aliases,
            )?;
            next.native = next
                .native
                .interval_selection_mask(mask)
                .map_err(crate::native_error)?;
            next.native
                .get_interval_selection()
                .expect("assigned mask")
                .clone()
        }
        "every" => {
            let (step, start) = value.extract::<(usize, usize)>()?;
            IntervalSelection::every(step)
                .map_err(crate::native_error)?
                .start(start)
        }
        "slice" => {
            let (start, end, step) = value.extract::<(usize, usize, usize)>()?;
            IntervalSelection::slice(start, end, step).map_err(crate::native_error)?
        }
        "indices" => IntervalSelection::indices(value.extract::<Vec<usize>>()?),
        "source_rows" => IntervalSelection::source_rows(value.extract::<Vec<usize>>()?),
        "cells" => {
            let keys = super::entries(value, "interval_selection cells")?
                .iter()
                .map(crate::values::object_model::extract_group_key)
                .collect::<PyResult<Vec<_>>>()?;
            IntervalSelection::cells(keys)
        }
        "center" | "intersects" => {
            let (lower, upper) = value.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
            let lo = super::numeric_argument(&lower)?;
            let hi = super::numeric_argument(&upper)?;
            if rule == "center" {
                IntervalSelection::center(lo, hi)
            } else {
                IntervalSelection::intersects(lo, hi)
            }
            .map_err(crate::native_error)?
        }
        _ => return Err(PyTypeError::new_err("unknown interval_selection rule")),
    };
    if by_series {
        selection = selection.by_series().map_err(crate::native_error)?;
    }
    next.native = next.native.interval_selection(selection.domain(domain));
    Ok(super::families::finish(next, staged, aliases))
}

#[allow(
    clippy::too_many_arguments,
    reason = "mirrors interval_selection with an explicit coordinate axis selector"
)]
pub(crate) fn interval_selection_on(
    config: &super::Config<lichtung_plot::kind::Errorbar>,
    roots: &InputRoots,
    axis: lichtung_plot::coordinates::AxisRef,
    rule: &str,
    value: &Bound<'_, PyAny>,
    by_series: bool,
    drawn: bool,
) -> PyResult<super::Prepared<lichtung_plot::kind::Errorbar>> {
    use lichtung_plot::elements::{IntervalDomain, IntervalSelection};
    let mut staged = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    let mut next = config.clone();
    let domain = if drawn {
        IntervalDomain::Drawn
    } else {
        IntervalDomain::Full
    };
    let mut selection = match rule {
        "clear" => {
            next.native = next
                .native
                .clear_interval_selection_on(axis)
                .map_err(crate::native_error)?;
            return Ok(super::families::finish(next, staged, aliases));
        }
        "selection" => {
            let selected =
                value.extract::<PyRef<'_, crate::values::intervals::PyIntervalSelection>>()?;
            if let lichtung_plot::elements::IntervalRule::Mask(mask) = selected.native.get_rule() {
                next.native = next
                    .native
                    .interval_selection_mask_on(axis.clone(), mask.clone())
                    .map_err(crate::native_error)?;
            }
            next.native = next
                .native
                .interval_selection_on(axis, selected.native.clone())
                .map_err(crate::native_error)?;
            return Ok(super::families::finish(next, staged, aliases));
        }
        "mask" => {
            let source = retained_source(&staged, value.py())?;
            let mask = capture_boolean(
                source.as_ref(),
                value,
                "interval_mask",
                "interval_selection mask",
                &mut staged,
                &mut aliases,
            )?;
            next.native = next
                .native
                .interval_selection_mask_on(axis.clone(), mask)
                .map_err(crate::native_error)?;
            next.native
                .get_interval_selection_on(axis.clone())
                .map_err(crate::native_error)?
                .expect("assigned mask")
                .clone()
        }
        "every" => {
            let (step, start) = value.extract::<(usize, usize)>()?;
            IntervalSelection::every(step)
                .map_err(crate::native_error)?
                .start(start)
        }
        "slice" => {
            let (start, end, step) = value.extract::<(usize, usize, usize)>()?;
            IntervalSelection::slice(start, end, step).map_err(crate::native_error)?
        }
        "indices" => IntervalSelection::indices(value.extract::<Vec<usize>>()?),
        "source_rows" => IntervalSelection::source_rows(value.extract::<Vec<usize>>()?),
        "cells" => {
            let keys = super::entries(value, "interval_selection cells")?
                .iter()
                .map(crate::values::object_model::extract_group_key)
                .collect::<PyResult<Vec<_>>>()?;
            IntervalSelection::cells(keys)
        }
        "center" | "intersects" => {
            let (lower, upper) = value.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
            let lo = super::numeric_argument(&lower)?;
            let hi = super::numeric_argument(&upper)?;
            if rule == "center" {
                IntervalSelection::center(lo, hi)
            } else {
                IntervalSelection::intersects(lo, hi)
            }
            .map_err(crate::native_error)?
        }
        _ => return Err(PyTypeError::new_err("unknown interval_selection rule")),
    };
    if by_series {
        selection = selection.by_series().map_err(crate::native_error)?;
    }
    next.native = next
        .native
        .interval_selection_on(axis, selection.domain(domain))
        .map_err(crate::native_error)?;
    Ok(super::families::finish(next, staged, aliases))
}

pub(crate) fn distribution_weights<K: lichtung_plot::kind::DistributionSamples>(
    config: &super::Config<K>,
    roots: &InputRoots,
    values: &Bound<'_, PyAny>,
) -> PyResult<super::Prepared<K>> {
    let mut staged = roots.stage(values.py())?;
    let mut aliases = Vec::new();
    let mut next = config.clone();
    next.native = if values.is_none() {
        next.native.clear_weights()
    } else {
        let source = retained_source(&staged, values.py())?;
        let column = capture_numeric(
            source.as_ref(),
            values,
            "weights",
            "weights",
            &mut staged,
            &mut aliases,
        )?;
        next.native.weights(column).map_err(crate::native_error)?
    };
    Ok(super::families::finish(next, staged, aliases))
}

pub(crate) fn sample_weights<K: lichtung_plot::kind::Marker>(
    config: &super::Config<K>,
    roots: &InputRoots,
    values: &Bound<'_, PyAny>,
    kind: &str,
    assign: impl FnOnce(
        lichtung_plot::Plot<K>,
        Option<(
            lichtung_plot::stats::FitWeights,
            lichtung_plot::stats::WeightKind,
        )>,
    ) -> lichtung_plot::Result<lichtung_plot::Plot<K>>,
) -> PyResult<super::Prepared<K>> {
    use lichtung_plot::stats::{FitWeights, WeightKind};
    let mut staged = roots.stage(values.py())?;
    let mut aliases = Vec::new();
    let source = retained_source(&staged, values.py())?;
    let weights = match (kind, values.is_none()) {
        ("case", true) => None,
        ("case", false) => Some((
            FitWeights::Numeric(capture_numeric(
                source.as_ref(),
                values,
                "weights",
                "weights",
                &mut staged,
                &mut aliases,
            )?),
            WeightKind::Case,
        )),
        ("frequency", false) => Some((
            FitWeights::Frequency(capture_id(
                source.as_ref(),
                values,
                "weights",
                "weights",
                &mut staged,
                &mut aliases,
            )?),
            WeightKind::Frequency,
        )),
        ("frequency", true) => {
            return Err(PyTypeError::new_err(
                "frequency weights require an integer column",
            ))
        }
        _ => {
            return Err(PyTypeError::new_err(
                "bar weight kind must be case or frequency",
            ))
        }
    };
    let mut next = config.clone();
    next.native = assign(next.native, weights).map_err(crate::native_error)?;
    Ok(super::families::finish(next, staged, aliases))
}

pub(crate) fn summary_sampling_units(
    config: &super::Config<lichtung_plot::kind::SummaryLine>,
    roots: &InputRoots,
    values: &Bound<'_, PyAny>,
) -> PyResult<super::Prepared<lichtung_plot::kind::SummaryLine>> {
    let mut staged = roots.stage(values.py())?;
    let mut aliases = Vec::new();
    let source = retained_source(&staged, values.py())?;
    let mut next = config.clone();
    if values.is_none() {
        next.native = next.native.clear_sampling_units();
    } else {
        let units = super::channels::capture_sampling_units(
            source.as_ref(),
            values,
            &mut staged,
            &mut aliases,
        )?;
        next.native = next
            .native
            .sampling_units(units)
            .map_err(crate::native_error)?;
    }
    Ok(super::families::finish(next, staged, aliases))
}

fn capture_numeric(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    alias: &str,
    role: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<NumericValues> {
    if value.is_none() {
        return Err(PyTypeError::new_err(format!("{role} cannot be None")));
    }
    reject_direct_1d(value, role, false)?;
    let polars = matches!(source, Some(Source::Polars { .. }));
    let mut scalar = Scalar::prepare(source, value, Role::Numeric, alias, roots, aliases)?;
    if direct_series(value)?
        && scalar
            .field
            .as_deref()
            .is_some_and(|(_, display)| display.is_empty())
    {
        let length = scalar.source.selected_shape().first().copied().unwrap_or(0);
        alias.clone_into(&mut scalar.name);
        scalar.field = None;
        scalar.source = DataSourceInfo::direct(vec![length]);
    }
    scalar.numeric_on_route("numeric", 1, polars)
}

pub(super) fn capture_boolean(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    alias: &str,
    role: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<BooleanValues> {
    if value.is_none() {
        return Err(PyTypeError::new_err(format!("{role} cannot be None")));
    }
    reject_direct_1d(value, role, false)?;
    if let Ok(values) = value.extract::<PyRef<'_, crate::values::data::PyBooleanValues>>() {
        return Ok(values.native.clone());
    }
    if let Some((source, selected)) = selected_field(source, value)? {
        if selected.collection {
            return Err(PyTypeError::new_err(format!(
                "{role} requires one Boolean variable"
            )));
        }
        return Booleans::selected(source, &selected, alias, roots, aliases)?.native();
    }
    let mut values = Booleans::prepare_for(roots, value, true, alias, role, aliases)?;
    if direct_series(value)? {
        values = values.unnamed_when_empty(alias);
    }
    values.native()
}

pub(crate) fn direct_boolean(value: &Bound<'_, PyAny>, role: &str) -> PyResult<BooleanValues> {
    let mut roots = InputRoots::default();
    let mut aliases = Vec::new();
    capture_boolean(None, value, role, role, &mut roots, &mut aliases)
}

fn parse_status_mapping(
    value: &Bound<'_, PyAny>,
    role: &str,
) -> PyResult<Vec<(String, EstimateStatus)>> {
    let mapping = super::channels::status_mapping(value)?;
    let mut seen = HashSet::new();
    for (key, _) in &mapping {
        if !seen.insert(key) {
            return Err(PyTypeError::new_err(format!(
                "{role}: duplicate status mapping key {key:?}"
            )));
        }
    }
    Ok(mapping)
}

fn status_fields<'py>(
    dict: &Bound<'py, PyDict>,
    role: &str,
) -> PyResult<(String, Bound<'py, PyAny>, Option<Bound<'py, PyAny>>)> {
    for key in dict.keys().iter() {
        let key: String = key.extract().map_err(|_| {
            PyTypeError::new_err(format!("{role}: estimate status field names must be str"))
        })?;
        if !matches!(key.as_str(), "kind" | "values" | "mapping") {
            return Err(PyTypeError::new_err(format!(
                "{role}: unknown estimate status field {key:?}"
            )));
        }
    }
    let kind: String = dict
        .get_item("kind")?
        .ok_or_else(|| PyTypeError::new_err(format!("{role}: estimate status kind is required")))?
        .extract()
        .map_err(|_| PyTypeError::new_err(format!("{role}: estimate status kind must be str")))?;
    let values = dict.get_item("values")?.ok_or_else(|| {
        PyTypeError::new_err(format!("{role}: estimate status values are required"))
    })?;
    let mapping = dict.get_item("mapping")?;
    if !matches!(kind.as_str(), "category" | "direct" | "boolean") {
        return Err(PyTypeError::new_err(format!(
            "{role}: unknown estimate status kind {kind:?}"
        )));
    }
    if kind != "category" && mapping.is_some() {
        return Err(PyTypeError::new_err(format!(
            "{role}: mapping is only allowed for category estimate status"
        )));
    }
    Ok((kind, values, mapping))
}

fn is_status_mapping(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    if value.cast::<PyDict>().is_ok() {
        return Ok(true);
    }
    if super::native_sequence(value) {
        let entries = super::entries(value, "status mapping")?;
        for entry in entries {
            let Ok(pair) = entry.cast::<PyTuple>() else {
                return Ok(false);
            };
            if pair.len() != 2 {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    let abc = PyModule::import(value.py(), "collections.abc")?;
    value.is_instance(&abc.getattr("Mapping")?)
}

fn capture_direct_status(value: &Bound<'_, PyAny>, role: &str) -> PyResult<EstimateStatusBinding> {
    if let Ok(binding) = value.extract::<PyRef<'_, crate::values::data::PyEstimateStatusBinding>>()
    {
        if binding.native.get_boolean().is_some() || binding.native.get_categorical().is_some() {
            return Err(PyTypeError::new_err(format!(
                "{role}: expected direct estimate statuses"
            )));
        }
        return Ok(binding.native.clone());
    }
    if super::native_sequence(value) {
        let entries = super::entries(value, "estimate status")?;
        let statuses = entries
            .iter()
            .map(|entry| {
                if entry.is_none() {
                    return Err(PyTypeError::new_err(format!(
                        "{role}: estimate status cannot be null"
                    )));
                }
                super::channels::status(entry)
            })
            .collect::<PyResult<Vec<_>>>()?;
        return Ok(EstimateStatusBinding::new(statuses));
    }
    Err(PyTypeError::new_err(format!(
        "{role}: direct estimate status requires a status sequence or EstimateStatusBinding"
    )))
}

fn capture_text_values(
    value: &Bound<'_, PyAny>,
    alias: &str,
    role: &str,
    repeat: Option<usize>,
) -> PyResult<TextValues> {
    use crate::values::data::PyTextValues;
    if value.is_none() {
        return Err(PyTypeError::new_err(format!("{role} cannot be None")));
    }
    let values = if let Ok(values) = value.extract::<PyRef<'_, PyTextValues>>() {
        values.native.clone()
    } else if super::native_sequence(value) {
        let entries = super::entries(value, role)?;
        super::labels::text_values(alias, &entries, None, None)?
    } else {
        return Err(PyTypeError::new_err(format!(
            "{role} requires native TextValues or a list or tuple of Text, str, or None"
        )));
    };
    align_field(values, repeat)
}

fn estimate_status_scope<'py>(
    selector: Bound<'py, PyAny>,
    wide: Option<&DataSourceInfo>,
    role: &str,
) -> PyResult<(Bound<'py, PyAny>, Option<usize>)> {
    match field_scope(selector, wide, "estimate_status", role)? {
        FieldScope::Vector(selector, repeat) => Ok((selector, repeat)),
        FieldScope::Columns(_) => Err(PyTypeError::new_err(format!(
            "{role}: Wide.columns cannot supply estimate status"
        ))),
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "captures an explicit status declaration with its source relation and wide scope"
)]
fn capture_estimate_status(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    alias: &str,
    role: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
    repeat: Option<usize>,
    wide: Option<&DataSourceInfo>,
) -> PyResult<EstimateStatusBinding> {
    use crate::values::data::PyEstimateStatusBinding;
    let mut repeat = repeat;
    if value.is_none() {
        return Err(PyTypeError::new_err(format!("{role} cannot be None")));
    }
    if let Ok(binding) = value.extract::<PyRef<'_, PyEstimateStatusBinding>>() {
        return align_field(binding.native.clone(), repeat);
    }
    let binding = if let Ok(dict) = value.cast::<PyDict>() {
        let (kind, selector, mapping) = status_fields(dict, role)?;
        let (selector, scoped_repeat) = estimate_status_scope(selector, wide, role)?;
        repeat = scoped_repeat;
        match kind.as_str() {
            "direct" => capture_direct_status(&selector, role)?,
            "boolean" => {
                let values = capture_boolean(source, &selector, alias, role, roots, aliases)?;
                EstimateStatusBinding::boolean(values).map_err(crate::native_error)?
            }
            "category" => {
                let values = capture_category(source, &selector, role, alias, roots, aliases)?;
                let mapping = mapping.ok_or_else(|| {
                    PyTypeError::new_err(format!(
                        "{role}: category estimate status requires mapping"
                    ))
                })?;
                let mapping = parse_status_mapping(&mapping, role)?;
                EstimateStatusBinding::categorical(values, mapping).map_err(crate::native_error)?
            }
            _ => unreachable!("validated estimate status kind"),
        }
    } else if let Ok(values) = value.extract::<PyRef<'_, crate::values::data::PyBooleanValues>>() {
        EstimateStatusBinding::boolean(values.native.clone()).map_err(crate::native_error)?
    } else if super::native_sequence(value) {
        let entries = super::entries(value, role)?;
        if entries.len() == 2 && is_status_mapping(&entries[1])? {
            let (selector, scoped_repeat) = estimate_status_scope(entries[0].clone(), wide, role)?;
            repeat = scoped_repeat;
            let values = capture_category(source, &selector, role, alias, roots, aliases)?;
            let mapping = parse_status_mapping(&entries[1], role)?;
            EstimateStatusBinding::categorical(values, mapping).map_err(crate::native_error)?
        } else {
            let mut bool_like = entries.iter().all(Bound::is_none);
            if !bool_like {
                for entry in &entries {
                    if entry.is_instance_of::<PyBool>() || super::instance(entry, "numpy", "bool_")?
                    {
                        bool_like = true;
                        break;
                    }
                }
            }
            if bool_like {
                let values = capture_boolean(source, value, alias, role, roots, aliases)?;
                EstimateStatusBinding::boolean(values).map_err(crate::native_error)?
            } else {
                capture_direct_status(value, role)?
            }
        }
    } else if value.is_instance_of::<crate::values::data::PyCategoryValues>() {
        return Err(PyTypeError::new_err(format!(
            "{role}: category estimate status requires an explicit mapping"
        )));
    } else {
        let values = capture_boolean(source, value, alias, role, roots, aliases)?;
        EstimateStatusBinding::boolean(values).map_err(crate::native_error)?
    };
    align_field(binding, repeat)
}

fn selected_field<'a, 'py>(
    source: Option<&'a Source<'py>>,
    value: &Bound<'_, PyAny>,
) -> PyResult<Option<(&'a Source<'py>, binding::Selected)>> {
    match source {
        Some(s) => Ok(s.resolve(value)?.map(|selected| (s, selected))),
        None if binding::direct_container(value)? => Ok(None),
        None => Err(PyTypeError::new_err(
            "a column selector requires a retained data source",
        )),
    }
}

pub(in crate::input) fn capture_id(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    alias: &str,
    role: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<IntegerValues> {
    let py = value.py();
    if value.is_none() {
        return Err(PyTypeError::new_err(format!("{role} cannot be None")));
    }
    reject_direct_1d(value, role, false)?;
    if let Ok(values) = value.extract::<PyRef<'_, crate::values::data::PyIntegerValues>>() {
        return Ok(values.native.clone());
    }
    if let Some((source, selected)) = selected_field(source, value)? {
        if selected.collection {
            return Err(PyTypeError::new_err(format!(
                "{role} requires one variable, not a collection"
            )));
        }
        return id_from_selection(source, &selected, alias, role, roots, aliases);
    }
    if super::native_sequence(value) {
        let cells = super::entries(value, role)?;
        return super::integer_cells(cells, alias, role);
    }
    let mut direct = Direct::new(value, Role::Ids, alias, roots, aliases)?;
    if direct.rank != 1 {
        return Err(PyTypeError::new_err(format!(
            "{role} requires a one-dimensional variable"
        )));
    }
    direct.bind_name(py, roots, aliases)?;
    let origin = direct.origin(roots)?;
    let field_name = origin.field(0).map(|(_, name)| name);
    let name = if direct_series(value)? && field_name.as_deref() == Some("") {
        alias.to_owned()
    } else {
        field_name.unwrap_or_else(|| {
            direct
                .names
                .first()
                .cloned()
                .unwrap_or_else(|| alias.to_owned())
        })
    };
    let values = match &direct.data {
        Data::Nd(scratch) => integer_values_from_scratch(&name, scratch, role),
        Data::NdColumns(columns) => {
            if columns.len() != 1 {
                return Err(PyTypeError::new_err(format!(
                    "{role} requires a one-dimensional variable"
                )));
            }
            integer_values_from_scratch(&name, &columns[0], role)
        }
        Data::Polars(columns) => {
            if columns.len() != 1 {
                return Err(PyTypeError::new_err(format!(
                    "{role} requires a one-dimensional variable"
                )));
            }
            let scratch = array::from_polars(&columns[0], Role::Ids)?;
            integer_values_from_scratch(&name, &scratch, role)
        }
    }?;
    let field = origin.field(0);
    values.retain(origin, 1, field).map_err(crate::native_error)
}

fn id_from_selection(
    source: &Source<'_>,
    selected: &binding::Selected,
    alias: &str,
    role: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<IntegerValues> {
    let index = selected.indices[0];
    let scratch = source.numpy_column(index, Role::Ids)?;
    let (names, origin) = source.capture_selection(selected, roots, aliases)?;
    let name = origin.field(0).map_or_else(
        || names.first().cloned().unwrap_or_else(|| alias.to_owned()),
        |(_, name)| name,
    );
    let value = integer_values_from_scratch(&name, &scratch, role)?;
    let field = origin.field(0);
    value.retain(origin, 1, field).map_err(crate::native_error)
}

fn integer_values_from_scratch(
    name: &str,
    scratch: &Scratch,
    role: &str,
) -> PyResult<IntegerValues> {
    if scratch.shape().1 != 1 {
        return Err(PyTypeError::new_err(format!(
            "{role} requires a one-dimensional variable"
        )));
    }
    macro_rules! collect {
        ($values:expr) => {
            $values
                .iter()
                .copied()
                .map(|value| value.map(ExactInteger::from))
                .collect::<Vec<_>>()
        };
    }
    let values: Vec<Option<ExactInteger>> = match scratch {
        Scratch::I8(values) => collect!(values),
        Scratch::I16(values) => collect!(values),
        Scratch::I32(values) => collect!(values),
        Scratch::I64(values) => collect!(values),
        Scratch::I128(values) => collect!(values),
        Scratch::U8(values) => collect!(values),
        Scratch::U16(values) => collect!(values),
        Scratch::U32(values) => collect!(values),
        Scratch::U64(values) => collect!(values),
        Scratch::U128(values) => collect!(values),
        _ => {
            return Err(PyTypeError::new_err(format!(
                "{role} requires exact integer values"
            )));
        }
    };
    IntegerValues::nullable(name, values).map_err(crate::native_error)
}

pub(crate) fn regional_channel(
    base: &InputRoots,
    value: &Bound<'_, PyAny>,
    role: &'static str,
) -> PyResult<(InputRoots, CategoryValues)> {
    let mut roots = base.stage(value.py())?;
    let mut aliases = Vec::new();
    let scalar = Scalar::fresh(&mut roots, value, Role::DiscreteKey, role, &mut aliases)?;
    Ok((roots, scalar.discrete_key(role)?))
}

fn capture_category(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    role: &str,
    fallback: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<CategoryValues> {
    use crate::values::data::{
        access::PyAxisValues, PyBooleanValues, PyCategoryValues, PyIntegerValues, PyNumericValues,
        PyRawKeyValues,
    };
    if value.is_none() {
        return Err(PyTypeError::new_err(format!("{role} cannot be None")));
    }
    reject_direct_1d(value, role, true)?;
    if value.is_instance_of::<PyCategoryValues>()
        || value.is_instance_of::<PyRawKeyValues>()
        || value.is_instance_of::<PyAxisValues>()
        || value.is_instance_of::<PyNumericValues>()
    {
        let scalar = Scalar::prepare(None, value, Role::Category, fallback, roots, aliases)?;
        return scalar.category("category");
    }
    if value.is_instance_of::<PyBooleanValues>() || value.is_instance_of::<PyIntegerValues>() {
        return Err(PyTypeError::new_err(format!(
            "{role} requires category values"
        )));
    }
    if let Some((source, selected)) = selected_field(source, value)? {
        return category_from_selection(
            source,
            &selected,
            value.py(),
            role,
            fallback,
            roots,
            aliases,
        );
    }
    category_from_direct(value.py(), value, role, fallback, roots, aliases)
}

fn category_from_selection(
    source: &Source<'_>,
    selected: &binding::Selected,
    py: Python<'_>,
    role: &str,
    fallback: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<CategoryValues> {
    if selected.collection {
        return Err(PyTypeError::new_err(format!(
            "{role} requires one variable, not a collection"
        )));
    }
    let index = selected.indices[0];
    let cells = if let Source::Pandas(table) = source {
        table.raw_key_column(index)?
    } else {
        let scratch = source.numpy_column(index, Role::Category)?;
        array::raw_key_cells(py, &scratch)?
    };
    let (names, origin) = source.capture_selection(selected, roots, aliases)?;
    let field = origin.field(0);
    let name = field.as_ref().map_or_else(
        || {
            names
                .first()
                .cloned()
                .unwrap_or_else(|| fallback.to_owned())
        },
        |(_, name)| name.clone(),
    );
    category_from_cells(py, &cells, name, origin, field)
}

fn category_from_direct(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
    role: &str,
    fallback: &str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<CategoryValues> {
    if super::instance(value, "pandas", "Series")? {
        let cells = pandas::series_keys(value)?;
        let name_obj = value.getattr("name")?;
        if name_obj.is_none() {
            let origin = DataSourceInfo::direct(vec![cells.len()]);
            return category_from_cells(py, &cells, fallback.to_owned(), origin, None);
        }
        name_obj.hash()?;
        let token = binding::registered_key(
            &name_obj,
            roots,
            aliases,
            |known| pandas::same_captured_key(known, &name_obj, pandas::KeyMatch::Identity),
            || Ok(()),
        )?;
        let (key, display) = roots
            .field_keys
            .get(&token)
            .expect("registered direct Series name")
            .as_ref()
            .clone();
        if display.is_empty() {
            let origin = DataSourceInfo::direct(vec![cells.len()]);
            return category_from_cells(py, &cells, fallback.to_owned(), origin, None);
        }
        let origin = DataSourceInfo::direct_fields(vec![cells.len()], Some(vec![key]))
            .with_selected_names(vec![display.clone()])
            .map_err(crate::native_error)?;
        let field = origin.field(0);
        return category_from_cells(py, &cells, display, origin, field);
    }
    if super::instance(value, "polars", "Series")? {
        let column = super::polars::import_series(value, role)?;
        let scratch = array::from_polars(&column, Role::Category)?;
        let cells = array::raw_key_cells(py, &scratch)?;
        let label = column.name().to_string();
        if label.is_empty() {
            let origin = DataSourceInfo::direct(vec![cells.len()]);
            return category_from_cells(py, &cells, fallback.to_owned(), origin, None);
        }
        let key = RawKey::from(label.as_str());
        let origin = DataSourceInfo::direct_fields(vec![cells.len()], Some(vec![key]))
            .with_selected_names(vec![label.clone()])
            .map_err(crate::native_error)?;
        let field = origin.field(0);
        return category_from_cells(py, &cells, label, origin, field);
    }
    if super::native_sequence(value) {
        let cells = super::entries(value, role)?;
        let origin = DataSourceInfo::direct(vec![cells.len()]);
        return category_from_cells(py, &cells, fallback.to_owned(), origin, None);
    }
    if super::instance(value, "numpy", "ndarray")? {
        let (scratch, rank) = array::numpy(value)?;
        if rank != 1 {
            return Err(PyTypeError::new_err(format!(
                "{role} requires a one-dimensional variable"
            )));
        }
        let cells = array::raw_key_cells(py, &scratch)?;
        let origin = DataSourceInfo::direct(vec![cells.len()]);
        return category_from_cells(py, &cells, fallback.to_owned(), origin, None);
    }
    let scalar = Scalar::prepare(None, value, Role::Category, fallback, roots, aliases)?;
    scalar.category("category")
}

fn category_from_cells(
    py: Python<'_>,
    cells: &[Bound<'_, PyAny>],
    name: String,
    origin: DataSourceInfo,
    field: Option<(RawKey, String)>,
) -> PyResult<CategoryValues> {
    let mut keys = Vec::with_capacity(cells.len());
    for cell in cells {
        if cell.is_none() {
            keys.push(None);
        } else {
            keys.push(Some(crate::values::data::capture_key(cell)?));
        }
    }
    let effective_name = field.as_ref().map_or(name, |(_, display)| display.clone());
    if keys
        .iter()
        .all(|key| matches!(key, None | Some(RawKey::String(_))))
    {
        let strings = keys.into_iter().map(|key| match key {
            None => None,
            Some(RawKey::String(value)) => Some(value),
            Some(_) => unreachable!("string keys only"),
        });
        let mut values =
            CategoryValues::nullable(effective_name, strings).map_err(crate::native_error)?;
        values = values.with_source(origin).map_err(crate::native_error)?;
        if let Some((key, display)) = field {
            values = values.with_field_key(key, display);
        }
        return Ok(values);
    }
    let raw = RawKeyValues::nullable(effective_name.clone(), keys.clone())
        .map_err(crate::native_error)?
        .with_source(origin.clone())
        .map_err(crate::native_error)?;
    let mut levels: HashMap<RawKey, String> = HashMap::new();
    let mut used = HashSet::new();
    let mut projected = Vec::with_capacity(keys.len());
    for (slot, key) in keys.iter().enumerate() {
        let Some(key) = key else {
            projected.push(None);
            continue;
        };
        if let Some(level) = levels.get(key) {
            projected.push(Some(level.clone()));
            continue;
        }
        let display = crate::values::data::key_display(py, &raw, slot, key)?;
        let level = if used.contains(&display) {
            let mut suffix = slot + 1;
            loop {
                let candidate = format!("{display} #{suffix}");
                if !used.contains(&candidate) {
                    break candidate;
                }
                suffix += 1;
            }
        } else {
            display
        };
        used.insert(level.clone());
        levels.insert(key.clone(), level.clone());
        projected.push(Some(level));
    }
    let mut values = CategoryValues::nullable(effective_name, projected)
        .map_err(crate::native_error)?
        .with_source(origin)
        .map_err(crate::native_error)?
        .with_key_values(KeyValues::Raw(raw))
        .map_err(crate::native_error)?;
    if let Some((key, display)) = field {
        values = values.with_field_key(key, display);
    }
    Ok(values)
}

fn direct_series(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(super::instance(value, "pandas", "Series")? || super::instance(value, "polars", "Series")?)
}

fn reject_direct_1d(value: &Bound<'_, PyAny>, role: &str, category: bool) -> PyResult<()> {
    if rectangle(value, category)? {
        return Err(PyTypeError::new_err(format!(
            "{role} requires a one-dimensional variable"
        )));
    }
    Ok(())
}

fn rectangle(value: &Bound<'_, PyAny>, category: bool) -> PyResult<bool> {
    if super::instance(value, "pandas", "DataFrame")?
        || super::instance(value, "polars", "DataFrame")?
    {
        return Ok(true);
    }
    if super::instance(value, "numpy", "ndarray")? {
        return Ok(array::shape(value)?.2 != 1);
    }
    if super::native_sequence(value) && value.len()? != 0 {
        let first = value.get_item(0)?;
        return Ok(
            super::native_sequence(&first) && (!category || first.is_instance_of::<PyList>())
        );
    }
    Ok(false)
}
