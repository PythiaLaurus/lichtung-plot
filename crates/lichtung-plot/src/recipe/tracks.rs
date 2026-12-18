//! Sparse track declarations. Grid allocations are never serialized.

use super::{
    codec::{array_items, field, invalid, table, Codec, Encode},
    schema::{self, Schema},
};
use crate::{
    canvas::TrackDeclarations,
    layout::{TrackSize, TrackSizeKind},
    Result,
};
use toml_edit::{InlineTable, Item, TableLike, Value};

impl Encode for TrackSize {
    fn encode(&self) -> Value {
        let mut t = InlineTable::new();
        match self.kind() {
            TrackSizeKind::Natural => return "natural".into(),
            TrackSizeKind::Fixed(px) => {
                t.insert("fixed_px", px.encode());
            }
            TrackSizeKind::Weight(value) => {
                t.insert("weight", value.encode());
            }
            TrackSizeKind::MinMax { minimum, maximum } => {
                t.insert("min_px", minimum.encode());
                t.insert("max_px", maximum.encode());
            }
            TrackSizeKind::Aspect {
                opposite_index,
                width_per_height,
            } => {
                t.insert("opposite_index", opposite_index.encode());
                t.insert("width_per_height", width_per_height.encode());
            }
        }
        t.into()
    }
}

impl Codec for TrackSize {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let pixels = serde_json::json!({"type":"number","minimum":0});
        let positive = serde_json::json!({"type":"number","exclusiveMinimum":0});
        schema::one_of([
            schema::literal("natural"),
            schema::object([("fixed_px", pixels.clone())], &["fixed_px"]),
            schema::object([("weight", positive.clone())], &["weight"]),
            schema::object(
                [("min_px", pixels.clone()), ("max_px", pixels)],
                &["min_px", "max_px"],
            ),
            schema::object(
                [
                    ("opposite_index", ctx.reference::<usize>()),
                    ("width_per_height", positive),
                ],
                &["opposite_index", "width_per_height"],
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("natural") {
            return Ok(Self::natural());
        }
        if item.get("fixed_px").is_some() {
            return Self::fixed(field(table(item, &["fixed_px"])?, "fixed_px", None)?);
        }
        if item.get("weight").is_some() {
            return Self::weight(field(table(item, &["weight"])?, "weight", None)?);
        }
        if item.get("min_px").is_some() || item.get("max_px").is_some() {
            let t = table(item, &["min_px", "max_px"])?;
            return Self::minmax(field(t, "min_px", None)?, field(t, "max_px", None)?);
        }
        let t = table(item, &["opposite_index", "width_per_height"])?;
        Self::aspect(
            field(t, "opposite_index", None)?,
            field(t, "width_per_height", None)?,
        )
    }
}

const ENTRY: &[schema::Field] = &[
    schema::mandatory::<usize>("index"),
    schema::mandatory::<TrackSize>("size"),
];

pub(crate) fn list(ctx: &mut Schema) -> serde_json::Value {
    schema::array(schema::record(ctx, ENTRY))
}

pub(crate) fn table_list(ctx: &mut Schema) -> serde_json::Value {
    let mut entry = schema::record(ctx, ENTRY);
    let size = schema::with(
        ctx.reference::<TrackSize>(),
        serde_json::json!({"not":{"type":"object","required":["opposite_index"]}}),
    );
    schema::declare_property(&mut entry, "size", size);
    schema::array(entry)
}

pub(crate) fn capture(
    fields: &mut InlineTable,
    name: &str,
    tracks: &TrackDeclarations,
) -> Result<()> {
    if !tracks.is_empty() {
        let mut values = toml_edit::Array::new();
        for (index, size) in tracks.entries() {
            crate::operation::check()?;
            let mut entry = InlineTable::new();
            entry.insert("index", index.encode());
            entry.insert("size", size.encode());
            values.push(entry);
        }
        fields.insert(name, values.into());
    }
    Ok(())
}

pub(crate) fn read(fields: &dyn TableLike, name: &str) -> Result<Vec<(usize, TrackSize)>> {
    let Some(items) = fields.get(name) else {
        return Ok(Vec::new());
    };
    let decode = |item: &Item| -> Result<(usize, TrackSize)> {
        let t = schema::record_fields(item, ENTRY)?;
        Ok((field(t, "index", None)?, field(t, "size", None)?))
    };
    let entries = array_items(items).map_err(|e| e.with_prefix(name))?;
    let mut tracks = crate::data::source::collect_source(
        entries
            .enumerate()
            .map(|(i, item)| decode(item).map_err(|e| e.with_prefix(&format!("{name}[{i}]")))),
    )?;
    // Apply in ascending order so a descending input does not repeatedly
    // shift the entire sparse declaration vector.
    tracks.sort_unstable_by_key(|&(index, _)| index);
    if let Some(pair) = tracks.windows(2).find(|p| p[0].0 == p[1].0) {
        return Err(invalid(format!(
            "{name}: duplicate track index {}",
            pair[0].0
        )));
    }
    Ok(tracks)
}
