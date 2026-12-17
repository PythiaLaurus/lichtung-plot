//! Resolve the recipe's effective table paths against column metadata first.
//! Only the final vectors enter the draw, never the table or a file reader.
use lichtung_plot::{
    data::{BindingSelector as Selector, PanelDraw, PanelInputs, PanelRole, RawKey},
    recipe::{BindingRequirement, BindingSource, BindingValueType as Type, Recipe},
};
use pyo3::{exceptions::PyTypeError, prelude::*};

use super::{
    binding::{Selected, Source},
    category_from_selection, id_from_selection, Booleans, InputRoots, Role, Scalar,
};

struct Column<'a> {
    selected: Selected,
    kind: Type,
    role: &'a str,
}

// Carry both the original locator and its position through each ordered
// subset. A final `index = -1` into `keys = ["a", "b"]` still binds "b"
// by key on the outer table, independent of that table's physical order.
fn locate(source: &Source<'_>, req: &BindingRequirement) -> PyResult<Selected> {
    let mut subset: Option<Vec<(usize, Selector)>> = None;
    let error = |message: String| crate::data_error(format!("{}: {message}", req.role()));
    for selector in req.selectors() {
        let width = subset.as_ref().map_or(source.shape().1, Vec::len);
        let position = |i: isize| {
            let index = if i < 0 {
                width.checked_sub(i.unsigned_abs())
            } else {
                usize::try_from(i).ok()
            }
            .filter(|&index| index < width)
            .ok_or_else(|| error(format!("column {i} outside width {width}")))?;
            Ok::<_, PyErr>(subset.as_ref().map_or_else(
                || (index, Selector::Index(i)),
                |indices| indices[index].clone(),
            ))
        };
        let key = |query: &RawKey| {
            let mut found = None;
            for i in 0..width {
                let index = subset.as_ref().map_or(i, |indices| indices[i].0);
                let exact = match source {
                    Source::Pandas(table) => {
                        crate::values::data::capture_key(&table.keys[index])? == *query
                    }
                    Source::Polars { names, .. } => {
                        matches!(query, RawKey::String(key) if key == &names[index])
                    }
                    Source::Numpy { .. } => false,
                };
                if exact && found.replace(index).is_some() {
                    return Err(error(format!("ambiguous source key {query:?}")));
                }
            }
            let index = found.ok_or_else(|| error(format!("no exact source key {query:?}")))?;
            Ok::<_, PyErr>((index, Selector::Key(query.clone())))
        };
        let fields = match selector {
            Selector::Whole => continue,
            Selector::Key(query) => {
                let (index, original) = key(query)?;
                return Ok(Selected::column(index, original));
            }
            Selector::Index(i) => {
                let (index, original) = position(*i)?;
                return Ok(Selected::column(index, original));
            }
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
    Err(error("expected an explicit vector".into()))
}

// A sparse projection can change positional addresses. Keep the logical
// binding edges, and express those selections relative to the captured
// vectors. Different interpretations of one column also need distinct slots.
fn compact(
    draw: &PanelDraw,
    columns: &[Column<'_>],
    slots: &[(&BindingRequirement, usize)],
) -> lichtung_plot::Result<PanelDraw> {
    let mut updated: Option<Recipe> = None;
    for &(req, slot) in slots {
        let column = &columns[slot];
        let split = columns
            .iter()
            .enumerate()
            .any(|(i, c)| i != slot && c.selected.indices == column.selected.indices);
        if !split && matches!(req.selector(), Selector::Key(_)) {
            continue;
        }
        let recipe =
            updated.get_or_insert_with(|| draw.get_recipe().expect("panel recipe").clone());
        for ((parent, child), selector) in req
            .binding_path()
            .zip(req.binding_path().skip(1))
            .zip(req.selectors())
        {
            if !matches!(selector, Selector::Whole) {
                recipe.set_binding_source(child, BindingSource::binding(parent))?;
            }
        }
        let selector =
            match &column.selected.selector {
                Selector::Key(key) if !split => Selector::Key(key.clone()),
                _ => Selector::Index(isize::try_from(slot).map_err(|_| {
                    lichtung_plot::Error::Data("panel column index overflow".into())
                })?),
            };
        recipe.set_selector(req.role(), selector)?;
    }
    let Some(recipe) = updated else {
        return Ok(draw.clone());
    };
    let mut projected = PanelDraw::recipe(&recipe);
    for (name, role) in draw.recipe_bindings() {
        projected = projected.bind(name, *role)?;
    }
    Ok(projected)
}

pub(super) fn capture(
    source: &Source<'_>,
    py: Python<'_>,
    draw: &mut PanelDraw,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<PanelInputs> {
    let requirements = draw.recipe_requirements().map_err(crate::native_error)?;
    let mut columns: Vec<Column<'_>> = Vec::new();
    let mut slots = Vec::new();
    for (role, req) in requirements {
        if role != PanelRole::Data {
            return Err(crate::data_error(format!(
                "{} (binding {:?}): missing panel role {role:?}; facet_map supplies DATA",
                req.role(),
                req.binding_path().next().expect("recipe binding")
            )));
        }
        let selected = locate(source, req)?;
        let kind = match req.value_type() {
            Type::EstimateStatus | Type::Key => Type::Category,
            kind => kind,
        };
        let slot = columns
            .iter()
            .position(|c| c.selected.indices == selected.indices && c.kind == kind)
            .unwrap_or_else(|| {
                columns.push(Column {
                    selected,
                    kind,
                    role: req.role(),
                });
                columns.len() - 1
            });
        slots.push((req, slot));
    }
    let projected = compact(draw, &columns, &slots).map_err(crate::native_error)?;
    let mut inputs = PanelInputs::observations(source.shape().0);
    for column in columns {
        let role = column.role;
        inputs = column
            .capture(py, inputs, source, roots, aliases)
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

impl Column<'_> {
    fn capture(
        self,
        py: Python<'_>,
        inputs: PanelInputs,
        source: &Source<'_>,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<PanelInputs> {
        let selected = &self.selected;
        let role = self.role;
        match self.kind {
            Type::Numeric => {
                let scalar =
                    Scalar::selected(source, selected, Role::Numeric, role, roots, aliases)?;
                inputs.numeric(
                    role,
                    scalar.numeric_on_route(
                        "numeric",
                        1,
                        matches!(source, Source::Polars { .. }),
                    )?,
                )
            }
            Type::Category => inputs.category(
                role,
                category_from_selection(source, selected, py, role, role, roots, aliases)?,
            ),
            Type::Boolean => inputs.boolean(
                role,
                Booleans::selected(source, selected, role, roots, aliases)?.native()?,
            ),
            Type::RecordId => inputs.id(
                role,
                id_from_selection(source, selected, role, role, roots, aliases)?,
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
