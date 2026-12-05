use std::{collections::HashSet, path::Path};

use serde::{
    de::{MapAccess, Visitor},
    Deserialize, Deserializer,
};
use serde_json::value::RawValue;

use crate::{
    data::{RawKey, RawKeyValues},
    CategoryValues, Result,
};

use super::super::{
    bindings::{BindingColumnType, BindingField, BindingObject},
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

#[expect(
    clippy::too_many_lines,
    reason = "one complete text table read, preserving raw tokens and options"
)]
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
    let require_field = |name: &str| -> Result<usize> {
        let matching = names
            .iter()
            .enumerate()
            .filter_map(|(index, value)| (header && value == name).then_some(index))
            .collect::<Vec<_>>();
        match matching.as_slice() {
            [index] => Ok(*index),
            _ => Err(invalid(format!(
                "text reading option requires a unique original header {name:?}"
            ))),
        }
    };
    let mut schema = vec![None; width];
    for (name, kind) in &options.schema {
        schema[require_field(name)?] = Some(TextType::parse(kind)?);
    }
    let mut nulls = vec![&[][..]; width];
    match &options.null_values {
        NullValues::None => {}
        NullValues::All(values) => nulls.fill(values),
        NullValues::Fields(fields) => {
            for (name, values) in fields {
                nulls[require_field(name)?] = values;
            }
        }
    }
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
                Ok(BindingObject::text(
                    values,
                    numeric,
                    matches!(dtype, Some(TextType::F32)),
                ))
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

#[derive(Clone, Copy)]
enum TextType {
    String,
    Boolean,
    F32,
    F64,
    Signed(u32),
    Unsigned(u32),
}
impl TextType {
    fn parse(value: &str) -> Result<Self> {
        Ok(match value {
            "string" => Self::String,
            "bool" => Self::Boolean,
            "f32" => Self::F32,
            "f64" => Self::F64,
            "i8" => Self::Signed(8),
            "i16" => Self::Signed(16),
            "i32" => Self::Signed(32),
            "i64" => Self::Signed(64),
            "i128" => Self::Signed(128),
            "u8" => Self::Unsigned(8),
            "u16" => Self::Unsigned(16),
            "u32" => Self::Unsigned(32),
            "u64" => Self::Unsigned(64),
            "u128" => Self::Unsigned(128),
            _ => return Err(invalid(format!("unsupported text dtype {value:?}"))),
        })
    }

    fn numeric(self) -> bool {
        !matches!(self, Self::String | Self::Boolean)
    }

    fn valid(self, token: &str) -> bool {
        let token = token.trim();
        if token.is_empty() || matches!(self, Self::String) {
            return true;
        }
        match self {
            Self::String => true,
            Self::Boolean => {
                token.eq_ignore_ascii_case("true") || token.eq_ignore_ascii_case("false")
            }
            Self::F32 => token.parse::<f32>().is_ok(),
            Self::F64 => token.parse::<f64>().is_ok(),
            Self::Signed(bits) => token.parse::<i128>().is_ok_and(|value| {
                bits == 128 || (-1_i128 << (bits - 1)..1_i128 << (bits - 1)).contains(&value)
            }),
            Self::Unsigned(bits) => token
                .parse::<u128>()
                .is_ok_and(|value| bits == 128 || value < 1_u128 << bits),
        }
    }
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
