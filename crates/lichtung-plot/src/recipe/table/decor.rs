//! Table and axis declarations. Ordered rules preserve shared-edge priority;
//! track slots are independent of the selected field and of its display name.
use super::{
    array_items, field, grammar, header, invalid, portable_key, table, Arc, Array, BTreeSet, Cell,
    Codec, Encode, InlineTable, Item, MemberAddress, Presentation, RawKey, Result, Schema,
    TableData, TableLike, TryEncode, Value, Writer,
};
use crate::builder::recipe::{axis_bound_schema, decode_axis_value, encode_axis_value};
use crate::{
    data::SourceRows, layout::TrackSize, numeric::format::NumericFormatStyle, plots::CellStyle,
    NumericFormat,
};
use crate::{
    layout::{PanelPath, TrackSizeKind},
    plots::table::ColumnAlignment,
    recipe::{
        tracks,
        units::{decode_unit, encode_unit, unit_schema},
    },
};
use std::collections::HashSet;

const ALIGNMENT: &[grammar::Field] = &[
    grammar::mandatory::<PanelPath>("panel"),
    grammar::custom("axis", true, |_| grammar::literal("x")),
    grammar::custom("positions", true, |ctx| {
        grammar::with(
            grammar::array(axis_bound_schema(ctx)),
            serde_json::json!({"minItems":1}),
        )
    }),
    grammar::optional::<String>("unit"),
    grammar::custom("reference", false, |ctx| {
        let unit = unit_schema(ctx);
        grammar::any_of([
            unit.clone(),
            grammar::with(grammar::array(unit), serde_json::json!({"minItems":1})),
        ])
    }),
];

fn read_alignment(item: &Item) -> Result<ColumnAlignment> {
    let fields = grammar::record_fields(item, ALIGNMENT)?;
    let positions = crate::data::source::collect_source(
        array_items(required(fields, "positions")?)?.map(decode_axis_value),
    )?;
    let unit = fields
        .get("unit")
        .map(|v| String::decode(v, None))
        .transpose()?;
    let references = fields
        .get("reference")
        .map(|item| {
            if item.is_array() || item.is_array_of_tables() {
                crate::data::source::collect_source(array_items(item)?.map(decode_unit))
            } else {
                Ok(vec![decode_unit(item)?; positions.len()])
            }
        })
        .transpose()?;
    ColumnAlignment::new(
        field(fields, "panel", None)?,
        field(fields, "axis", None)?,
        positions,
        unit,
        references,
    )
}

fn alignment_value(alignment: &ColumnAlignment) -> Result<Value> {
    let mut fields = InlineTable::new();
    fields.insert("panel", alignment.panel.encode());
    fields.insert("axis", alignment.axis.encode());
    fields.insert(
        "positions",
        Value::Array(
            alignment
                .positions
                .iter()
                .map(encode_axis_value)
                .collect::<Result<_>>()?,
        ),
    );
    if let Some(unit) = &alignment.unit {
        fields.insert("unit", unit.encode());
    }
    if let Some(units) = &alignment.references {
        let value = if units.iter().all(|u| u == &units[0]) {
            encode_unit(&units[0])?
        } else {
            Value::Array(units.iter().map(encode_unit).collect::<Result<_>>()?)
        };
        fields.insert("reference", value);
    }
    Ok(fields.into())
}

pub(crate) const TABLE: grammar::Field = grammar::custom("table", false, |ctx| schema(ctx, false));

const RULE: &[grammar::Field] = &[
    grammar::custom("at", true, |_| grammar::primitive("object")),
    grammar::mandatory::<CellStyle>("style"),
];
const FORMAT: &[grammar::Field] = &[
    grammar::mandatory::<RawKey>("column_key"),
    grammar::custom("format", true, NumericFormat::schema),
];

fn address_schema(ctx: &mut Schema, row: bool) -> serde_json::Value {
    let slot = if row { "row_slot" } else { "column_slot" };
    let key = if row { "row_id" } else { "column_key" };
    let shape = if row {
        ctx.reference::<usize>()
    } else {
        ctx.reference::<RawKey>()
    };
    grammar::one_of([
        grammar::object([(slot, ctx.reference::<usize>())], &[slot]),
        grammar::object([(key, shape)], &[key]),
    ])
}

pub(crate) fn schema(ctx: &mut Schema, visual: bool) -> serde_json::Value {
    let mut fmt = grammar::record(ctx, FORMAT);
    if visual {
        grammar::declare_property(&mut fmt, "format", NumericFormat::style_schema(ctx));
    }
    let mut fields = vec![
        ("style", ctx.reference::<CellStyle>()),
        ("formats", grammar::array(fmt)),
    ];
    if !visual {
        fields.push(("align_columns", grammar::record(ctx, ALIGNMENT)));
    }
    for (row, styles, headers, tracks) in [
        (true, "row_styles", "row_headers", "row_tracks"),
        (false, "column_styles", "column_headers", "column_tracks"),
    ] {
        let mut rule = grammar::record(ctx, RULE);
        grammar::declare_property(&mut rule, "at", address_schema(ctx, row));
        fields.push((styles, grammar::array(rule)));
        let mut header = super::cell_schema(ctx, visual);
        grammar::declare_property(&mut header, "at", address_schema(ctx, row));
        if !visual {
            grammar::declare_property(&mut header, "value", header::schema(ctx));
            fields.push((tracks, tracks::table_list(ctx)));
        }
        fields.push((headers, grammar::array(header)));
    }
    grammar::object(fields, &[])
}

fn put(entries: &mut InlineTable, key: &str, values: Array) {
    if !values.is_empty() {
        entries.insert(key, values.into());
    }
}
fn with_address(address: &MemberAddress, row: bool) -> Result<InlineTable> {
    let mut at = InlineTable::new();
    super::put_axis(&mut at, address, row)?;
    let mut fields = InlineTable::new();
    fields.insert("at", at.into());
    Ok(fields)
}

pub(super) fn capture(
    data: &TableData,
    rows: Option<&SourceRows>,
    target: &mut InlineTable,
    mut writer: Writer<'_>,
) -> Result<()> {
    let visual = writer.is_none();
    let mut fields = InlineTable::new();
    if !visual {
        if let Some(alignment) = &data.alignment {
            fields.insert("align_columns", alignment_value(alignment)?);
        }
    }
    if let Some(style) = data.styles.table() {
        fields.insert("style", style.encode_field(writer.as_deref_mut(), "style")?);
    }
    let mut formats = Array::new();
    let mut ordered = data
        .formats
        .iter()
        .map(|(k, f)| Ok((data.column_slot(k)?, k, f)))
        .collect::<Result<Vec<_>>>()?;
    ordered.sort_by_key(|entry| entry.0);
    for (_, key, format) in ordered {
        crate::operation::check()?;
        let mut item = InlineTable::new();
        item.insert("column_key", portable_key(key)?);
        let value = if visual {
            format.style_recipe_value(false)
        } else {
            format.recipe_value(writer.as_deref_mut())
        }
        .map_err(|e| e.with_prefix(&format!("formats[{}].format", formats.len())))?;
        item.insert("format", value);
        formats.push(Value::from(item));
    }
    put(&mut fields, "formats", formats);
    for row in [true, false] {
        let styles = if row { "row_styles" } else { "column_styles" };
        let mut rules = Array::new();
        for (address, style) in data.styles.ordered(row) {
            crate::operation::check()?;
            let mut rule = with_address(address, row)?;
            rule.insert(
                "style",
                style
                    .encode_field(writer.as_deref_mut(), "style")
                    .map_err(|e| e.with_prefix(&format!("{styles}[{}]", rules.len())))?,
            );
            rules.push(Value::from(rule));
        }
        put(&mut fields, styles, rules);
        let key = if row { "row_headers" } else { "column_headers" };
        let mut headers = Array::new();
        let cells = if row {
            &data.row_headers
        } else {
            &data.column_headers
        };
        for (&(r, c), cell) in &cells.anchors {
            crate::operation::check()?;
            if cell.default_header && cell.get_style().is_none() {
                continue;
            }
            let mut item = InlineTable::new();
            if !visual && !cell.default_header {
                item.insert("value", header::encode(cell.value())?);
            }
            super::capture_presentation(cell, &mut item, writer.as_deref_mut())
                .map_err(|e| e.with_prefix(&format!("{key}[{}]", headers.len())))?;
            if item.is_empty() {
                continue;
            }
            let address = if row {
                rows.and_then(|rows| rows.get(r))
                    .map_or(MemberAddress::Slot(r), MemberAddress::RowId)
            } else {
                data.column_address(c)
            };
            item.extend(with_address(&address, row)?);
            headers.push(Value::from(item));
        }
        put(&mut fields, key, headers);
        if !visual {
            tracks::capture(
                &mut fields,
                if row { "row_tracks" } else { "column_tracks" },
                if row { &data.rows } else { &data.columns },
            )?;
        }
    }
    if !fields.is_empty() {
        target.insert("table", fields.into());
    }
    Ok(())
}

pub(super) fn entries<'a>(
    fields: &'a dyn TableLike,
    key: &str,
) -> Result<impl Iterator<Item = &'a Item>> {
    Ok(fields
        .get(key)
        .map(array_items)
        .transpose()?
        .into_iter()
        .flatten())
}

pub(super) fn project(source: &dyn TableLike, target: &mut InlineTable) -> Result<()> {
    use crate::recipe::style::copy_fields;
    let Some(source) = source.get("table").and_then(Item::as_table_like) else {
        return Ok(());
    };
    let mut config = InlineTable::new();
    copy_fields(
        source,
        &mut config,
        &["style", "row_styles", "column_styles"],
    )?;
    for key in ["row_headers", "column_headers"] {
        super::project_cells(source, &mut config, key)?;
    }
    let mut formats = Array::new();
    for item in entries(source, "formats")? {
        let fields = grammar::record_fields(item, FORMAT)?;
        let mut entry = InlineTable::new();
        copy_fields(fields, &mut entry, &["column_key"])?;
        let format = NumericFormat::from_recipe_value(required(fields, "format")?)?;
        entry.insert("format", format.style_recipe_value(false)?);
        formats.push(Value::from(entry));
    }
    put(&mut config, "formats", formats);
    if !config.is_empty() {
        target.insert("table", config.into());
    }
    Ok(())
}

enum Format {
    Full(NumericFormat),
    Visual(NumericFormatStyle),
}
#[derive(Default)]
pub(super) struct Decor {
    alignment: Option<ColumnAlignment>,
    style: Option<CellStyle>,
    formats: Vec<(RawKey, Format)>,
    axes: [Axis; 2],
}
#[derive(Default)]
struct Axis {
    tracks: Vec<(usize, TrackSize)>,
    styles: Vec<(MemberAddress, CellStyle)>,
    headers: Vec<(MemberAddress, Option<Cell>, Presentation)>,
}
fn required<'a>(fields: &'a dyn TableLike, name: &str) -> Result<&'a Item> {
    fields
        .get(name)
        .ok_or_else(|| invalid(format!("missing table {name}")))
}
fn read_address(fields: &dyn TableLike, row: bool) -> Result<MemberAddress> {
    let at = table(
        required(fields, "at")?,
        if row {
            &["row_slot", "row_id"]
        } else {
            &["column_slot", "column_key"]
        },
    )?;
    super::axis(at, row)
}

impl Decor {
    pub(super) fn read(source: &dyn TableLike, visual: bool) -> Result<Self> {
        let mut config = Self::default();
        let Some(item) = source.get("table") else {
            return Ok(config);
        };
        let mut allowed = vec![
            "style",
            "row_styles",
            "column_styles",
            "row_headers",
            "column_headers",
            "formats",
        ];
        if !visual {
            allowed.extend(["column_tracks", "row_tracks", "align_columns"]);
        }
        let fields = table(item, &allowed)?;
        config.alignment = fields
            .get("align_columns")
            .map(read_alignment)
            .transpose()?;
        config.style = fields
            .get("style")
            .map(|item| CellStyle::decode(item, None))
            .transpose()?;
        let mut seen = HashSet::new();
        for entry in entries(fields, "formats")? {
            let entry = grammar::record_fields(entry, FORMAT)?;
            let key = field::<RawKey>(entry, "column_key", None)?;
            if !seen.insert(key.clone()) {
                return Err(invalid(format!("duplicate table format {key:?}")));
            }
            let value = required(entry, "format")?;
            let format = if visual {
                Format::Visual(NumericFormat::from_style_value(value)?)
            } else {
                Format::Full(NumericFormat::from_recipe_value(value)?)
            };
            config.formats.push((key, format));
        }
        for (row, axis) in [true, false].into_iter().zip(&mut config.axes) {
            axis.tracks = tracks::read(fields, if row { "row_tracks" } else { "column_tracks" })?;
            if axis
                .tracks
                .iter()
                .any(|(_, size)| matches!(size.kind(), TrackSizeKind::Aspect { .. }))
            {
                return Err(invalid("table tracks cannot use an aspect ratio"));
            }
            for entry in entries(fields, if row { "row_styles" } else { "column_styles" })? {
                let entry = grammar::record_fields(entry, RULE)?;
                axis.styles
                    .push((read_address(entry, row)?, field(entry, "style", None)?));
            }
            for entry in entries(fields, if row { "row_headers" } else { "column_headers" })? {
                let fields = super::cell_fields(entry, visual)?;
                let value = fields
                    .get("value")
                    .map(header::read)
                    .transpose()?
                    .map(Cell::new);
                axis.headers.push((
                    read_address(fields, row)?,
                    value,
                    Presentation::read(fields, visual)?,
                ));
            }
        }
        Ok(config)
    }

    pub(super) fn apply(self, data: &mut TableData, rows: Option<&SourceRows>) -> Result<()> {
        if let Some(style) = self.style {
            data.styles.set_table(style)?;
        }
        let mut previous = std::mem::take(&mut data.formats);
        for (key, format) in self.formats {
            data.column_slot(&key)?;
            let next = match format {
                Format::Full(f) => Some(f),
                Format::Visual(style) => NumericFormat::apply_recipe_style(
                    Some(style),
                    previous.remove(&key).as_deref(),
                )?,
            };
            if let Some(format) = next {
                data.formats.insert(key, Arc::new(format));
            }
        }
        for old in previous.values() {
            NumericFormat::apply_recipe_style(None, Some(old))?;
        }
        for (row, axis) in [true, false].into_iter().zip(self.axes) {
            axis.apply(data, rows, row)?;
        }
        if let Some(alignment) = self.alignment {
            data.align_columns(alignment)?;
        }
        Ok(())
    }
}

impl Axis {
    fn apply(self, data: &mut TableData, rows: Option<&SourceRows>, row: bool) -> Result<()> {
        let mut seen = BTreeSet::new();
        let resolve = |data: &TableData, at: &MemberAddress| {
            if row {
                data.resolve_row(at, rows)
            } else {
                data.resolve_column(at)
            }
        };
        for (slot, track) in self.tracks {
            resolve(data, &MemberAddress::Slot(slot))?;
            let tracks = if row {
                &mut data.rows
            } else {
                &mut data.columns
            };
            tracks.declare(slot, track, "table track")?;
        }
        for (at, style) in self.styles {
            let slot = resolve(data, &at)?;
            if !seen.insert(slot) {
                return Err(invalid(format!(
                    "multiple table styles resolve to slot {slot}"
                )));
            }
            data.styles.set_axis(row, slot, at, style)?;
        }
        seen.clear();
        for (address, value, presentation) in self.headers {
            let slot = resolve(data, &address)?;
            if !seen.insert(slot) {
                return Err(invalid(format!(
                    "multiple table headers resolve to slot {slot}"
                )));
            }
            let (headers, at, shape) = if row {
                (&mut data.row_headers, (slot, 0), (data.shape.0, 1))
            } else {
                (&mut data.column_headers, (0, slot), (1, data.shape.1))
            };
            let cell = match value {
                Some(cell) => cell,
                None => headers.get(at, "table header")?,
            };
            let order = presentation.order;
            let cell = data.styles.stamp_at(presentation.apply(cell)?, order)?;
            Arc::make_mut(headers).set(at, cell, shape, "table header")?;
        }
        Ok(())
    }
}
