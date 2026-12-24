//! Recover the two ordered selection rules independently of occupied cells.

use toml_edit::{InlineTable, Value};

use super::{group_record, BindingSelector, Capture, DataSourceInfo, Snapshot, SnapshotValues};
use crate::{
    data::{NamedNumericValues, VariableValues},
    Result,
};

// A detached variable needs one field, not the parent's collection rule.
// Prove the original column on every row before narrowing the capture evidence.
pub(super) fn detached_column(
    values: &crate::NumericValues,
    slots: &[usize],
) -> Option<DataSourceInfo> {
    let source = values.get_source();
    let ([rows, width], [original_rows, columns]) =
        (source.selected_shape(), source.source_shape())
    else {
        return None;
    };
    let projection = values.vector_source();
    if rows != original_rows || projection.panel()?.slots.as_ref() != slots {
        return None;
    }
    let column = values.source_slot(0)?.checked_rem(*width)?;
    let position = *source.selected_indices()?.get(column)?;
    let key = match source.selected_keys() {
        Some(keys) => Some(keys.get(column)?),
        None => None,
    };
    if position >= *columns
        || values.field_key()? != key.unwrap_or(&position.into())
        || slots.iter().enumerate().any(|(i, &row)| {
            let slot = projection.slot(i);
            slot / width != row || slot % width != column
        })
    {
        return None;
    }
    let selector = match source.selector()? {
        BindingSelector::Keys(keys) => BindingSelector::Key(keys.get(column)?.clone()),
        BindingSelector::Indices(indices) => BindingSelector::Index(*indices.get(column)?),
        BindingSelector::Slice(_)
        | BindingSelector::NumericOnly
        | BindingSelector::All
        | BindingSelector::Whole => match key {
            Some(key) => BindingSelector::Key(key.clone()),
            None => BindingSelector::Index(position.try_into().ok()?),
        },
        // Structured members have no selected column positions.
        scalar @ (BindingSelector::Key(_) | BindingSelector::Index(_)) if *width == 1 => {
            scalar.clone()
        }
        _ => return None,
    };
    let mut field = DataSourceInfo::selected(
        source.reference().clone(),
        selector,
        key.map(|k| vec![k.clone()]),
        vec![position],
        source.source_shape().to_vec(),
        vec![*rows],
    );
    if let Some(name) = source.binding_name() {
        field = field.named(name.to_owned());
    }
    Some(field)
}

impl Capture {
    pub(crate) fn panel_collection(
        &mut self,
        axis: &crate::data::PanelCollection,
        path: &str,
    ) -> Result<Value> {
        // The outer draw owns this selection. Its private host recipe
        // consumes the whole collection on the current panel's rows.
        if self.constructor.is_some() {
            return Ok(self.independent("collection"));
        }
        let columns = &axis.columns;
        let upstream = axis.path.as_ref();
        let snapshots = columns
            .iter()
            .map(|v| Snapshot::whole(SnapshotValues::Numeric(v.clone())))
            .collect();
        let source = columns[0].get_source();
        if upstream.is_empty() {
            let reference =
                self.reference(source, snapshots, "collection", "collection", path, false)?;
            return super::observed_columns(reference, Some(source), columns.iter());
        }
        let mut binding = self.group(
            super::Captured {
                source: source.clone(),
                columns: snapshots,
            },
            "collection",
        )?;
        for (name, selector) in upstream {
            let child = self.name(name);
            self.namespace
                .borrow_mut()
                .references
                .insert(child.clone(), (binding, selector.clone()));
            binding = child;
        }
        let selector = source
            .selector()
            .ok_or_else(|| super::invalid("collection path has no final selector"))?;
        let reference = self.selected_reference(binding, selector.clone(), None, path, false);
        super::observed_columns(reference, Some(source), columns.iter())
    }

    /// Capture bar-matrix values as an ordered collection. Independent
    /// matrices use the whole supplied table so list rows and unnamed arrays
    /// remain valid; the series axis owns their original keys separately.
    pub(crate) fn matrix_values_reference(
        &mut self,
        grid: &VariableValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        let values: Vec<_> = grid.variables().iter().collect();
        let source = axis_source(&values);
        let verbatim = values
            .iter()
            .any(|v| v.values.name() != v.values.raw_name());
        let reference = if let Some(source) = source.as_ref() {
            self.reference(
                source,
                values
                    .iter()
                    .map(|v| Snapshot::whole(SnapshotValues::Numeric(v.values.clone())))
                    .collect(),
                "variables",
                role,
                field,
                verbatim,
            )?
        } else {
            let binding = self.name(role);
            self.selected_reference(binding, BindingSelector::Whole, None, field, verbatim)
        };
        super::observed_columns(reference, source.as_ref(), values.iter().map(|v| &v.values))
    }

    pub(crate) fn matrix(&mut self, grid: &VariableValues, path: &str) -> Result<Value> {
        grid.validate().map_err(|error| error.with_prefix(path))?;
        let mode = if grid.is_pairs() { "pairs" } else { "columns" };
        let mut fields = InlineTable::new();
        let mut direct = None;
        let mut axis = |name: &str, values: Vec<&NamedNumericValues>, index: usize| -> Result<()> {
            let field = format!("{path}.input.{mode}.{name}");
            let source = grid
                .pair_sources()
                .map(|sources| sources[index].clone())
                .or_else(|| axis_source(&values));
            let verbatim = values
                .iter()
                .any(|v| v.values.name() != v.values.raw_name());
            let reference = if let Some(source) = source.as_ref() {
                self.reference(
                    source,
                    values
                        .iter()
                        .map(|v| Snapshot::whole(SnapshotValues::Numeric(v.values.clone())))
                        .collect(),
                    "variables",
                    "variables",
                    &field,
                    verbatim,
                )?
            } else {
                // Native vectors declare one variable directory. Use its original
                // keys, not the order or width of a future replacement table.
                let binding = direct.get_or_insert_with(|| self.name("variables")).clone();
                let selector = BindingSelector::keys(values.iter().map(|v| v.key.clone()));
                self.selected_reference(binding, selector, None, &field, verbatim)
            };
            let reference = super::observed_columns(
                reference,
                source.as_ref(),
                values.iter().map(|v| &v.values),
            )?;
            fields.insert(name, reference);
            Ok(())
        };
        if grid.is_pairs() {
            axis("x_vars", grid.x_variables().iter().collect(), 0)?;
            axis("y_vars", grid.y_variables().collect(), 1)?;
        } else {
            axis("variables", grid.variables().iter().collect(), 0)?;
        }
        if grid.is_corner() {
            fields.insert("corner", true.into());
        }
        Ok(group_record(mode, fields))
    }
}

// Adapter columns can share one rectangular selection or retain individual
// field selections. Only an intact rectangle implies its discovery rule.
fn axis_source(values: &[&NamedNumericValues]) -> Option<DataSourceInfo> {
    let first = values.first()?.values.get_source();
    let rows = values[0].values.len();
    if first.selected_shape() == [rows, values.len()]
        && values.iter().enumerate().all(|(i, v)| {
            v.values.get_source() == first && v.values.source_slot(0).is_none_or(|slot| slot == i)
        })
    {
        return Some(first.clone());
    }
    let mut positions = Vec::with_capacity(values.len());
    let mut indices = Vec::new();
    let mut keys = Vec::new();
    for variable in values {
        let source = variable.values.get_source();
        if source.reference() != first.reference() || source.source_shape() != first.source_shape()
        {
            return None;
        }
        let column = match source.selected_shape() {
            [_] => 0,
            [_, width] => variable.values.source_slot(0)? % width,
            _ => return None,
        };
        positions.push(*source.selected_indices()?.get(column)?);
        match source.selector()? {
            BindingSelector::Index(index) => indices.push(*index),
            BindingSelector::Indices(selected) => indices.push(*selected.get(column)?),
            BindingSelector::Key(key) => keys.push(key.clone()),
            BindingSelector::Keys(selected) => keys.push(selected.get(column)?.clone()),
            _ => return None,
        }
    }
    let selector = if indices.is_empty() {
        BindingSelector::Keys(keys)
    } else if keys.is_empty() {
        BindingSelector::Indices(indices)
    } else {
        return None;
    };
    let mut source = DataSourceInfo::selected(
        first.reference().clone(),
        selector,
        first
            .selected_keys()
            .map(|_| values.iter().map(|v| v.key.clone()).collect()),
        positions,
        first.source_shape().to_vec(),
        vec![rows, values.len()],
    );
    if let Some(name) = first.binding_name() {
        source = source.named(name.to_owned());
    }
    Some(source)
}
