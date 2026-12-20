//! Per-coordinate references, separate from the data bindings and the
//! receiving axis policy. A missing key means a pending bare coordinate.
use crate::{
    elements::{
        measurements::{Coordinates, Pair, References},
        GuideSpec,
    },
    recipe::{
        codec::{invalid, table},
        schema::{self, Schema},
        units::{decode_unit, encode_unit, unit_schema},
    },
    Result,
};
use toml_edit::{InlineTable, Item, Value};

const KEYS: [&str; 8] = [
    "x", "y", "end_x", "end_y", "at_x", "at_y", "clip_x", "clip_y",
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("ElementCoordinateUnits", |ctx| {
        schema::object(KEYS.map(|key| (key, unit_schema(ctx))), &[])
    })
}

pub(super) fn write(
    fields: &mut InlineTable,
    units: &Coordinates,
    at: &Pair,
    clip: &Pair,
) -> Result<()> {
    let mut table = InlineTable::new();
    for (key, unit) in KEYS
        .into_iter()
        .zip([&units.start, &units.end, at, clip].into_iter().flatten())
    {
        if let Some(unit) = unit {
            table.insert(key, encode_unit(unit)?);
        }
    }
    if !table.is_empty() {
        fields.insert("coordinate_units", Value::from(table));
    }
    Ok(())
}

pub(super) fn read(item: &Item) -> Result<References> {
    let fields = table(item, &KEYS)?;
    if fields.is_empty() {
        return Err(invalid("empty coordinate_units"));
    }
    let get = |key| {
        fields
            .get(key)
            .map(decode_unit)
            .transpose()
            .map_err(|e| e.with_prefix(key))
    };
    Ok(References {
        geometry: Coordinates {
            start: [get("x")?, get("y")?],
            end: [get("end_x")?, get("end_y")?],
        },
        at: [get("at_x")?, get("at_y")?],
        clip: [get("clip_x")?, get("clip_y")?],
    })
}

pub(super) fn guide(item: Option<&Item>) -> Result<Coordinates> {
    let Some(item) = item else {
        return Ok(Coordinates::default());
    };
    let refs = read(item)?;
    if refs.at != [None, None] || refs.clip != [None, None] {
        return Err(invalid("anchor or clip units cannot qualify a guide value"));
    }
    Ok(refs.geometry)
}

pub(super) fn restore(guide: &mut GuideSpec, units: Coordinates) -> Result<()> {
    for i in 0..2 {
        let used = guide.anchors(i == 0).is_some();
        if (!used && units.start[i].is_some())
            || ((!used || !guide.uses_end()) && units.end[i].is_some())
        {
            return Err(invalid("unit for an absent guide coordinate"));
        }
    }
    guide.references = units;
    Ok(())
}

pub(super) fn layer_clip(item: Option<&Item>) -> Result<Pair> {
    let Some(item) = item else {
        return Ok([None, None]);
    };
    let refs = read(item)?;
    if refs.at != [None, None] || refs.geometry != Coordinates::default() {
        return Err(invalid("only clip units can be attached to a layer"));
    }
    Ok(refs.clip)
}
