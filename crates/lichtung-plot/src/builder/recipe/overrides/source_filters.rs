//! Retain the actual source columns, including their table selections. Each
//! consumed split remains independent of any future destination split.
use super::{
    array_items, field, grammar, Array, BindingRequirement, BindingValueType, Capture, FacetCell,
    Group, InlineTable, Inputs, Item, Resolver, Result, Schema, Value,
};
use crate::elements::overlay::{RetainedRows, SourceFilter};

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    let keys = crate::recipe::resolve::DataReference::vector_schema(ctx);
    grammar::array(grammar::object(
        [
            ("cell", ctx.reference::<FacetCell>()),
            ("binding", grammar::primitive("string")),
            ("split", keys.clone()),
            ("split_col", keys),
        ],
        &["cell", "split"],
    ))
}

pub(super) fn capture(
    retained: Option<&RetainedRows>,
    t: &mut InlineTable,
    cap: &mut Capture,
    path: &str,
) -> Result<()> {
    let Some(rows) = retained else { return Ok(()) };
    let mut filters = Array::new();
    for (i, filter) in rows.filters().iter().enumerate() {
        let path = format!("{path}.source_filters[{i}]");
        let mut row = InlineTable::new();
        row.insert(
            "cell",
            filter
                .cell
                .portable_value()
                .map_err(|e| e.with_prefix(&path))?,
        );
        row.insert(
            "split",
            cap.keys(
                &filter.split.key_values(),
                "source_split",
                &format!("{path}.split"),
            )?,
        );
        if let Some(col) = &filter.split_col {
            row.insert(
                "split_col",
                cap.keys(
                    &col.key_values(),
                    "source_split_col",
                    &format!("{path}.split_col"),
                )?,
            );
        }
        filters.push(Value::from(row));
    }
    t.insert("source_filters", filters.into());
    Ok(())
}

pub(super) struct Pending {
    cell: FacetCell,
    split: BindingRequirement,
    split_col: Option<BindingRequirement>,
}

pub(super) fn read(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
) -> Result<Vec<Pending>> {
    let Some(items) = item.get("source_filters") else {
        return Ok(Vec::new());
    };
    array_items(items)?
        .enumerate()
        .map(|(i, row)| {
            let path = format!("{path}.source_filters[{i}]");
            let mut group = Group::new(
                row,
                &["binding", "cell", "split", "split_col"],
                &path,
                domain,
                fallback,
                &mut inputs.bindings,
            )?;
            let cell = field::<FacetCell>(group.fields, "cell", None)?;
            let split = group.required("split", BindingValueType::Key)?;
            let split_col = group.optional("split_col", BindingValueType::Key)?;
            if split_col.is_some() != cell.raw_grid().is_some() {
                return Err(super::invalid(format!(
                    "{path}: expected original key matching split dimensions"
                )));
            }
            Ok(Pending {
                cell,
                split,
                split_col,
            })
        })
        .collect()
}

pub(super) fn resolve(
    pending: Vec<Pending>,
    rows: Option<usize>,
    resolver: &mut Resolver<'_>,
) -> Result<Option<RetainedRows>> {
    let filters = pending
        .into_iter()
        .map(|f| {
            Ok(SourceFilter {
                cell: f.cell,
                split: f.split.key_category(resolver)?,
                split_col: f
                    .split_col
                    .map(|req| req.key_category(resolver))
                    .transpose()?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    RetainedRows::build(filters, rows)
}
