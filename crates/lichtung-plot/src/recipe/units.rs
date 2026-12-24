//! Portable unit declarations use the native registry snapshot. Only the
//! dependency closure is written; replay never consults an ambient registry.
use super::{
    codec::{array_items, field, invalid, optional_at, table},
    schema::{self as grammar, Schema},
};
use crate::{
    units::{Unit, UnitTarget, UnitTargetDomain},
    Result,
};
use serde_json::{json, Value as Json};
use toml_edit::{InlineTable, Item, Value};

fn kind_schema(_: &mut Schema) -> Json {
    grammar::choices(&[
        "ordinary",
        "temperature",
        "temperature_difference",
        "temperature_unspecified",
        "frequency",
        "activity",
        "energy",
        "torque",
        "absorbed_dose",
        "equivalent_dose",
        "power",
        "apparent_power",
        "action",
        "catalytic_activity",
        "entropy",
        "exposure",
        "heart_rate",
        "linear_mass_density",
        "luminance",
        "magnetic_moment",
        "magnetomotive_force",
        "membrane_flux",
        "molar_entropy",
        "permeability",
        "radiant_exposure",
        "reduced_electric_field",
        "sedimentation_coefficient",
        "specific_length",
        "strain",
        "volume_flow_rate",
        "wavenumber",
    ])
}
const DEFINITION: &[grammar::Field] = &[
    grammar::mandatory::<String>("name"),
    grammar::mandatory::<Vec<String>>("aliases"),
    grammar::mandatory::<bool>("prefixes"),
    grammar::custom(
        "magnitude_bits",
        true,
        |_| json!({"type":"integer","minimum":1,"maximum":0x7fef_ffff_ffff_ffff_i64}),
    ),
    grammar::mandatory::<String>("expression"),
    grammar::custom("kind", false, kind_schema),
];
const SNAPSHOT: &[grammar::Field] = &[
    grammar::mandatory::<String>("profile"),
    grammar::custom("definitions", true, |ctx| {
        grammar::array(grammar::record(ctx, DEFINITION))
    }),
];
fn syntax_schema(_: &mut Schema) -> Json {
    grammar::choices(&["scientific", "ucum"])
}

// The linear reference shares the owning declaration's registry closure.
// A nested level, a multiplier or an arbitrary log base cannot be supplied.
const REFERENCE: &[grammar::Field] = &[
    grammar::custom(
        "bits",
        true,
        |_| json!({"type":"string","pattern":"^[0-9a-f]{16}$"}),
    ),
    grammar::mandatory::<String>("expression"),
    grammar::custom("syntax", true, syntax_schema),
    grammar::custom("kind", false, kind_schema),
];
const LOGARITHM: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| {
        grammar::choices(&[
            "power",
            "amplitude",
            "ratio",
            "frequency_ratio",
            "rms_sound_pressure",
            "rms_voltage",
            "electric_field_strength",
        ])
    }),
    grammar::custom("reference", false, |ctx| grammar::record(ctx, REFERENCE)),
];
const UNIT: &[grammar::Field] = &[
    grammar::mandatory::<String>("expression"),
    grammar::custom("syntax", true, syntax_schema),
    grammar::custom("logarithm", false, |ctx| grammar::record(ctx, LOGARITHM)),
    grammar::custom("kind", false, kind_schema),
    grammar::custom("scope", true, |ctx| grammar::record(ctx, SNAPSHOT)),
];
pub(crate) fn unit_schema(ctx: &mut Schema) -> Json {
    ctx.named("ScientificUnit", |ctx| {
        grammar::any_of([ctx.reference::<String>(), grammar::record(ctx, UNIT)])
    })
}
pub(crate) fn target_schema(ctx: &mut Schema) -> Json {
    ctx.named("UnitTarget", |ctx| {
        grammar::any_of([
            unit_schema(ctx),
            grammar::object(
                [("automatic", grammar::choices(&["visible", "training"]))],
                &["automatic"],
            ),
        ])
    })
}

fn definition(item: &Item) -> Result<Json> {
    let record = grammar::record_fields(item, DEFINITION)?;
    Ok(json!({
        "name": field::<String>(record,"name",None)?,
        "aliases": field::<Vec<String>>(record,"aliases",None)?,
        "prefixes": field::<bool>(record,"prefixes",None)?,
        "magnitude_bits": record.get("magnitude_bits").and_then(Item::as_integer).ok_or_else(||invalid("missing integer magnitude_bits"))?,
        "expression": field::<String>(record,"expression",None)?,
        "kind": optional_at::<String>(record,"definition","kind")?,
    }))
}

fn reference(item: &Item) -> Result<Json> {
    let record = grammar::record_fields(item, REFERENCE)?;
    Ok(json!({
        "bits": field::<String>(record, "bits", None)?,
        "expression": field::<String>(record, "expression", None)?,
        "syntax": field::<String>(record, "syntax", None)?,
        "kind": optional_at::<String>(record, "reference", "kind")?,
    }))
}

fn logarithm(item: &Item) -> Result<Json> {
    let record = grammar::record_fields(item, LOGARITHM)?;
    Ok(json!({
        "kind": field::<String>(record, "kind", None)?,
        "reference": record.get("reference").map(reference).transpose()?,
    }))
}

pub(crate) fn decode_unit(item: &Item) -> Result<Unit> {
    if let Some(text) = item.as_str() {
        return Unit::parse(text);
    }
    let record = grammar::record_fields(item, UNIT)?;
    let scope = grammar::record_fields(
        record
            .get("scope")
            .ok_or_else(|| invalid("missing unit scope"))?,
        SNAPSHOT,
    )?;
    let definitions = array_items(
        scope
            .get("definitions")
            .ok_or_else(|| invalid("missing unit definitions"))?,
    )?
    .enumerate()
    .map(|(i, item)| {
        crate::operation::check()?;
        definition(item).map_err(|e| e.with_prefix(&format!("definitions[{i}]")))
    })
    .collect::<Result<Vec<_>>>()?;
    serde_json::from_value(json!({
        "expression": field::<String>(record,"expression",None)?,
        "syntax": field::<String>(record,"syntax",None)?,
        "kind": optional_at::<String>(record,"unit","kind")?,
        "logarithm": record.get("logarithm").map(logarithm).transpose()?,
        "scope": { "profile": field::<String>(scope,"profile",None)?, "definitions": definitions },
    }))
    .map_err(|e| invalid(format!("invalid scientific unit: {e}")))
}

pub(crate) fn decode_target(item: &Item) -> Result<UnitTarget> {
    if item.get("automatic").is_some() {
        let fields = table(item, &["automatic"])?;
        return match field::<String>(fields, "automatic", None)?.as_str() {
            "visible" => Ok(UnitTarget::Automatic(UnitTargetDomain::Visible)),
            "training" => Ok(UnitTarget::automatic()),
            _ => Err(invalid("automatic unit domain must be training or visible")),
        };
    }
    decode_unit(item).map(UnitTarget::Fixed)
}

// The encoder visits the fixed-shape, typed native snapshot. The reader
// above checks each record before descending into untrusted TOML.
fn portable(value: Json, check: fn() -> Result<()>) -> Result<Value> {
    match value {
        Json::String(s) => Ok(Value::from(s)),
        Json::Bool(b) => Ok(Value::from(b)),
        Json::Number(n) => n
            .as_i64()
            .map(Value::from)
            .ok_or_else(|| invalid("unit magnitude out of range")),
        Json::Array(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                check()?;
                array.push(portable(item, check)?);
            }
            Ok(array.into())
        }
        Json::Object(fields) => {
            let mut table = InlineTable::new();
            for (name, item) in fields {
                if !item.is_null() {
                    table.insert(&name, portable(item, check)?);
                }
            }
            Ok(table.into())
        }
        Json::Null => Err(invalid("null scientific declaration")),
    }
}

// Layout coordinates have an infallible codec. Native unit snapshots contain
// only bounded records and positive finite magnitudes whose bits fit i64.
// The enclosing writer handles cancellation between coordinates.
pub(crate) fn coordinate_unit(unit: &Unit) -> Value {
    portable(
        serde_json::to_value(unit).expect("native unit declaration"),
        || Ok(()),
    )
    .expect("validated unit declaration")
}

pub(crate) fn encode_unit(unit: &Unit) -> Result<Value> {
    portable(
        serde_json::to_value(unit).map_err(|e| invalid(format!("invalid unit: {e}")))?,
        crate::operation::check,
    )
}

pub(crate) fn encode_target(target: &UnitTarget) -> Result<Value> {
    match target {
        UnitTarget::Fixed(unit) => encode_unit(unit),
        UnitTarget::Automatic(_) => portable(
            serde_json::to_value(target).map_err(|e| invalid(format!("invalid target: {e}")))?,
            crate::operation::check,
        ),
    }
}
