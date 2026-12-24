//! Full recipes retain the producer, output family and scale of each selection.

use super::{
    array_items, decode_size_scale, encode_size_scale, grammar, invalid, num, size_scale_schema,
    str_field, table, Array, Element, InlineTable, Item, Result, Schema, Value,
};
use crate::{
    data::DataRole,
    elements::{AestheticProperty, LineGrouping, MappingTarget},
    stats::{CountPointsField, IntervalField, Stat, StatField, SummaryField},
};

pub(crate) use expression::{decode_expression, expression_like, expression_schema};

mod bin;
mod density;
mod expression;
mod percentiles;
mod summary;

pub(super) fn declaration_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::one_of([
        grammar::object(
            [
                ("kind", grammar::literal("count_points")),
                ("missing", grammar::choices(&["error", "omit_null"])),
            ],
            &["kind"],
        ),
        grammar::object([("kind", grammar::literal("unique_rows"))], &["kind"]),
        grammar::object(
            [
                ("kind", grammar::literal("rank")),
                (
                    "ties",
                    grammar::choices(&["min", "dense", "average", "ordinal"]),
                ),
                ("descending", ctx.reference::<bool>()),
                ("missing", grammar::choices(&["error", "omit_null"])),
            ],
            &["kind", "ties", "descending"],
        ),
        summary::schema(ctx),
        density::schema(ctx),
        bin::schema(ctx),
        percentiles::schema(ctx),
    ])
}

pub(super) fn mapping_schema(ctx: &mut Schema) -> serde_json::Value {
    expression::schema(ctx)
}

fn selection_schema() -> serde_json::Value {
    grammar::one_of([
        grammar::object(
            [
                ("kind", grammar::literal("rank")),
                ("field", grammar::choices(&["x", "group", "score", "rank"])),
            ],
            &["kind", "field"],
        ),
        grammar::object(
            [
                ("kind", grammar::literal("rank")),
                ("role", grammar::literal("hue")),
            ],
            &["kind", "role"],
        ),
        grammar::object(
            [
                ("kind", grammar::literal("bin")),
                (
                    "field",
                    grammar::choices(&[
                        "lower",
                        "upper",
                        "center",
                        "width",
                        "count",
                        "mass",
                        "probability",
                        "frequency",
                        "percent",
                        "density",
                        "cumulative_mass",
                        "cumulative_probability",
                        "cumulative_percent",
                        "group",
                        "hue",
                    ]),
                ),
            ],
            &["kind", "field"],
        ),
        grammar::object(
            [
                ("kind", grammar::literal("density")),
                (
                    "field",
                    grammar::choices(&["x", "density", "cumulative", "group", "hue"]),
                ),
            ],
            &["kind", "field"],
        ),
        grammar::object(
            [
                ("kind", grammar::literal("summary")),
                (
                    "field",
                    grammar::choices(&[
                        "x",
                        "group",
                        "hue",
                        "n",
                        "estimate",
                        "lower",
                        "upper",
                        "weight_sum",
                    ]),
                ),
            ],
            &["kind", "field"],
        ),
        grammar::object(
            [
                ("kind", grammar::literal("interval")),
                (
                    "field",
                    grammar::choices(&["x", "group", "hue", "level", "lower", "upper"]),
                ),
            ],
            &["kind", "field"],
        ),
        grammar::object(
            [
                ("kind", grammar::literal("percentiles")),
                (
                    "field",
                    grammar::choices(&["percentile", "y", "group", "hue"]),
                ),
            ],
            &["kind", "field"],
        ),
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
    ])
}

pub(super) fn encode(stat: &Stat, path: &str, capture: &mut super::Capture) -> Result<Value> {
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
    if let Some(rank) = stat.as_rank() {
        fields.insert("ties", Value::from(rank.get_ties().name()));
        fields.insert("descending", Value::from(rank.get_descending()));
    }
    summary::encode(stat, &mut fields)?;
    density::encode(stat, &mut fields, capture, path)?;
    bin::encode(stat, &mut fields)?;
    percentiles::encode(stat, &mut fields);
    Ok(Value::from(fields))
}

pub(super) fn decode(item: &Item) -> Result<Stat> {
    if item.get("kind").and_then(Item::as_str) == Some("rank") {
        let fields = table(item, &["kind", "ties", "descending", "missing"])?;
        let ties = crate::stats::RankTies::from_name(str_field(fields, "ties")?)
            .ok_or_else(|| invalid("unknown rank tie rule"))?;
        let descending = fields
            .get("descending")
            .and_then(Item::as_bool)
            .ok_or_else(|| invalid("rank.descending requires a boolean"))?;
        let rank = Stat::rank(ties).descending(descending);
        return match fields.get("missing").map(Item::as_str) {
            None | Some(Some("error")) => Ok(rank.into()),
            Some(Some("omit_null")) => Ok(rank.omit_null().into()),
            _ => Err(invalid("rank.missing must be error or omit_null")),
        };
    }
    if item.get("kind").and_then(Item::as_str) == Some("bin") {
        return bin::decode(item);
    }
    if item.get("kind").and_then(Item::as_str) == Some("density") {
        return density::decode(item);
    }
    if item.get("kind").and_then(Item::as_str) == Some("summary") {
        return summary::decode(item);
    }
    if item.get("kind").and_then(Item::as_str) == Some("percentiles") {
        return percentiles::decode(item);
    }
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

fn selection(field: &StatField, kind: &str) -> Result<InlineTable> {
    let mut selection = InlineTable::new();
    let family = if matches!(field, StatField::Interval(_)) {
        "interval"
    } else {
        kind
    };
    selection.insert("kind", Value::from(family));
    let key = match field {
        StatField::CountPoints(_)
        | StatField::Summary(_)
        | StatField::Interval(_)
        | StatField::Percentile(_)
        | StatField::Density(_)
        | StatField::Rank(_)
        | StatField::Bin(_) => "field",
        StatField::Original(_) => "role",
        _ => return Err(invalid("incompatible statistical output family")),
    };
    selection.insert(key, Value::from(field.name()));
    Ok(selection)
}

pub(super) fn capture(element: &Element, stat: Option<&Stat>, encoded: &mut Value) -> Result<()> {
    let producer = stat
        .map(|stat| {
            stat.builtin_name()
                .ok_or_else(|| invalid("non-portable statistical producer"))
        })
        .transpose()?;
    let mut mappings = Array::new();
    for mapping in &element.mappings {
        match mapping.target() {
            MappingTarget::Property(property) => {
                let key = match property {
                    AestheticProperty::StrokePaint => "line_color",
                    AestheticProperty::FillPaint if mapping.is_color_only() => "fill_color",
                    AestheticProperty::FillPaint => "fill",
                    AestheticProperty::PointColor => "point_color",
                    _ => return Err(invalid("incompatible mapped visual property")),
                };
                let expression = expression::encode_expression(mapping.expression(), producer)?;
                encoded
                    .as_inline_table_mut()
                    .ok_or_else(|| invalid("expected element table"))?
                    .insert(key, Value::from(expression));
            }
            MappingTarget::Data(target) => {
                let mut t = InlineTable::new();
                t.insert("target", Value::from(target.as_str()));
                let expression = expression::encode_expression(mapping.expression(), producer)?;
                for (key, value) in expression {
                    t.insert(&key, value);
                }
                if let Some(scale) = mapping.size_scale() {
                    t.insert("scale", encode_size_scale(scale)?);
                }
                mappings.push(Value::from(t));
            }
        }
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
    let family = str_field(fields, "kind")?;
    if matches!(producer, "density" | "bin" | "summary") {
        table(item, &["kind", "field"])?;
        let name = str_field(fields, "field")?;
        return match (producer, family) {
            ("density", "density") => crate::stats::DensityField::from_name(name).map(Into::into),
            ("bin", "bin") => crate::stats::BinField::from_name(name).map(Into::into),
            ("summary", "summary") => SummaryField::from_name(name).map(Into::into),
            ("summary", "interval") => IntervalField::from_name(name).map(Into::into),
            _ => None,
        }
        .ok_or_else(|| invalid(format!("unknown {producer} selection {family}.{name}")));
    }
    if producer == "percentiles" {
        return percentiles::selection(item, family).map(Into::into);
    }
    if family != producer {
        return Err(invalid(
            "after_stat output family does not match the layer's stat",
        ));
    }
    match (fields.get("field"), fields.get("role")) {
        (Some(_), None) if producer == "rank" => {
            let name = str_field(fields, "field")?;
            crate::stats::RankField::from_name(name)
                .map(Into::into)
                .ok_or_else(|| invalid(format!("unknown rank field {name:?}")))
        }
        (None, Some(_)) if producer == "rank" => match str_field(fields, "role")? {
            "hue" => Ok(DataRole::Hue.into()),
            _ => Err(invalid("rank retains only the original hue role")),
        },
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

pub(super) fn apply(mut element: Element, item: &Item, producer: Option<&str>) -> Result<Element> {
    for entry in array_items(item)? {
        let fields = entry.as_table_like().expect("validated mapping table");
        let target = str_field(fields, "target")?;
        if element
            .mappings
            .iter()
            .any(|m| m.target().as_str() == target)
        {
            return Err(invalid(format!("duplicate mapping for {target}")));
        }
        let expr = expression::decode_mapping(entry, producer)?;
        element = match (target, fields.get("scale")) {
            ("x", None) => element.x(expr),
            ("y", None) => element.y(expr),
            ("group", None) => element.group(expr),
            ("lower", None) => element.lower(expr),
            ("upper", None) => element.upper(expr),
            ("x0", None) => element.map_data_role(DataRole::X0, expr),
            ("y0", None) => element.map_data_role(DataRole::Y0, expr),
            ("x1", None) => element.map_data_role(DataRole::X1, expr),
            ("y1", None) => element.map_data_role(DataRole::Y1, expr),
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
