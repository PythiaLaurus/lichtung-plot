//! Table input orientation and independent body edits. Positional addressing
//! and original-field addressing share the same native cell installation.
mod appearance;
mod decor;
mod header;
use super::style::ProseStyle;
use super::{
    capture::{portable_key, Capture},
    codec::{array_items, field, invalid, table, Codec, Encode, TryEncode, Writer},
    declaration::{BindingRequirement, BindingValueType as Kind},
    plot_input::BuildInput,
    resolve::{DataReference, Resolver},
    schema::{self as grammar, Schema},
};
use crate::{
    builder::PlotDescription,
    data::{source::collect_source, DataSourceInfo, MemberAddress, RawKey},
    input::PlotInput,
    plots::{
        table::{Cells, TableData},
        Cell, CellStyle,
    },
    Result, Text,
};
pub(crate) use decor::{schema as table_schema, TABLE};
use std::{collections::BTreeSet, sync::Arc};
use toml_edit::{Array, InlineTable, Item, TableLike, Value};

const VECTOR: &[grammar::Field] = &[
    grammar::mandatory::<RawKey>("column_key"),
    grammar::optional::<String>("name"),
    grammar::custom("values", true, DataReference::content_schema),
];
const EMPTY: &[grammar::Field] = &[
    grammar::optional::<bool>("standalone_cell"),
    grammar::mandatory::<usize>("rows"),
    grammar::mandatory::<usize>("columns"),
];

pub(super) fn input_schema(ctx: &mut Schema, mode: &str) -> serde_json::Value {
    if mode == "empty" {
        return grammar::with(
            grammar::record(ctx, EMPTY),
            serde_json::json!({
                "if": {"required":["standalone_cell"],"properties":{"standalone_cell":{"const":true}}},
                "then": {"properties":{"rows":{"const":1},"columns":{"const":1}}}
            }),
        );
    }
    let reference = grammar::with(
        DataReference::collection_schema(ctx),
        grammar::forbidden(&["scope", "value_name", "verbatim_label"]),
    );
    if mode == "rows" {
        return reference;
    }
    grammar::any_of([
        reference,
        grammar::with(
            grammar::array(grammar::record(ctx, VECTOR)),
            serde_json::json!({"minItems":1}),
        ),
    ])
}

pub(super) fn capture_input(data: &TableData, ctx: &mut Capture, path: &str) -> Result<Value> {
    let mut input = InlineTable::new();
    if let Some(source) = &data.row_input {
        input.insert(
            "rows",
            ctx.content_reference(source, "rows", &format!("{path}.input.rows"))?,
        );
    } else if let Some(first) = data.field(0) {
        let source = first.source();
        let role = format!("{path}.input.columns");
        if first.source_field().is_some() {
            if source.selected_shape() != [data.shape.0, data.shape.1]
                || !(0..data.shape.1).all(|i| {
                    data.field(i)
                        .is_some_and(|f| f.source_field() == Some(i) && f.source() == source)
                })
            {
                return Err(invalid(format!(
                    "{role}: expected the complete ordered selection of a shared rectangle"
                )));
            }
            input.insert("columns", ctx.content_reference(source, "data", &role)?);
        } else {
            let mut fields = Array::new();
            for i in 0..data.shape.1 {
                crate::operation::check()?;
                let field = data
                    .field(i)
                    .ok_or_else(|| invalid(format!("{role}[{i}]: missing column")))?;
                if field.source_field().is_some() {
                    return Err(invalid(format!(
                        "{role}[{i}]: partial shared table selection"
                    )));
                }
                let mut vector = InlineTable::new();
                vector.insert("column_key", portable_key(field.key())?);
                if let Some(name) = field.name() {
                    vector.insert("name", name.into());
                }
                vector.insert(
                    "values",
                    ctx.content_reference(
                        field.source(),
                        "column",
                        &format!("{role}[{i}].values"),
                    )?,
                );
                fields.push(Value::from(vector));
            }
            input.insert("columns", fields.into());
        }
    } else {
        let mut shape = InlineTable::new();
        if data.standalone_cell {
            shape.insert("standalone_cell", true.into());
        }
        shape.insert("rows", data.shape.0.encode());
        shape.insert("columns", data.shape.1.encode());
        input.insert("empty", shape.into());
    }
    Ok(input.into())
}

pub(super) fn read_input(
    item: &Item,
    mode: &str,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<BuildInput> {
    if mode == "empty" {
        let fields = grammar::record_fields(item, EMPTY)?;
        let mut empty = TableData::empty(
            field(fields, "rows", None)?,
            field(fields, "columns", None)?,
        )?;
        empty.standalone_cell = field(fields, "standalone_cell", Some(false))?;
        if empty.standalone_cell && empty.shape != (1, 1) {
            return Err(invalid("standalone_cell requires a one-cell grid"));
        }
        return Ok(Box::new(move |_| Ok(PlotInput::Table(empty))));
    }
    let role = format!("{path}.input.{mode}");
    if mode == "columns" && (item.is_array() || item.is_array_of_tables()) {
        let mut vectors = Vec::new();
        for (i, entry) in array_items(item)?.enumerate() {
            let fields = grammar::record_fields(entry, VECTOR)?;
            let key = field::<RawKey>(fields, "column_key", None)?;
            let name = fields
                .get("name")
                .map(|v| String::decode(v, None))
                .transpose()?;
            let req = BindingRequirement::table_role(
                fields
                    .get("values")
                    .ok_or_else(|| invalid("missing table column values"))?,
                format!("{role}[{i}].values"),
                Kind::TableColumn,
                fallback,
                path,
            )?;
            requirements.push(req.clone());
            vectors.push((key, name, req));
        }
        if vectors.is_empty() {
            return Err(invalid("expected at least one table column"));
        }
        return Ok(Box::new(move |resolver| {
            let columns = collect_source(vectors.into_iter().map(|(key, name, req)| {
                let build = || {
                    let (selection, info) = resolver.selected(&req.reference, false)?;
                    selection
                        .value
                        .materialize_column(key, name.as_deref())?
                        .with_source(info)
                };
                build().map_err(|e| req.context(e))
            }))?;
            TableData::from_columns(columns).map(PlotInput::Table)
        }));
    }
    let rows = mode == "rows";
    let req = BindingRequirement::table_role(
        item,
        role,
        if rows {
            Kind::TableRows
        } else {
            Kind::TableColumns
        },
        fallback,
        path,
    )?;
    requirements.push(req.clone());
    Ok(Box::new(move |resolver| {
        rectangle(resolver, &req.reference, rows)
            .map(PlotInput::Table)
            .map_err(|e| req.context(e))
    }))
}

fn rectangle(
    resolver: &mut Resolver<'_>,
    reference: &DataReference,
    rows_mode: bool,
) -> Result<TableData> {
    let (selection, source) = resolver.selected(reference, true)?;
    let (height, fields) = selection.value.table_fields()?;
    let width = fields.len();
    let columns = collect_source(fields.iter().enumerate().map(|(i, field)| {
        let index = source.selected_indices().map_or(i, |indices| indices[i]);
        let key = field.logical_key().cloned().unwrap_or_else(|| index.into());
        field
            .object()
            .materialize_column(key, field.logical_key().map(|_| field.name()))?
            .with_source_field(source.clone(), i)
    }))?;
    if !rows_mode {
        return TableData::from_columns(columns);
    }
    let shape = (height, width);
    let mut body = Cells::default();
    for (c, column) in columns.into_iter().enumerate() {
        for (r, value) in column.values.into_iter().enumerate() {
            crate::operation::check()?;
            let cell = Cell::bound(value, source.clone(), Some(r * width + c)).placed(Some(r));
            body.set((r, c), cell, shape, "table body")?;
        }
    }
    let mut data = TableData::from_rows(shape, body)?;
    data.row_input = Some(source);
    Ok(data)
}

pub(crate) const FIELDS: &[&str] = &["cells", "table"];
pub(crate) const CELLS: grammar::Field = grammar::custom("cells", false, |ctx| {
    grammar::array(cell_schema(ctx, false))
});
pub(crate) fn style_cells_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(cell_schema(ctx, true))
}
const CELL: &[grammar::Field] = &[
    grammar::custom("at", true, at_schema),
    grammar::custom("value", false, DataReference::content_schema),
    grammar::optional::<Text>("display"),
    grammar::optional::<usize>("row_span"),
    grammar::optional::<usize>("column_span"),
    grammar::optional::<CellStyle>("style"),
    grammar::optional::<usize>("edge_order"),
];
const STYLE_CELL: &[grammar::Field] = &[
    grammar::custom("at", true, at_schema),
    grammar::optional::<ProseStyle>("display"),
    grammar::optional::<CellStyle>("style"),
    grammar::optional::<usize>("edge_order"),
];
fn cell_schema(ctx: &mut Schema, visual: bool) -> serde_json::Value {
    let record = grammar::record(ctx, if visual { STYLE_CELL } else { CELL });
    grammar::with(
        record,
        serde_json::json!({"dependentRequired":{"edge_order":["style"]}}),
    )
}
fn cell_fields(item: &Item, visual: bool) -> Result<&dyn TableLike> {
    grammar::record_fields(item, if visual { STYLE_CELL } else { CELL })
}
fn at_schema(ctx: &mut Schema) -> serde_json::Value {
    let mut shapes = Vec::new();
    for row in ["row_id", "row_slot"] {
        for col in ["column_key", "column_slot"] {
            let key = if col == "column_key" {
                ctx.reference::<RawKey>()
            } else {
                ctx.reference::<usize>()
            };
            shapes.push(grammar::object(
                [(row, ctx.reference::<usize>()), (col, key)],
                &[row, col],
            ));
        }
    }
    grammar::one_of(shapes)
}

fn axis(fields: &dyn TableLike, row: bool) -> Result<MemberAddress> {
    if row {
        match (fields.get("row_id"), fields.get("row_slot")) {
            (Some(id), None) => Ok(MemberAddress::RowId(usize::decode(id, None)?)),
            (None, Some(i)) => Ok(MemberAddress::Slot(usize::decode(i, None)?)),
            _ => Err(invalid("expected one of row_id or row_slot")),
        }
    } else {
        match (fields.get("column_key"), fields.get("column_slot")) {
            (Some(key), None) => Ok(MemberAddress::Key(RawKey::decode(key, None)?)),
            (None, Some(i)) => Ok(MemberAddress::Slot(usize::decode(i, None)?)),
            _ => Err(invalid("expected one of column_key or column_slot")),
        }
    }
}
fn put_axis(at: &mut InlineTable, address: &MemberAddress, row: bool) -> Result<()> {
    match address {
        MemberAddress::RowId(i) => at.insert("row_id", i.encode()),
        MemberAddress::Slot(i) => {
            at.insert(if row { "row_slot" } else { "column_slot" }, i.encode())
        }
        MemberAddress::Key(key) => at.insert("column_key", portable_key(key)?),
        MemberAddress::Index(_) => unreachable!("table axis"),
    };
    Ok(())
}

struct Presentation {
    style: Option<CellStyle>,
    order: Option<u64>,
    display: Option<Text>,
    prose: Option<ProseStyle>,
    span: Option<(usize, usize)>,
}

impl Presentation {
    fn read(fields: &dyn TableLike, visual: bool) -> Result<Self> {
        let mut presentation = Self {
            style: fields
                .get("style")
                .map(|item| CellStyle::decode(item, None))
                .transpose()?,
            order: fields
                .get("edge_order")
                .map(|v| usize::decode(v, None).map(|n| n as u64))
                .transpose()?,
            display: None,
            prose: None,
            span: None,
        };
        if presentation.order.is_some()
            && !presentation
                .style
                .as_ref()
                .is_some_and(appearance::has_edges)
        {
            return Err(invalid("table edge_order needs an explicit edge"));
        }
        if visual {
            presentation.prose = fields
                .get("display")
                .map(|v| ProseStyle::decode(v, None))
                .transpose()?;
            if presentation.style.is_none() && presentation.prose.is_none() {
                return Err(invalid("table style needs appearance"));
            }
        } else {
            presentation.display = fields
                .get("display")
                .map(|v| Text::decode(v, None))
                .transpose()?;
            presentation.span = Some((
                field(fields, "row_span", Some(1))?,
                field(fields, "column_span", Some(1))?,
            ));
        }
        Ok(presentation)
    }
    fn apply(self, mut cell: Cell) -> Result<Cell> {
        if let Some(style) = self.style {
            cell = cell.style(style);
        }
        if let Some(display) = self.display {
            cell = cell.display(display);
        }
        if let Some(prose) = self.prose {
            let mut text = cell
                .get_display()
                .cloned()
                .ok_or_else(|| invalid("missing table display override for text style"))?;
            prose.apply(&mut text, "display")?;
            cell = cell.display(text);
        }
        if let Some((r, c)) = self.span {
            cell = cell.span(r, c)?;
        }
        Ok(cell)
    }
}

struct Edit {
    row: MemberAddress,
    column: MemberAddress,
    value: Option<BindingRequirement>,
    presentation: Presentation,
}
pub(crate) struct Plan {
    edits: Vec<Edit>,
    decor: decor::Decor,
}

pub(crate) fn read(
    fields: &dyn TableLike,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Plan> {
    parse(fields, path, fallback, Some(requirements))
}

pub(crate) fn read_style(fields: &dyn TableLike) -> Result<Plan> {
    parse(fields, "plot", None, None)
}

fn parse(
    fields: &dyn TableLike,
    path: &str,
    fallback: Option<&str>,
    mut requirements: Option<&mut Vec<BindingRequirement>>,
) -> Result<Plan> {
    let visual = requirements.is_none();
    let decor = decor::Decor::read(fields, visual)?;
    let edits = collect_source(
        decor::entries(fields, "cells")?
            .enumerate()
            .map(|(i, item)| {
                let fields = cell_fields(item, visual)?;
                let at = table(
                    fields
                        .get("at")
                        .ok_or_else(|| invalid("table cell requires at"))?,
                    &["row_id", "row_slot", "column_key", "column_slot"],
                )?;
                let value = fields
                    .get("value")
                    .map(|v| {
                        BindingRequirement::table_role(
                            v,
                            format!("{path}.cells[{i}].value"),
                            Kind::CellValue,
                            fallback,
                            path,
                        )
                    })
                    .transpose()?;
                if let Some(reqs) = &mut requirements {
                    reqs.extend(value.iter().cloned());
                }
                Ok(Edit {
                    row: axis(at, true)?,
                    column: axis(at, false)?,
                    value,
                    presentation: Presentation::read(fields, visual)?,
                })
            }),
    )?;
    Ok(Plan { edits, decor })
}

fn scalar(resolver: &mut Resolver<'_>, req: &BindingRequirement) -> Result<Cell> {
    let (selection, info) = resolver.selected(&req.reference, false)?;
    let mut column = selection.value.materialize_column(0usize.into(), None)?;
    if column.values.len() != 1 {
        return Err(invalid("cell value requires exactly one observation"));
    }
    let source = DataSourceInfo::selected_optional(
        info.reference().clone(),
        req.reference.selector.clone(),
        None,
        None,
        info.source_shape().to_vec(),
        vec![],
    )
    .named(req.reference.binding.clone());
    Ok(Cell::bound(
        column.values.pop().expect("one observation"),
        source,
        None,
    ))
}

impl Plan {
    pub(crate) fn install(
        self,
        description: &mut PlotDescription,
        mut resolver: Option<&mut Resolver<'_>>,
    ) -> Result<()> {
        let rows = description.configured_source_rows()?.cloned();
        let PlotInput::Table(data) = Arc::make_mut(&mut description.payload_mut().input) else {
            return Err(invalid("table cells require a Table"));
        };
        self.decor.apply(data, rows.as_ref())?;
        let mut seen = BTreeSet::new();
        let sparse = data.row_input.is_none() && data.field(0).is_none();
        for edit in self.edits {
            let at = (
                data.resolve_row(&edit.row, rows.as_ref())?,
                data.resolve_column(&edit.column)?,
            );
            if !seen.insert(at) {
                return Err(invalid(format!("multiple cell edits resolve to {at:?}")));
            }
            let cell = if let Some(req) = edit.value {
                if !sparse {
                    data.cell(at)?;
                }
                scalar(resolver.as_deref_mut().expect("Full binding"), &req)
                    .map_err(|e| req.context(e))?
            } else {
                data.cell(at)?
            };
            // Styling an already edited target cannot retarget its value.
            let (row, column) = if let (None, Some(previous)) = (&resolver, cell.edit()) {
                (previous.row().clone(), previous.column().clone())
            } else {
                (edit.row, edit.column)
            };
            let order = edit.presentation.order;
            data.edit_at(at, row, column, edit.presentation.apply(cell)?, order)?;
        }
        if data.standalone_cell {
            data.cell((0, 0))?;
        }
        Ok(())
    }
}

fn capture_presentation(cell: &Cell, item: &mut InlineTable, mut writer: Writer<'_>) -> Result<()> {
    let visual = writer.is_none();
    if let Some(style) = cell.get_style() {
        item.insert("style", style.encode_field(writer.as_deref_mut(), "style")?);
        if appearance::has_edges(style) {
            item.insert(
                "edge_order",
                crate::data::ExactInteger::from(cell.style_order).encode(),
            );
        }
    }
    if let Some(text) = cell.get_display() {
        if visual {
            ProseStyle::insert(item, "display", text)?;
        } else {
            text.validate_recipe_text("table display")?;
            item.insert("display", text.encode_field(writer, "display")?);
        }
    }
    if !visual {
        if cell.span[0] != 1 {
            item.insert("row_span", cell.span[0].encode());
        }
        if cell.span[1] != 1 {
            item.insert("column_span", cell.span[1].encode());
        }
    }
    Ok(())
}

pub(crate) fn capture(
    data: &TableData,
    rows: Option<&crate::data::SourceRows>,
    full: Option<(&mut Capture, &mut Capture)>,
    path: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    // Style owns neither observation bindings nor inline formula inputs.
    let (mut ctx, mut writer) = full.unzip();
    let visual = writer.is_none();
    decor::capture(data, rows, fields, writer.as_deref_mut())
        .map_err(|e| e.with_prefix(&format!("{path}.table")))?;
    let mut cells = Array::new();
    for ((r, c), cell) in data.body_cells() {
        crate::operation::check()?;
        if cell.edit().is_none() && cell.get_display().is_none() && cell.get_style().is_none() {
            continue;
        }
        let mut item = InlineTable::new();
        capture_presentation(cell, &mut item, writer.as_deref_mut())
            .map_err(|e| e.with_prefix(&format!("{path}.cells[{}]", cells.len())))?;
        if visual && item.is_empty() {
            continue;
        }
        let mut at = InlineTable::new();
        if let Some(edit) = cell.edit() {
            put_axis(&mut at, edit.row(), true)?;
            put_axis(&mut at, edit.column(), false)?;
            if let Some(context) = ctx.as_mut().filter(|_| edit.replaces_value()) {
                let role = format!("{path}.cells[{}].value", cells.len());
                let value = if cell.source_slot().is_some() {
                    context.independent("cell")
                } else {
                    context.content_reference(cell.source(), "cell", &role)?
                };
                item.insert("value", value);
            }
        } else {
            put_axis(&mut at, &MemberAddress::Slot(r), true)?;
            put_axis(&mut at, &data.column_address(c), false)?;
        }
        item.insert("at", at.into());
        cells.push(Value::from(item));
    }
    if !cells.is_empty() {
        fields.insert("cells", cells.into());
    }
    Ok(())
}

fn project_cells(source: &dyn TableLike, target: &mut InlineTable, name: &str) -> Result<()> {
    use super::style::{copy_fields, project_text};
    let mut entries = Array::new();
    for entry in decor::entries(source, name)? {
        let fields = cell_fields(entry, false)?;
        let mut visual = InlineTable::new();
        copy_fields(fields, &mut visual, &["style", "edge_order"])?;
        project_text(fields, &mut visual, &["display"])?;
        if !visual.is_empty() {
            copy_fields(fields, &mut visual, &["at"])?;
            entries.push(Value::from(visual));
        }
    }
    if !entries.is_empty() {
        target.insert(name, entries.into());
    }
    Ok(())
}

pub(crate) fn project(source: &dyn TableLike, target: &mut InlineTable) -> Result<()> {
    project_cells(source, target, "cells")?;
    decor::project(source, target)
}

#[cfg(test)]
mod tests;
