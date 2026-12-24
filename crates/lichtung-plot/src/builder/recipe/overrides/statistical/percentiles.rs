//! Portable percentile configuration and unambiguous at/count readback.
use super::{grammar, invalid, str_field, table, InlineTable, Item, Result, Schema, Value};
use crate::{
    recipe::codec::{field as codec_field, Encode},
    stats::{PercentileField, Stat, MAX_PERCENTILES},
};

pub(super) fn schema(_ctx: &mut Schema) -> serde_json::Value {
    let percentile = serde_json::json!({"type":"number","minimum":0,"maximum":100});
    let at = grammar::with(
        grammar::array(percentile),
        serde_json::json!({
            "minItems": 1,
            "maxItems": MAX_PERCENTILES,
            "uniqueItems": true,
        }),
    );
    let count = serde_json::json!({
        "type": "integer",
        "minimum": 2,
        "maximum": MAX_PERCENTILES,
    });
    grammar::one_of([
        grammar::object(
            [("kind", grammar::literal("percentiles")), ("at", at)],
            &["kind", "at"],
        ),
        grammar::object(
            [("kind", grammar::literal("percentiles")), ("count", count)],
            &["kind", "count"],
        ),
    ])
}

pub(super) fn encode(stat: &Stat, fields: &mut InlineTable) {
    if let Some(at) = stat.get_at() {
        fields.insert("at", Value::Array(at.iter().map(Encode::encode).collect()));
    } else if let Some(count) = stat.get_count() {
        fields.insert("count", count.encode());
    }
}

pub(super) fn decode(item: &Item) -> Result<Stat> {
    let fields = table(item, &["kind", "at", "count"])?;
    match (fields.get("at"), fields.get("count")) {
        (Some(_), Some(_)) => Err(invalid("percentiles accepts exactly one of at or count")),
        (Some(_), None) => {
            let at: Vec<f64> = codec_field(fields, "at", None)?;
            Stat::percentiles(at)
        }
        (None, Some(_)) => {
            let count: usize = codec_field(fields, "count", None)?;
            Stat::percentiles_count(count)
        }
        (None, None) => Err(invalid("percentiles requires at or count")),
    }
}

pub(super) fn selection(item: &Item, family: &str) -> Result<PercentileField> {
    let fields = table(item, &["kind", "field"])?;
    if family != "percentiles" {
        return Err(invalid(
            "after_stat output family does not match the layer's stat",
        ));
    }
    let name = str_field(fields, "field")?;
    PercentileField::from_name(name)
        .ok_or_else(|| invalid(format!("unknown percentiles field {name:?}")))
}
