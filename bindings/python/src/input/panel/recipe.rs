//! Resolve the recipe's effective table paths against column metadata first.
//! Only the final vectors enter the draw, never the table or a file reader.
use std::collections::HashSet;

use lichtung_plot::{
    data::{BindingSelector as Selector, PanelDraw, PanelInputs, PanelRole, RawKey},
    recipe::{BindingRequirement, BindingSource, BindingValueType as Type},
};
use pyo3::{exceptions::PyTypeError, prelude::*};

use super::super::columns;
use super::{
    binding::{Selected, Source},
    category_from_selection, id_from_selection, Booleans, InputRoots, Role, Scalar,
};

pub(super) struct Column {
    pub(super) selected: Selected,
    pub(super) kind: Type,
    pub(super) temporal: bool,
    pub(super) role: String,
}

// Carry both the original locator and its position through each ordered
// subset. A final `index = -1` into `keys = ["a", "b"]` still binds "b"
// by key on the outer table, independent of that table's physical order.
fn locate(source: &Source<'_>, req: &BindingRequirement) -> PyResult<Vec<Selected>> {
    let mut subset: Option<Vec<(usize, Selector)>> = None;
    let error = |message: String| crate::data_error(format!("{}: {message}", req.role()));
    for selector in req.selectors() {
        let width = subset.as_ref().map_or(source.shape().1, Vec::len);
        let original = |index: usize, selector| {
            subset
                .as_ref()
                .map_or_else(|| (index, selector), |fields| fields[index].clone())
        };
        let position = |i: isize| {
            let index = if i < 0 {
                width.checked_sub(i.unsigned_abs())
            } else {
                usize::try_from(i).ok()
            }
            .filter(|&index| index < width)
            .ok_or_else(|| error(format!("column {i} outside width {width}")))?;
            Ok::<_, PyErr>(original(index, Selector::Index(i)))
        };
        let key = |query: &RawKey| {
            let mut found = None;
            for i in 0..width {
                let index = subset.as_ref().map_or(i, |indices| indices[i].0);
                let exact = match source {
                    Source::Pandas(table) => {
                        crate::values::data::capture_key(&table.keys[index])? == *query
                    }
                    Source::Polars { names, .. }
                    | Source::External(crate::input::external::Table { names, .. }) => {
                        matches!(query, RawKey::String(key) if key == &names[index])
                    }
                    Source::Numpy { .. } => false,
                };
                if exact && found.replace(i).is_some() {
                    return Err(error(format!("ambiguous source key {query:?}")));
                }
            }
            let index = found.ok_or_else(|| error(format!("no exact source key {query:?}")))?;
            Ok::<_, PyErr>(original(index, Selector::Key(query.clone())))
        };
        let fields = match selector {
            Selector::Whole => continue,
            Selector::Key(query) => {
                let (index, original) = key(query)?;
                return Ok(vec![Selected::column(index, original)]);
            }
            Selector::Index(i) => {
                let (index, original) = position(*i)?;
                return Ok(vec![Selected::column(index, original)]);
            }
            Selector::Slice(slice) => slice
                .positions(width)
                .map_err(crate::native_error)?
                .into_iter()
                .map(|i| original(i, Selector::Index(i.cast_signed())))
                .collect(),
            Selector::Keys(keys) => keys.iter().map(key).collect::<PyResult<Vec<_>>>()?,
            Selector::Indices(indices) => indices
                .iter()
                .copied()
                .map(position)
                .collect::<PyResult<Vec<_>>>()?,
            _ => return Err(error(format!("unsupported selection {selector:?}"))),
        };
        let indices = fields.iter().map(|(i, _)| *i).collect::<Vec<_>>();
        crate::input::selectors::nonempty_unique(&indices).map_err(|e| error(e.to_string()))?;
        subset = Some(fields);
    }
    if req.value_type() == Type::NumericVariables {
        if let Some(fields) = subset {
            return Ok(fields
                .into_iter()
                .map(|(i, selector)| Selected::column(i, selector))
                .collect());
        }
    }
    Err(error(
        "expected an explicit vector or Matrix collection".into(),
    ))
}

#[derive(Clone, Copy)]
enum Slot {
    Parent(usize),
    Attached(usize),
}

// Selections have already run on the outer table. Keep the binding paths,
// but address the attached vectors from the end, after any parent fields.
fn compact(
    draw: &PanelDraw,
    width: usize,
    slots: &[(&BindingRequirement, Vec<Slot>)],
) -> lichtung_plot::Result<PanelDraw> {
    let mut recipe = draw.get_recipe().expect("panel recipe").clone();
    let mut cleared = HashSet::new();
    for (req, columns) in slots {
        for ((parent, child), selector) in req
            .binding_path()
            .zip(req.binding_path().skip(1))
            .zip(req.selectors())
        {
            if !matches!(selector, Selector::Whole) && cleared.insert(child) {
                recipe.set_binding_source(child, BindingSource::binding(parent))?;
            }
        }
        let position = |&slot: &Slot| {
            match slot {
                Slot::Parent(index) => isize::try_from(index),
                Slot::Attached(index) => isize::try_from(width - index).map(|offset| -offset),
            }
            .map_err(|_| {
                lichtung_plot::Error::Data(
                    format!("{}: panel column index overflow", req.role()).into(),
                )
            })
        };
        let selector = if columns.is_empty() {
            Selector::Whole
        } else if req.value_type() == Type::NumericVariables {
            Selector::Indices(
                columns
                    .iter()
                    .map(position)
                    .collect::<lichtung_plot::Result<_>>()?,
            )
        } else {
            Selector::Index(position(&columns[0])?)
        };
        recipe.set_selector(req.role(), selector)?;
    }
    let mut projected = PanelDraw::recipe(&recipe);
    for (name, role) in draw.recipe_bindings() {
        projected = projected.bind(name, *role)?;
    }
    Ok(projected)
}

// Preserve a frozen role when the recipe requests its exact
// selection. Do not read that vector again from a mutable table.
pub(super) fn existing(
    parent: Option<&PanelInputs>,
    roots: &InputRoots,
    selector: &Selector,
    kind: Type,
    role: &str,
) -> PyResult<Option<usize>> {
    let (Some(parent), Some(table)) = (parent, &roots.source_ref) else {
        return Ok(None);
    };
    captured(parent, Some(table), selector, kind, role)
}

fn captured(
    parent: &PanelInputs,
    table: Option<&super::DataSourceRef>,
    selector: &Selector,
    kind: Type,
    role: &str,
) -> PyResult<Option<usize>> {
    let mut found = None;
    for (index, (info, ty)) in parent.field_sources().enumerate() {
        if ty == kind
            && info.selector() == Some(selector)
            && table.is_none_or(|table| info.reference().same_source(table))
        {
            if found.is_some_and(|(_, prior)| prior != info.reference()) {
                return Err(crate::data_error(format!(
                    "{role}: ambiguous captures for {selector:?}"
                )));
            }
            found = Some((index, info.reference()));
        }
    }
    Ok(found.map(|(index, _)| index))
}

fn chained(req: &BindingRequirement) -> bool {
    req.selectors()
        .filter(|s| !matches!(s, Selector::Whole))
        .nth(1)
        .is_some()
}

fn select_collection(source: &Source<'_>, req: &BindingRequirement) -> PyResult<Selected> {
    let selector = req.selector();
    if matches!(selector, Selector::NumericOnly) {
        return source.discover();
    }
    let fields = locate(source, req)?;
    // The positions address this capture only. The outer binding references
    // retain the preceding selections, relative to their own column axes.
    let selector = req
        .selectors()
        .filter(|s| !matches!(s, Selector::Whole))
        .last()
        .expect("explicit collection")
        .clone();
    Ok(Selected::collection(
        fields.iter().map(|f| f.indices[0]).collect(),
        selector,
    ))
}

pub(super) struct Plan<'a> {
    pub(super) draw: PanelDraw,
    pub(super) columns: Vec<Column>,
    pub(super) collections: Vec<(&'a BindingRequirement, Selected)>,
}

// Only a frozen direct field has no source selector chain to replay. Its
// actual native key can satisfy one explicit keyed DATA selection for a
// structured role that a table column cannot reproduce; any ambiguity between
// distinct direct captures remains an error.
fn direct_key(
    parent: Option<&PanelInputs>,
    query: &RawKey,
    kind: Type,
    role: &str,
) -> PyResult<Option<usize>> {
    let Some(parent) = parent else {
        return Ok(None);
    };
    let mut found = None;
    for ((index, (info, ty)), key) in parent.field_sources().enumerate().zip(parent.field_keys()) {
        if ty != kind || info.selector().is_some() || key != *query {
            continue;
        }
        if found.is_some_and(|(_, prior)| prior != info.reference()) {
            return Err(crate::data_error(format!(
                "{role}: ambiguous direct captures for {query:?}"
            )));
        }
        found = Some((index, info.reference()));
    }
    Ok(found.map(|(index, _)| index))
}

pub(super) fn plan<'a>(
    source: &Source<'_>,
    draw: &'a PanelDraw,
    parent: Option<&PanelInputs>,
    roots: &InputRoots,
) -> PyResult<Plan<'a>> {
    let mut collections = Vec::new();
    let requirements = draw
        .acquisition_requirements()
        .map_err(crate::native_error)?;
    let mut columns: Vec<Column> = Vec::new();
    let mut slots = Vec::new();
    for (role, req) in requirements {
        if role != PanelRole::Data {
            // Actual positional roles are resolved by the native parent.
            continue;
        }
        if matches!(req.selector(), Selector::NumericOnly)
            || req.is_cell_input()
            || req.collection_region().is_some()
        {
            collections.push((req, select_collection(source, req)?));
            slots.push((req, Vec::new()));
            continue;
        }
        let temporal = req.temporal_type().is_some();
        let kind = match req.value_type() {
            Type::NumericVariables => Type::Numeric,
            Type::Frequency => Type::RecordId,
            Type::Key if !temporal => Type::Category,
            kind => kind,
        };
        let existing = |selector: &Selector| existing(parent, roots, selector, kind, req.role());
        let direct = if matches!(kind, Type::TextValues | Type::EstimateStatus) {
            let mut selectors = req
                .selectors()
                .filter(|selector| !matches!(selector, Selector::Whole));
            match (selectors.next(), selectors.next()) {
                (Some(Selector::Key(query)), None) => Some(query.clone()),
                _ => None,
            }
        } else {
            None
        };
        if matches!(req.selector(), Selector::Key(_) | Selector::Index(_)) {
            if let Some(index) = existing(req.selector())? {
                slots.push((req, vec![Slot::Parent(index)]));
                continue;
            }
            if let Some(query) = &direct {
                if let Some(index) = direct_key(parent, query, kind, req.role())? {
                    slots.push((req, vec![Slot::Parent(index)]));
                    continue;
                }
            }
        }
        let mut selection = Vec::new();
        for (index, selected) in locate(source, req)?.into_iter().enumerate() {
            if let Some(index) = existing(&selected.selector)? {
                selection.push(Slot::Parent(index));
                continue;
            }
            let slot = columns
                .iter()
                .position(|c| {
                    c.selected.selector == selected.selector
                        && c.kind == kind
                        && c.temporal == temporal
                })
                .unwrap_or_else(|| {
                    let role = if req.value_type() == Type::NumericVariables {
                        format!("{}[{index}]", req.role())
                    } else {
                        req.role().to_owned()
                    };
                    columns.push(Column {
                        selected,
                        kind,
                        temporal,
                        role,
                    });
                    columns.len() - 1
                });
            selection.push(Slot::Attached(slot));
        }
        slots.push((req, selection));
    }
    let projected = compact(draw, columns.len(), &slots).map_err(crate::native_error)?;
    Ok(Plan {
        draw: projected,
        columns,
        collections,
    })
}

// After a Full rebuild there is no live adapter table. An explicit
// collection can still use the parent's declared numeric columns, provided
// their original table, positions and row relation are known.
pub(super) fn restored(
    draw: &mut PanelDraw,
    parent: Option<&PanelInputs>,
) -> PyResult<PanelInputs> {
    let mut inputs = PanelInputs::new();
    restore_into(draw, parent, None, &mut inputs)?;
    Ok(inputs)
}

pub(super) fn restore_into(
    draw: &mut PanelDraw,
    parent: Option<&PanelInputs>,
    region: Option<&str>,
    inputs: &mut PanelInputs,
) -> PyResult<()> {
    let Some(parent) = parent else {
        return Ok(());
    };
    let requirements = draw
        .acquisition_requirements()
        .map_err(crate::native_error)?;
    let mut slots = Vec::new();
    for (role, req) in requirements {
        if role == PanelRole::Data && (req.is_cell_input() || req.collection_region().is_some()) {
            let name = super::collection::scope(region, req)?;
            *inputs = frozen(std::mem::take(inputs), parent, name, req)?;
            slots.push((req, Vec::new()));
        }
    }
    if !slots.is_empty() {
        *draw = compact(draw, 0, &slots).map_err(crate::native_error)?;
    }
    Ok(())
}

fn frozen(
    inputs: PanelInputs,
    parent: &PanelInputs,
    region: Option<&str>,
    req: &BindingRequirement,
) -> PyResult<PanelInputs> {
    let unavailable = || {
        crate::data_error("restored collection requires explicit fields from one captured table")
    };
    let selector = req.selector();
    if chained(req) {
        return Err(unavailable());
    }
    let selectors: Vec<_> = match selector {
        Selector::Keys(keys) => keys.iter().cloned().map(Selector::Key).collect(),
        Selector::Indices(indices) => indices.iter().copied().map(Selector::Index).collect(),
        _ => return Err(unavailable()),
    };
    let columns = selectors
        .iter()
        .map(|selector| {
            let i = captured(parent, None, selector, Type::Numeric, req.role())?
                .ok_or_else(unavailable)?;
            parent.numeric_field(i).map_err(crate::native_error)
        })
        .collect::<PyResult<Vec<_>>>()?;
    let first = columns.first().ok_or_else(unavailable)?.get_source();
    let mut indices = Vec::new();
    for v in &columns {
        let source = v.get_source();
        if source.reference() != first.reference()
            || source.source_shape() != first.source_shape()
            || source.selected_shape() != [v.len()]
        {
            return Err(unavailable());
        }
        let Some([index]) = source.selected_indices() else {
            return Err(unavailable());
        };
        indices.push(*index);
    }
    let keys = columns
        .iter()
        .map(|v| v.get_source().selected_keys()?.first().cloned())
        .collect();
    let origin = lichtung_plot::data::DataSourceInfo::selected(
        first.reference().clone(),
        selector.clone(),
        keys,
        indices,
        first.source_shape().to_vec(),
        vec![columns[0].len(), columns.len()],
    );
    inputs
        .with_collection(region, Some(req), origin, columns)
        .map_err(crate::native_error)
}

pub(super) fn capture(
    source: &Source<'_>,
    py: Python<'_>,
    draw: &mut PanelDraw,
    parent: Option<&PanelInputs>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<PanelInputs> {
    let Plan {
        draw: projected,
        columns,
        collections,
    } = plan(source, draw, parent, roots)?;
    let repeat = super::copies(parent.and_then(PanelInputs::rectangle_source));
    let mut inputs =
        PanelInputs::observations(parent.map_or_else(|| source.shape().0, PanelInputs::len));
    super::collection::capture(&mut inputs, None, collections, source, roots, aliases)?;
    for column in columns {
        let role = column.role.as_str();
        inputs = column
            .capture(py, inputs, source, roots, aliases, repeat)
            .map_err(|err| {
                // Preserve exceptions from reentrant host code, including type
                // errors from custom data providers, with their original frames.
                if err.traceback(py).is_none() && err.is_instance_of::<PyTypeError>(py) {
                    PyTypeError::new_err(format!("{role}: {err}"))
                } else if err.traceback(py).is_none() && err.is_instance_of::<crate::DataError>(py)
                {
                    crate::data_error(format!("{role}: {err}"))
                } else {
                    let _ = err.value(py).setattr("recipe_context", role);
                    err
                }
            })?;
    }
    *draw = projected;
    Ok(inputs)
}

impl Column {
    pub(super) fn capture(
        &self,
        py: Python<'_>,
        inputs: PanelInputs,
        source: &Source<'_>,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
        repeat: Option<usize>,
    ) -> PyResult<PanelInputs> {
        let selected = &self.selected;
        let role = self.role.as_str();
        match self.kind {
            Type::Numeric => {
                let scalar =
                    Scalar::selected(source, selected, Role::Numeric, role, roots, aliases)?;
                let values = scalar.numeric_on_route(
                    "numeric",
                    1,
                    matches!(source, Source::Polars { .. }),
                )?;
                inputs.numeric(role, super::align_field(values, repeat)?)
            }
            Type::Key if self.temporal => {
                let axis = columns::temporal_selected_scoped(
                    py, source, selected, role, 1, false, roots, aliases,
                )?
                .ok_or_else(|| {
                    crate::data_error(format!("{role}: expected an exact temporal column"))
                })?;
                inputs.axis(role, super::align_axis(axis, repeat)?)
            }
            Type::Category | Type::EstimateStatus => inputs.category(
                role,
                super::align_field(
                    category_from_selection(source, selected, py, role, role, roots, aliases)?,
                    repeat,
                )?,
            ),
            Type::TextValues => {
                return Err(crate::data_error(format!(
                    "{role}: native text_values requires a reusable parent projection"
                )))
            }
            Type::Boolean => inputs.boolean(
                role,
                super::align_field(
                    Booleans::selected(source, selected, role, roots, aliases)?.native()?,
                    repeat,
                )?,
            ),
            Type::RecordId => inputs.id(
                role,
                super::align_field(
                    id_from_selection(source, selected, role, role, roots, aliases)?,
                    repeat,
                )?,
            ),
            kind => {
                return Err(crate::data_error(format!(
                    "unsupported panel field {kind:?}"
                )))
            }
        }
        .map_err(crate::native_error)
    }
}
