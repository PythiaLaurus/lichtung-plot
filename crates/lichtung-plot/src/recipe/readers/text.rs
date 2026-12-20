use std::{collections::HashSet, path::Path};

use serde::{
    de::{MapAccess, Visitor},
    Deserialize, Deserializer,
};
use serde_json::value::RawValue;

use crate::{
    data::{BindingSelector, RawKey, RawKeyValues},
    CategoryValues, Result,
};

use super::super::{
    bindings::{position, BindingColumnType, BindingField, BindingObject, TextType},
    codec::invalid,
    keys::decode_integer,
    source::{FileSource, NullValues},
};

fn csv_error(error: csv::Error) -> crate::Error {
    if error.is_io_error() {
        if let csv::ErrorKind::Io(error) = error.into_kind() {
            return crate::Error::Io(error);
        }
        unreachable!("CSV I/O error");
    }
    invalid(format!("CSV: {error}"))
}

fn text_fields<'a, T>(
    option: &str,
    entries: &'a [(BindingSelector, T)],
    names: &[String],
    header: bool,
) -> Result<Vec<Option<&'a T>>> {
    let mut fields = vec![None; names.len()];
    for (selector, value) in entries {
        let index = match selector {
            BindingSelector::Index(i) => position(*i, names.len())?,
            BindingSelector::Key(RawKey::String(name)) => {
                let mut matches = names
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| header && *n == name);
                match (matches.next(), matches.next()) {
                    (Some((i, _)), None) => i,
                    _ => {
                        return Err(invalid(format!(
                            "{option} requires a unique original header {name:?}"
                        )))
                    }
                }
            }
            _ => {
                return Err(invalid(format!(
                    "{option} requires one original header or index"
                )))
            }
        };
        if fields[index].replace(value).is_some() {
            return Err(invalid(format!(
                "{option} selects column {index} twice ({selector:?})"
            )));
        }
    }
    Ok(fields)
}

pub(super) fn csv<'a>(path: &Path, options: &FileSource, tsv: bool) -> Result<BindingObject<'a>> {
    let bytes = std::fs::read(path)?;
    let encoding =
        encoding_rs::Encoding::for_label(options.encoding.as_deref().unwrap_or("utf-8").as_bytes())
            .ok_or_else(|| invalid("unknown text encoding"))?;
    let bytes = if let Some((bom, length)) = encoding_rs::Encoding::for_bom(&bytes) {
        if bom != encoding {
            return Err(invalid(
                "byte-order mark disagrees with the declared encoding",
            ));
        }
        &bytes[length..]
    } else {
        &bytes
    };
    let decoded = encoding
        .decode_without_bom_handling_and_without_replacement(bytes)
        .ok_or_else(|| invalid("data file is not valid in its declared encoding"))?;
    let delimiter = match options.delimiter.as_deref().map(str::as_bytes) {
        None if tsv => b'\t',
        None => b',',
        Some([value]) if !matches!(*value, b'\n' | b'\r' | b'"' | 0) => *value,
        Some(_) => {
            return Err(invalid(
                "delimiter must be one non-newline ASCII byte distinct from the quote",
            ))
        }
    };
    let header = options.has_header.unwrap_or(true);
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(header)
        .from_reader(decoded.as_bytes());
    let first = reader.headers().map_err(csv_error)?.clone();
    let width = first.len();
    let names: Vec<String> = if header {
        first.iter().map(str::to_owned).collect()
    } else {
        (0..width).map(|index| format!("Column {index}")).collect()
    };
    let schema = text_fields("schema", &options.schema, &names, header)?
        .into_iter()
        .map(|kind| kind.map(|s| TextType::parse(s)).transpose())
        .collect::<Result<Vec<_>>>()?;
    let nulls: Vec<&[String]> = match &options.null_values {
        NullValues::None => vec![&[]; width],
        NullValues::All(values) => vec![values; width],
        NullValues::Fields(fields) => text_fields("null_values", fields, &names, header)?
            .into_iter()
            .map(|values| values.map_or(&[][..], Vec::as_slice))
            .collect(),
    };
    let mut columns = vec![Vec::new(); width];
    let mut rows = 0;
    for record in reader.records() {
        crate::operation::checkpoint()?;
        let record = record.map_err(csv_error)?;
        if record.len() != width {
            return Err(invalid("inconsistent logical table width"));
        }
        for (index, token) in record.iter().enumerate() {
            crate::data::source::reserve_source(&mut columns[index], 1)?;
            columns[index].push(if nulls[index].iter().any(|value| value == token) {
                None
            } else {
                Some(token.to_owned())
            });
        }
        rows += 1;
    }
    let mut fields = Vec::new();
    for (index, tokens) in columns.into_iter().enumerate() {
        let name = names[index].clone();
        let dtype = schema[index];
        let numeric = dtype.map_or_else(|| infer_numeric(&tokens), TextType::numeric);
        let values = BindingObject::deferred({
            let name = name.clone();
            move || {
                if let Some(dtype) = dtype {
                    for token in tokens.iter().flatten() {
                        crate::operation::check()?;
                        if !dtype.valid(token) {
                            return Err(invalid(format!(
                                "field {name:?}: token {token:?} violates its declared type"
                            )));
                        }
                    }
                }
                let values = CategoryValues::nullable(&name, tokens.iter().cloned())?;
                Ok(BindingObject::text(values, numeric, dtype))
            }
        });
        fields.push(BindingField::new(
            header.then(|| RawKey::from(&name)),
            name,
            numeric,
            values,
        ));
    }
    Ok(BindingObject::table(rows, fields))
}

fn infer_numeric(tokens: &[Option<String>]) -> bool {
    let mut present = tokens
        .iter()
        .flatten()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .peekable();
    present.peek().is_some() && present.all(|value| value.parse::<f64>().is_ok())
}

pub(super) fn json<'a>(path: &Path) -> Result<BindingObject<'a>> {
    let source = std::fs::read_to_string(path)?;
    let raw: &RawValue = serde_json::from_str(&source).map_err(|error| json_error(&error))?;
    validate_json_members(raw, 0)?;
    json_value(raw, "value")
}

fn json_error(error: &serde_json::Error) -> crate::Error {
    invalid(format!("JSON: {error}"))
}

struct Members<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Members<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct MemberVisitor;
        impl<'de> Visitor<'de> for MemberVisitor {
            type Value = Members<'de>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("unique named JSON members")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                let mut seen = HashSet::new();
                let mut values = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, &RawValue>()? {
                    if !seen.insert(key.clone()) {
                        return Err(serde::de::Error::custom(format!(
                            "duplicate JSON member {key:?}"
                        )));
                    }
                    values.push((key, value));
                }
                Ok(Members(values))
            }
        }
        deserializer.deserialize_map(MemberVisitor)
    }
}

fn validate_json_members(raw: &RawValue, depth: usize) -> Result<()> {
    // Match the supported text parser's actual nesting limit.
    if depth >= 128 {
        return Err(invalid("JSON structure exceeds parser nesting capacity"));
    }
    crate::operation::check()?;
    if raw.get().starts_with('{') {
        let members: Members<'_> =
            serde_json::from_str(raw.get()).map_err(|error| json_error(&error))?;
        for (_, member) in members.0 {
            validate_json_members(member, depth + 1)?;
        }
    } else if raw.get().starts_with('[') {
        let values: Vec<&RawValue> =
            serde_json::from_str(raw.get()).map_err(|error| json_error(&error))?;
        for value in values {
            validate_json_members(value, depth + 1)?;
        }
    }
    Ok(())
}

fn json_value<'a>(raw: &RawValue, name: &str) -> Result<BindingObject<'a>> {
    if raw.get().starts_with('{') {
        let members: Members<'_> =
            serde_json::from_str(raw.get()).map_err(|error| json_error(&error))?;
        let values = members
            .0
            .into_iter()
            .map(|(key, value)| {
                let name = key.clone();
                let raw = RawValue::from_string(value.get().to_owned())
                    .map_err(|error| json_error(&error))?;
                let value = BindingObject::deferred(move || json_value(&raw, &name));
                Ok((RawKey::from(key), value))
            })
            .collect::<Result<Vec<_>>>()?;
        return Ok(BindingObject::members(values));
    }
    let rows: Vec<&RawValue> =
        serde_json::from_str(raw.get()).map_err(|error| json_error(&error))?;
    if rows
        .first()
        .is_some_and(|value| value.get().starts_with('['))
    {
        let first_row: Vec<&RawValue> =
            serde_json::from_str(rows[0].get()).map_err(|error| json_error(&error))?;
        if first_row
            .first()
            .is_some_and(|value| value.get().starts_with('['))
        {
            return json_rgba8(&rows);
        }
        let mut width = None;
        let mut flat = Vec::new();
        let mut negative_zero = Vec::new();
        for row in &rows {
            crate::operation::checkpoint()?;
            let row: Vec<&RawValue> =
                serde_json::from_str(row.get()).map_err(|error| json_error(&error))?;
            if width
                .replace(row.len())
                .is_some_and(|width| width != row.len())
            {
                return Err(invalid("JSON rectangle has inconsistent row lengths"));
            }
            for value in row {
                if value.get() == "-0" {
                    negative_zero.push(flat.len());
                }
                flat.push(json_scalar(value)?);
            }
        }
        return rectangle(
            rows.len(),
            width.unwrap_or(0),
            &flat,
            false,
            None,
            &negative_zero,
        );
    }
    let negative_zero = rows
        .iter()
        .enumerate()
        .filter_map(|(index, value)| (value.get() == "-0").then_some(index))
        .collect();
    let values = crate::data::source::collect_source(rows.into_iter().map(json_scalar))?;
    let numeric = logical_numeric(&values);
    let dtype = if numeric {
        BindingColumnType::Numeric
    } else {
        BindingColumnType::Keys
    };
    RawKeyValues::nullable(name, values)
        .map(|values| BindingObject::keys_with_integer_zero(values, dtype, negative_zero))
}

fn json_rgba8<'a>(rows: &[&RawValue]) -> Result<BindingObject<'a>> {
    let height = rows.len();
    let mut width: Option<usize> = None;
    let mut bytes = Vec::new();
    for (row_idx, row) in rows.iter().enumerate() {
        crate::operation::checkpoint()?;
        let cols: Vec<&RawValue> =
            serde_json::from_str(row.get()).map_err(|error| json_error(&error))?;
        if let Some(expected) = width.replace(cols.len()) {
            if expected != cols.len() {
                return Err(invalid(format!(
                    "JSON RGBA8 row {row_idx} has inconsistent width {}; expected {expected}",
                    cols.len(),
                )));
            }
        }
        if bytes.is_empty() && !cols.is_empty() {
            let total = height
                .checked_mul(cols.len())
                .and_then(|n| n.checked_mul(4))
                .ok_or_else(|| invalid("JSON RGBA8 pixel grid size overflow"))?;
            crate::data::source::reserve_source(&mut bytes, total)?;
        }
        for (col_idx, px) in cols.iter().enumerate() {
            if !px.get().starts_with('[') {
                return Err(invalid(format!(
                    "JSON RGBA8 pixel at row {row_idx}, col {col_idx} must be a 4-byte array"
                )));
            }
            let channels: Vec<&RawValue> =
                serde_json::from_str(px.get()).map_err(|error| json_error(&error))?;
            if channels.len() != 4 {
                return Err(invalid(format!(
                    "JSON RGBA8 pixel at row {row_idx}, col {col_idx} must have 4 channels; got {}",
                    channels.len()
                )));
            }
            for ch in channels {
                let text = ch.get();
                if text.starts_with('-')
                    || text.contains(['.', 'e', 'E'])
                    || !text.bytes().all(|b| b.is_ascii_digit())
                    || text.is_empty()
                {
                    return Err(invalid(format!(
                        "JSON RGBA8 channel at row {row_idx}, col {col_idx} must be an integer in 0..=255; got {text}"
                    )));
                }
                let byte = text.parse::<u8>().map_err(|_| {
                    invalid(format!(
                        "JSON RGBA8 channel at row {row_idx}, col {col_idx} out of range 0..=255; got {text}"
                    ))
                })?;
                bytes.push(byte);
            }
        }
    }
    BindingObject::rgba8(width.unwrap_or(0), height, bytes)
}

fn json_scalar(value: &RawValue) -> Result<Option<RawKey>> {
    let text = value.get();
    let key = match text {
        "null" => return Ok(None),
        "true" => RawKey::Boolean(true),
        "false" => RawKey::Boolean(false),
        text if text.starts_with('"') => {
            RawKey::String(serde_json::from_str(text).map_err(|error| json_error(&error))?)
        }
        text if text.starts_with(['-', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9']) => {
            if text.contains(['.', 'e', 'E']) {
                let value = text
                    .parse::<f64>()
                    .map_err(|_| invalid("invalid JSON number"))?;
                if !value.is_finite() {
                    return Err(invalid("JSON number exceeds binary64 numeric range"));
                }
                RawKey::Float(value)
            } else {
                RawKey::Integer(decode_integer(text)?)
            }
        }
        _ => return Err(invalid("JSON vectors require scalar members and null")),
    };
    Ok(Some(key))
}

pub(super) fn logical_numeric(values: &[Option<RawKey>]) -> bool {
    values.iter().flatten().next().is_some()
        && values
            .iter()
            .flatten()
            .all(|key| matches!(key, RawKey::Float(_) | RawKey::Integer(_)))
}

pub(super) fn rectangle<'a>(
    rows: usize,
    columns: usize,
    values: &[Option<RawKey>],
    fortran: bool,
    numeric: Option<bool>,
    negative_zero: &[usize],
) -> Result<BindingObject<'a>> {
    if rows.checked_mul(columns) != Some(values.len()) {
        return Err(invalid("rectangular data shape and length disagree"));
    }
    let mut fields = Vec::new();
    for col in 0..columns {
        crate::operation::checkpoint()?;
        let source_index = |row| {
            if fortran {
                col * rows + row
            } else {
                row * columns + col
            }
        };
        let column = crate::data::source::collect_source(
            (0..rows).map(|row| Ok(values[source_index(row)].clone())),
        )?;
        let local_zero = if negative_zero.is_empty() {
            Vec::new()
        } else {
            (0..rows)
                .filter(|&row| negative_zero.binary_search(&source_index(row)).is_ok())
                .collect()
        };
        let name = format!("Column {col}");
        let numeric = numeric.unwrap_or_else(|| logical_numeric(&column));
        let values = RawKeyValues::nullable(&name, column)?;
        fields.push(BindingField::new(
            None,
            name,
            numeric,
            BindingObject::keys_with_integer_zero(
                values,
                if numeric {
                    BindingColumnType::Numeric
                } else {
                    BindingColumnType::Keys
                },
                local_zero,
            ),
        ));
    }
    Ok(BindingObject::table(rows, fields))
}
