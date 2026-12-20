//! Matrix axis declarations follow typed keys through column rediscovery.
use crate::{
    builder::{matrix_units::MatrixUnits, PlotDescription},
    data::RawKey,
    recipe::{
        capture::portable_key,
        codec::{array_items, field, invalid, Codec, Encode},
        schema::{self as grammar, Schema},
        units::{
            decode_target, decode_unit, encode_target, encode_unit, target_schema, unit_schema,
        },
    },
    units::Equivalency,
    Result,
};
use toml_edit::{Array, InlineTable, Item, Value};

pub(super) const FIELD: &str = "matrix_units";
const FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<RawKey>("variable"),
    grammar::custom("source_unit", false, unit_schema),
    grammar::custom("target_unit", false, target_schema),
    grammar::optional::<Equivalency>("equivalency"),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::record(ctx, FIELDS))
}

pub(super) fn read(item: Option<&Item>) -> Result<Vec<(RawKey, MatrixUnits)>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let mut seen = std::collections::HashSet::new();
    crate::data::source::collect_source(array_items(item)?.enumerate().map(|(i, entry)| {
        let record = grammar::record_fields(entry, FIELDS)?;
        let key: RawKey = field(record, "variable", None)?;
        portable_key(&key)?;
        if !seen.insert(key.clone()) {
            return Err(invalid(format!("{FIELD}[{i}]: duplicate variable {key:?}")));
        }
        let source = record.get("source_unit").map(decode_unit).transpose()?;
        let target = record.get("target_unit").map(decode_target).transpose()?;
        let equivalency = record
            .get("equivalency")
            .map(|v| Equivalency::decode(v, None))
            .transpose()?;
        if equivalency.is_some()
            && target
                .as_ref()
                .and_then(crate::units::UnitTarget::fixed_unit)
                .is_none()
        {
            return Err(invalid(format!(
                "{FIELD}[{i}]: equivalency requires a fixed target_unit"
            )));
        }
        if source.is_none() && target.is_none() {
            return Err(invalid(format!(
                "{FIELD}[{i}]: expected source_unit or target_unit"
            )));
        }
        Ok((
            key,
            MatrixUnits {
                source,
                target,
                equivalency,
                effective: None,
            },
        ))
    }))
}

pub(super) fn capture(source: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    let Some(grid) = source.matrix_variables() else {
        return Ok(());
    };
    let mut entries = Array::new();
    for variable in grid.variables() {
        let Some(units) = source.payload.matrix_units.get(&variable.key) else {
            continue;
        };
        let mut entry = InlineTable::new();
        entry.insert("variable", portable_key(&variable.key)?);
        if let Some(unit) = &units.source {
            entry.insert("source_unit", encode_unit(unit)?);
        }
        if let Some(target) = &units.target {
            entry.insert("target_unit", encode_target(target)?);
        }
        if let Some(relation) = units.equivalency {
            entry.insert("equivalency", relation.encode());
        }
        entries.push(Value::InlineTable(entry));
    }
    if !entries.is_empty() {
        fields.insert(FIELD, entries.into());
    }
    Ok(())
}
