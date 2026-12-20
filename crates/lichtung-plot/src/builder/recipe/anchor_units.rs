//! Per-coordinate references, separate from the data bindings and the
//! receiving axis policy. A missing key means a pending bare coordinate.
use crate::{
    elements::{
        measurements::{Coordinates, LayerReferences, Pair, References, Relations},
        GuideSpec,
    },
    recipe::{
        codec::{invalid, table, Codec, Encode},
        schema::{self, Schema},
        units::{decode_unit, encode_unit, unit_schema},
    },
    units::Equivalency,
    Result,
};
use toml_edit::{InlineTable, Item, Value};

const RELATIONS: [&str; 2] = ["x_equivalency", "y_equivalency"];
const AT_RELATIONS: [&str; 2] = ["at_x_equivalency", "at_y_equivalency"];
const CLIP_RELATIONS: [&str; 2] = ["clip_x_equivalency", "clip_y_equivalency"];
const KEYS: [&str; 14] = [
    "x",
    "y",
    "end_x",
    "end_y",
    "at_x",
    "at_y",
    "clip_x",
    "clip_y",
    RELATIONS[0],
    RELATIONS[1],
    AT_RELATIONS[0],
    AT_RELATIONS[1],
    CLIP_RELATIONS[0],
    CLIP_RELATIONS[1],
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("ElementCoordinateUnits", |ctx| {
        schema::object(
            KEYS.map(|key| {
                (
                    key,
                    if key.ends_with("_equivalency") {
                        Equivalency::schema(ctx)
                    } else {
                        unit_schema(ctx)
                    },
                )
            }),
            &[],
        )
    })
}

pub(super) fn write(
    fields: &mut InlineTable,
    units: &Coordinates,
    at: (&Pair, Relations),
    clip: (&Pair, Relations),
) -> Result<()> {
    let mut table = InlineTable::new();
    for (key, unit) in KEYS.into_iter().zip(
        [&units.start, &units.end, at.0, clip.0]
            .into_iter()
            .flatten(),
    ) {
        if let Some(unit) = unit {
            table.insert(key, encode_unit(unit)?);
        }
    }
    for (keys, relations) in [
        (RELATIONS, units.relations),
        (AT_RELATIONS, at.1),
        (CLIP_RELATIONS, clip.1),
    ] {
        for (key, relation) in keys.into_iter().zip(relations) {
            if let Some(relation) = relation {
                table.insert(key, relation.encode());
            }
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
    let relation = |key: &str| {
        fields
            .get(key)
            .map(|v| Equivalency::decode(v, None))
            .transpose()
    };
    let refs = References {
        geometry: Coordinates {
            relations: [relation(RELATIONS[0])?, relation(RELATIONS[1])?],
            start: [get("x")?, get("y")?],
            end: [get("end_x")?, get("end_y")?],
        },
        at: [get("at_x")?, get("at_y")?],
        at_relations: [relation(AT_RELATIONS[0])?, relation(AT_RELATIONS[1])?],
        clip_relations: [relation(CLIP_RELATIONS[0])?, relation(CLIP_RELATIONS[1])?],
        clip: [get("clip_x")?, get("clip_y")?],
    };
    for (units, relations) in [
        (&refs.at, refs.at_relations),
        (&refs.clip, refs.clip_relations),
    ] {
        if units
            .iter()
            .zip(relations)
            .any(|(u, r)| u.is_none() && r.is_some())
        {
            return Err(invalid(
                "coordinate equivalency requires an anchor or clip unit",
            ));
        }
    }
    Ok(refs)
}

pub(super) fn guide(item: Option<&Item>) -> Result<Coordinates> {
    let Some(item) = item else {
        return Ok(Coordinates::default());
    };
    let refs = read(item)?;
    if refs.at != [None, None]
        || refs.clip != [None, None]
        || refs.at_relations != [None; 2]
        || refs.clip_relations != [None; 2]
    {
        return Err(invalid("anchor or clip units cannot qualify a guide value"));
    }
    Ok(refs.geometry)
}

pub(super) fn restore(guide: &mut GuideSpec, units: Coordinates) -> Result<()> {
    for i in 0..2 {
        let used = guide.anchors(i == 0).is_some();
        if (!used && (units.start[i].is_some() || units.relations[i].is_some()))
            || ((!used || !guide.uses_end()) && units.end[i].is_some())
        {
            return Err(invalid("unit for an absent guide coordinate"));
        }
    }
    guide.references = units;
    Ok(())
}

pub(super) fn layer_clip(item: Option<&Item>) -> Result<LayerReferences> {
    let Some(item) = item else {
        return Ok(LayerReferences::default());
    };
    let refs = read(item)?;
    if refs.at != [None, None]
        || refs.at_relations != [None; 2]
        || refs.geometry.start != [None, None]
        || refs.geometry.end != [None, None]
    {
        return Err(invalid("only clip units can be attached to a layer"));
    }
    Ok(LayerReferences {
        clip: refs.clip,
        clip_relations: refs.clip_relations,
        relations: refs.geometry.relations,
    })
}
