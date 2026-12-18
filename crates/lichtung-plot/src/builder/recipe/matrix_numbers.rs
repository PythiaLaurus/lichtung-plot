//! Portable per-variable numeric policies, addressed by complete original keys.

use crate::recipe::codec::Writer;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use toml_edit::{Array, InlineTable, Item, TableLike, Value};

use crate::{
    data::RawKey,
    formatting::NumericTarget,
    numeric::format::NumericFormatStyle,
    recipe::{
        capture::portable_key,
        codec::{array_items, field, invalid},
        schema::{self as grammar, Schema},
    },
    NumericFormat, Result,
};

use super::PlotDescription;

pub(super) const FIELD: &str = "matrix_tick_formats";

const FULL_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<RawKey>("variable"),
    grammar::custom("format", true, NumericFormat::schema),
];
const STYLE_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<RawKey>("variable"),
    grammar::custom("format", true, NumericFormat::style_schema),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::record(ctx, FULL_FIELDS))
}

pub(super) fn style_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::record(ctx, STYLE_FIELDS))
}

pub(super) fn read(item: Option<&Item>) -> Result<Vec<(RawKey, NumericFormat)>> {
    read_entries(item, FULL_FIELDS, NumericFormat::from_recipe_value)
}

pub(super) fn read_style(item: Option<&Item>) -> Result<Vec<(RawKey, NumericFormatStyle)>> {
    read_entries(item, STYLE_FIELDS, NumericFormat::from_style_value)
}

fn read_entries<T>(
    item: Option<&Item>,
    spec: &[grammar::Field],
    decode: fn(&Item) -> Result<T>,
) -> Result<Vec<(RawKey, T)>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let mut formats = Vec::new();
    let mut seen = HashSet::new();
    let entries = array_items(item)?;
    crate::data::source::reserve_source(&mut formats, entries.len())?;
    for (index, entry) in entries.enumerate() {
        let fields = grammar::record_fields(entry, spec)?;
        let variable: RawKey = field(fields, "variable", None)?;
        portable_key(&variable)?;
        if !seen.insert(variable.clone()) {
            return Err(invalid(format!(
                "{FIELD}[{index}]: duplicate variable {variable:?}"
            )));
        }
        let format = fields
            .get("format")
            .ok_or_else(|| invalid(format!("{FIELD}[{index}]: missing format")))?;
        let format = decode(format)
            .map_err(|error| error.with_prefix(&format!("{FIELD}[{index}].format")))?;
        formats.push((variable, format));
    }
    Ok(formats)
}

fn encode<'a>(
    formats: impl Iterator<Item = (&'a RawKey, &'a NumericFormat)>,
    style: bool,
    mut writer: Writer<'_>,
) -> Result<Array> {
    let mut entries = Array::new();
    for (variable, format) in formats {
        let mut entry = InlineTable::new();
        entry.insert("variable", portable_key(variable)?);
        let declaration = if style {
            format.style_recipe_value(false)
        } else {
            format.recipe_value(writer.as_deref_mut())
        }
        .map_err(|error| error.with_prefix(&format!("{FIELD}[{variable:?}]")))?;
        entry.insert("format", declaration);
        entries.push(Value::InlineTable(entry));
    }
    Ok(entries)
}

pub(super) fn capture(
    source: &PlotDescription,
    fields: &mut InlineTable,
    style: bool,
    writer: Writer<'_>,
) -> Result<()> {
    let Some(variables) = source.matrix_variables() else {
        return Ok(());
    };
    // Serialize in scientific declaration order, regardless of setter order.
    let entries = encode(
        variables.variables().iter().filter_map(|variable| {
            source
                .matrix_tick_formats()
                .get(&variable.key)
                .map(|format| (&variable.key, format.as_ref()))
        }),
        style,
        writer,
    )?;
    if !entries.is_empty() {
        fields.insert(FIELD, entries.into());
    }
    Ok(())
}

fn validate<T>(description: &PlotDescription, formats: &[(RawKey, T)]) -> Result<()> {
    for (variable, _) in formats {
        description
            .validate_numeric_target(&NumericTarget::matrix_tick(variable.clone()))
            .map_err(|error| error.with_prefix(FIELD))?;
    }
    Ok(())
}

pub(super) fn install(
    description: &mut PlotDescription,
    formats: Vec<(RawKey, NumericFormat)>,
) -> Result<()> {
    validate(description, &formats)?;
    description.payload_mut().matrix_tick_formats = formats
        .into_iter()
        .map(|(key, format)| (key, Arc::new(format)))
        .collect();
    Ok(())
}

pub(super) fn apply_style(
    description: &mut PlotDescription,
    formats: Vec<(RawKey, NumericFormatStyle)>,
) -> Result<()> {
    validate(description, &formats)?;
    let previous = description.matrix_tick_formats();
    let mut next = HashMap::new();
    let incoming_keys: HashSet<&RawKey> = formats.iter().map(|(variable, _)| variable).collect();
    // An omitted policy means the default, subject to the same target-unit
    // preservation rule as every other numeric style field. Validate in
    // scientific declaration order for deterministic diagnostics.
    if let Some(variables) = description.matrix_variables() {
        for variable in variables.variables() {
            if !incoming_keys.contains(&variable.key) {
                if let Some(format) = previous.get(&variable.key) {
                    NumericFormat::apply_recipe_style(None, Some(format)).map_err(|error| {
                        error.with_prefix(&format!("{FIELD}[{:?}]", variable.key))
                    })?;
                }
            }
        }
    } else {
        for (key, format) in previous {
            if !incoming_keys.contains(key) {
                NumericFormat::apply_recipe_style(None, Some(format))
                    .map_err(|error| error.with_prefix(&format!("{FIELD}[{key:?}]")))?;
            }
        }
    }
    for (key, style) in formats {
        if let Some(format) =
            NumericFormat::apply_recipe_style(Some(style), previous.get(&key).map(Arc::as_ref))
                .map_err(|error| error.with_prefix(&format!("{FIELD}[{key:?}]")))?
        {
            next.insert(key, Arc::new(format));
        }
    }
    description.payload_mut().matrix_tick_formats = next;
    Ok(())
}

pub(super) fn project(source: &dyn TableLike, target: &mut InlineTable) -> Result<()> {
    let formats = read(source.get(FIELD))?;
    let entries = encode(
        formats.iter().map(|(key, format)| (key, format)),
        true,
        None,
    )?;
    if !entries.is_empty() {
        target.insert(FIELD, entries.into());
    }
    Ok(())
}
