//! Recursive statistical expressions use the same operand grammar at every depth.
use super::{
    grammar, invalid, output, selection, selection_schema, str_field, table, InlineTable, Item,
    Result, Schema, Value,
};
use crate::{
    builder::recipe::{axis_bound_schema, decode_axis_value, encode_axis_value},
    data::ExactInteger,
    elements::{after_stat, MappingExpression as Expr, MappingOp, MappingValue},
    recipe::{
        codec::{field, Codec, Encode},
        units::{decode_unit, encode_unit, unit_schema},
    },
    stats::DistributionScope,
    units::Quantity,
};
use serde_json::Value as Json;
use toml_edit::TableLike;

const NODES: &[&str] = &["after_stat", "literal", "binary", "normalize_max"];

fn members(ctx: &mut Schema) -> [(&'static str, Json); 4] {
    let child = ctx.named("StatisticalExpression", |ctx| {
        grammar::with(
            grammar::object(members(ctx), &[]),
            grammar::exclusive(NODES),
        )
    });
    [
        (
            "after_stat",
            ctx.named("StatisticalSelection", |_| selection_schema()),
        ),
        (
            "literal",
            ctx.named("MappingLiteral", |ctx| {
                grammar::any_of([
                    axis_bound_schema(ctx),
                    ctx.reference::<ExactInteger>(),
                    grammar::object(
                        [
                            ("value", ctx.reference::<f64>()),
                            ("unit", unit_schema(ctx)),
                        ],
                        &["value", "unit"],
                    ),
                ])
            }),
        ),
        (
            "binary",
            grammar::object(
                [
                    (
                        "op",
                        grammar::choices(&["add", "subtract", "multiply", "divide"]),
                    ),
                    ("left", child.clone()),
                    ("right", child.clone()),
                ],
                &["op", "left", "right"],
            ),
        ),
        (
            "normalize_max",
            grammar::object(
                [
                    ("value", child),
                    ("scope", ctx.reference::<DistributionScope>()),
                ],
                &["value", "scope"],
            ),
        ),
    ]
}

pub(super) fn schema(ctx: &mut Schema) -> Json {
    let nodes = members(ctx);
    let coordinate = grammar::object(
        nodes.clone().into_iter().chain([(
            "target",
            grammar::choices(&["x", "y", "lower", "upper", "x0", "y0", "x1", "y1"]),
        )]),
        &["target"],
    );
    let size = grammar::object(
        nodes.into_iter().chain([
            ("target", grammar::literal("point_size")),
            ("scale", super::size_scale_schema(ctx)),
        ]),
        &["target", "scale"],
    );
    grammar::array(grammar::one_of([
        grammar::with(coordinate, grammar::exclusive(NODES)),
        grammar::with(size, grammar::exclusive(NODES)),
        grammar::object(
            [
                ("target", grammar::literal("group")),
                (
                    "after_stat",
                    ctx.named("StatisticalSelection", |_| selection_schema()),
                ),
            ],
            &["target", "after_stat"],
        ),
    ]))
}

fn literal(value: &MappingValue) -> Result<Value> {
    match value {
        MappingValue::Boolean(_) | MappingValue::Key(_) => Err(invalid(
            "a callback input key is not a numeric or temporal literal",
        )),
        MappingValue::Axis(axis) => encode_axis_value(axis),
        MappingValue::Integer(n) => Ok(n.encode()),
        MappingValue::Quantity(q) => {
            let mut fields = InlineTable::new();
            fields.insert("value", q.value().encode());
            fields.insert("unit", encode_unit(q.unit())?);
            Ok(fields.into())
        }
    }
}

fn read_literal(item: &Item) -> Result<MappingValue> {
    let has = |name: &str| item.as_table_like().is_some_and(|t| t.contains_key(name));
    if item.is_integer() || has("integer") {
        return ExactInteger::decode(item, None).map(MappingValue::Integer);
    }
    if has("unit") {
        let fields = table(item, &["value", "unit"])?;
        let unit = decode_unit(fields.get("unit").expect("unit present"))?;
        return Quantity::new(field(fields, "value", None)?, unit).map(MappingValue::Quantity);
    }
    decode_axis_value(item).map(MappingValue::Axis)
}

pub(super) fn encode(expr: &Expr, producer: &str) -> Result<InlineTable> {
    let mut table = InlineTable::new();
    let mut inner = InlineTable::new();
    let (key, value) = match expr {
        Expr::Function { .. } => {
            return Err(invalid(
                "a process-local mapping function cannot be exported",
            ))
        }
        Expr::Stat(field) => ("after_stat", selection(field, producer)?.into()),
        Expr::Literal(value) => ("literal", literal(value)?),
        Expr::Binary { op, left, right } => {
            inner.insert("op", op.as_str().into());
            inner.insert("left", encode(left, producer)?.into());
            inner.insert("right", encode(right, producer)?.into());
            ("binary", inner.into())
        }
        Expr::NormalizeMax { value, scope } => {
            inner.insert("value", encode(value, producer)?.into());
            inner.insert("scope", scope.encode());
            ("normalize_max", inner.into())
        }
    };
    table.insert(key, value);
    Ok(table)
}

fn read(fields: &dyn TableLike, producer: &str, depth: usize) -> Result<Expr> {
    if depth == 0 {
        return Err(invalid("mapping expression nesting limit exceeded"));
    }
    let mut nodes = NODES
        .iter()
        .filter_map(|&key| fields.get(key).map(|item| (key, item)));
    let (Some((key, item)), None) = (nodes.next(), nodes.next()) else {
        return Err(invalid("expected exactly one statistical expression"));
    };
    let child = |parent: &dyn TableLike, name: &str| {
        let nested = parent
            .get(name)
            .ok_or_else(|| invalid(format!("missing mapping operand {name}")))?;
        read(table(nested, NODES)?, producer, depth - 1).map_err(|e| e.with_prefix(name))
    };
    match key {
        "after_stat" => Ok(after_stat(output(item, producer)?)),
        "literal" => Ok(Expr::literal(read_literal(item)?)),
        "binary" => {
            let args = table(item, &["op", "left", "right"])?;
            let op = MappingOp::from_name(str_field(args, "op")?)
                .ok_or_else(|| invalid("unknown arithmetic operation"))?;
            Expr::binary(op, child(args, "left")?, child(args, "right")?)
        }
        "normalize_max" => {
            let args = table(item, &["value", "scope"])?;
            child(args, "value")?.normalize_max(field(args, "scope", None)?)
        }
        _ => unreachable!(),
    }
}

pub(super) fn decode(entry: &Item, producer: &str) -> Result<Expr> {
    let fields = crate::recipe::codec::table_checked(entry, |key| {
        matches!(key, "target" | "scale") || NODES.contains(&key)
    })?;
    read(fields, producer, 64)
}
