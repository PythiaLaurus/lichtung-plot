//! Full recipes retain the producer, output family and scale of each selection.

use super::{
    array_items, decode_size_scale, encode_size_scale, grammar, invalid, size_scale_schema,
    str_field, table, Array, Element, InlineTable, Item, Result, Schema, Value,
};
use crate::{
    data::DataRole,
    elements::after_stat,
    stats::{CountPointsField, Stat, StatField},
};

pub(super) fn declaration_schema() -> serde_json::Value {
    grammar::one_of([
        grammar::object(
            [
                ("kind", grammar::literal("count_points")),
                ("missing", grammar::choices(&["error", "omit_null"])),
            ],
            &["kind"],
        ),
        grammar::object([("kind", grammar::literal("unique_rows"))], &["kind"]),
    ])
}

pub(super) fn mapping_schema(ctx: &mut Schema) -> serde_json::Value {
    let selection = grammar::one_of([
        grammar::object(
            [
                ("kind", grammar::literal("count_points")),
                (
                    "field",
                    grammar::choices(&["x", "y", "hue", "group", "count", "weight_sum", "prop"]),
                ),
            ],
            &["kind", "field"],
        ),
        grammar::object(
            [
                ("kind", grammar::choices(&["count_points", "unique_rows"])),
                ("role", grammar::primitive("string")),
            ],
            &["kind", "role"],
        ),
    ]);
    grammar::array(grammar::one_of([
        grammar::object(
            [
                ("target", grammar::choices(&["x", "y", "lower", "upper"])),
                ("after_stat", selection.clone()),
            ],
            &["target", "after_stat"],
        ),
        grammar::object(
            [
                ("target", grammar::literal("point_size")),
                ("after_stat", selection),
                ("scale", size_scale_schema(ctx)),
            ],
            &["target", "after_stat", "scale"],
        ),
    ]))
}

pub(super) fn encode(stat: &Stat, path: &str) -> Result<Value> {
    let mut fields = InlineTable::new();
    let kind = stat.builtin_name().ok_or_else(|| {
        invalid(format!(
            "{path}.stat: a process-local statistical function cannot be exported in a portable recipe"
        ))
    })?;
    fields.insert("kind", Value::from(kind));
    if stat.omits_null() {
        fields.insert("missing", Value::from("omit_null"));
    }
    Ok(Value::from(fields))
}

pub(super) fn decode(item: &Item) -> Result<Stat> {
    let fields = table(item, &["kind", "missing"])?;
    match str_field(fields, "kind")? {
        "count_points" => match fields.get("missing").map(Item::as_str) {
            None | Some(Some("error")) => Ok(Stat::count_points()),
            Some(Some("omit_null")) => Stat::count_points().omit_null(),
            _ => Err(invalid("count_points.missing must be error or omit_null")),
        },
        "unique_rows" => {
            table(item, &["kind"])?;
            Ok(Stat::unique_rows())
        }
        kind => Err(invalid(format!("unknown statistical producer {kind:?}"))),
    }
}

pub(super) fn capture(element: &Element, stat: &Stat, encoded: &mut Value) -> Result<()> {
    let mut mappings = Array::new();
    for mapping in element.get_mappings() {
        let mut selection = InlineTable::new();
        let field = mapping
            .stat_field()
            .ok_or_else(|| invalid("expected an after_stat selection"))?;
        let kind = stat
            .builtin_name()
            .ok_or_else(|| invalid("non-portable statistical producer"))?;
        selection.insert("kind", Value::from(kind));
        let key = match field {
            StatField::CountPoints(_) => "field",
            StatField::Original(_) => "role",
            _ => return Err(invalid("incompatible statistical output family")),
        };
        selection.insert(key, Value::from(field.name()));
        let mut t = InlineTable::new();
        t.insert("target", Value::from(mapping.target().as_str()));
        t.insert("after_stat", Value::from(selection));
        if let Some(scale) = mapping.size_scale() {
            t.insert("scale", encode_size_scale(scale)?);
        }
        mappings.push(Value::from(t));
    }
    if !mappings.is_empty() {
        encoded
            .as_inline_table_mut()
            .ok_or_else(|| invalid("expected element table"))?
            .insert("mappings", Value::from(mappings));
    }
    Ok(())
}

fn output(item: &Item, producer: &str) -> Result<StatField> {
    let fields = table(item, &["kind", "field", "role"])?;
    if str_field(fields, "kind")? != producer {
        return Err(invalid(
            "after_stat output family does not match the layer's stat",
        ));
    }
    match (fields.get("field"), fields.get("role")) {
        (Some(_), None) if producer == "count_points" => {
            let name = str_field(fields, "field")?;
            CountPointsField::from_name(name)
                .map(Into::into)
                .ok_or_else(|| invalid(format!("unknown count_points field {name:?}")))
        }
        (None, Some(_)) => {
            let name = str_field(fields, "role")?;
            DataRole::from_name(name)
                .map(Into::into)
                .ok_or_else(|| invalid(format!("unknown original role {name:?}")))
        }
        _ => Err(invalid(
            "after_stat requires exactly one field or retained role of its producer",
        )),
    }
}

pub(super) fn apply(mut element: Element, item: &Item, producer: &str) -> Result<Element> {
    for entry in array_items(item)? {
        let fields = table(entry, &["target", "after_stat", "scale"])?;
        let target = str_field(fields, "target")?;
        if element
            .get_mappings()
            .iter()
            .any(|m| m.target().as_str() == target)
        {
            return Err(invalid(format!("duplicate mapping for {target}")));
        }
        let selection = fields
            .get("after_stat")
            .ok_or_else(|| invalid("mapping requires after_stat"))?;
        let expr = after_stat(output(selection, producer)?);
        element = match (target, fields.get("scale")) {
            ("x", None) => element.x(expr),
            ("y", None) => element.y(expr),
            ("lower", None) => element.lower(expr),
            ("upper", None) => element.upper(expr),
            ("point_size", Some(scale)) => element.point_size(expr, decode_size_scale(scale)?),
            _ => {
                return Err(invalid(format!(
                    "invalid mapping target or scale for {target}"
                )))
            }
        };
    }
    Ok(element)
}
