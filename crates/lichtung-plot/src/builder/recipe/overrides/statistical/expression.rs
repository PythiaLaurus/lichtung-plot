//! Portable recursive expressions for statistical and native paint mappings.
use super::{
    grammar, invalid, output, selection, selection_schema, str_field, table, InlineTable, Item,
    Result, Schema, Value,
};
use crate::{
    builder::recipe::{axis_bound_schema, decode_axis_value, encode_axis_value},
    data::{BindingSelector, DataRole, ExactInteger},
    elements::{
        after_scale, after_stat, AestheticProperty, MappingExpression as Expr, MappingInput,
        MappingOp, MappingValue,
    },
    recipe::{
        codec::{field, Codec, Encode},
        units::{decode_unit, encode_unit, unit_schema},
    },
    stats::DistributionScope,
    units::Quantity,
};
use serde_json::Value as Json;
use toml_edit::TableLike;

const NODES: &[&str] = &[
    "after_stat",
    "after_scale",
    "literal",
    "binary",
    "normalize_max",
    "with_alpha",
    "mix",
    "stage",
];

fn fraction_schema() -> Json {
    serde_json::json!({
        "type": "number",
        "minimum": 0.0,
        "maximum": 1.0
    })
}

fn members(ctx: &mut Schema) -> Vec<(&'static str, Json)> {
    let child = ctx.named("MappingExpression", |ctx| {
        grammar::with(
            grammar::object(members(ctx), &[]),
            grammar::exclusive(NODES),
        )
    });
    let mut stage = grammar::object(
        [
            ("start", input_schema(ctx)),
            ("after_stat", child.clone()),
            ("after_scale", child.clone()),
        ],
        &[],
    );
    stage["anyOf"] = serde_json::json!([
        {"required": ["start"]},
        {"required": ["after_stat"]},
        {"required": ["after_scale"]}
    ]);
    vec![
        (
            "after_stat",
            ctx.named("StatisticalSelection", |_| selection_schema()),
        ),
        (
            "after_scale",
            ctx.named("AestheticProperty", |_| {
                grammar::choices(&[
                    "stroke_paint",
                    "fill_paint",
                    "point_color",
                    "point_size",
                    "point_shape",
                    "point_alpha",
                    "point_outline",
                    "line_width",
                    "line_pattern",
                    "line_alpha",
                    "fill_pattern",
                    "fill_alpha",
                    "edge_color",
                    "edge_width",
                    "edge_alpha",
                    "text_color",
                    "text_alpha",
                    "font_size",
                    "rotation",
                    "hatch_spacing",
                    "vector_length",
                    "tube_radius",
                    "flow_width",
                ])
            }),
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
                    ("value", child.clone()),
                    ("scope", ctx.reference::<DistributionScope>()),
                ],
                &["value", "scope"],
            ),
        ),
        (
            "with_alpha",
            grammar::object(
                [("value", child.clone()), ("alpha", fraction_schema())],
                &["value", "alpha"],
            ),
        ),
        (
            "mix",
            grammar::object(
                [
                    ("left", child.clone()),
                    ("right", child.clone()),
                    ("fraction", fraction_schema()),
                ],
                &["left", "right", "fraction"],
            ),
        ),
        ("stage", stage),
    ]
}

fn input_schema(ctx: &mut Schema) -> Json {
    grammar::one_of([
        grammar::primitive("string"),
        grammar::object([("role", grammar::primitive("string"))], &["role"]),
        grammar::object(
            [("selector", crate::recipe::keys::single_selector_schema(ctx))],
            &["selector"],
        ),
    ])
}

pub(crate) fn expression_schema(ctx: &mut Schema) -> Json {
    ctx.named("MappingExpression", |ctx| {
        grammar::with(
            grammar::object(members(ctx), &[]),
            grammar::exclusive(NODES),
        )
    })
}

pub(super) fn schema(ctx: &mut Schema) -> Json {
    let nodes = members(ctx);
    let coordinate = grammar::object(
        nodes.clone().into_iter().chain([(
            "target",
            grammar::choices(&["x", "y", "group", "lower", "upper", "x0", "y0", "x1", "y1"]),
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

fn portable_selector(selector: &BindingSelector) -> Result<()> {
    if matches!(
        selector,
        BindingSelector::Key(_) | BindingSelector::Index(_)
    ) && !crate::recipe::keys::selector_pending(selector)
    {
        Ok(())
    } else {
        Err(invalid(
            "a mapping start needs one portable column key or index",
        ))
    }
}

fn encode_input(input: &MappingInput) -> Result<Value> {
    match input {
        MappingInput::Named(name) => Ok(Value::from(name.as_str())),
        MappingInput::Role(role) => {
            let mut t = InlineTable::new();
            t.insert("role", Value::from(role.as_str()));
            Ok(Value::from(t))
        }
        MappingInput::Bound(reference) => {
            let role = reference.role().ok_or_else(|| {
                invalid(
                    "standalone mapping values need an explicit layer binding for portable export",
                )
            })?;
            let mut t = InlineTable::new();
            t.insert("role", Value::from(role.as_str()));
            Ok(Value::from(t))
        }
        MappingInput::Selector(selector) => {
            portable_selector(selector)?;
            let mut t = InlineTable::new();
            t.insert("selector", selector.encode());
            Ok(Value::from(t))
        }
    }
}

fn decode_input(item: &Item) -> Result<MappingInput> {
    if let Some(name) = item.as_str() {
        return Ok(MappingInput::Named(name.to_owned()));
    }
    let fields = table(item, &["role", "selector"])?;
    if fields.len() != 1 {
        return Err(invalid(
            "mapping start requires exactly one role or selector",
        ));
    }
    if let Some(role) = fields.get("role") {
        let name = role
            .as_str()
            .ok_or_else(|| invalid("mapping start role must be a string"))?;
        return DataRole::from_name(name)
            .map(MappingInput::Role)
            .ok_or_else(|| invalid(format!("unknown mapping start role {name:?}")));
    }
    let selector = BindingSelector::decode(fields.get("selector").expect("single selector"), None)?;
    portable_selector(&selector)?;
    Ok(MappingInput::Selector(selector))
}

pub(super) fn encode_expression(expr: &Expr, producer: Option<&str>) -> Result<InlineTable> {
    let mut table = InlineTable::new();
    let mut inner = InlineTable::new();
    let (key, value) = match expr {
        Expr::Function { .. } => {
            return Err(invalid(
                "a process-local mapping function cannot be exported",
            ))
        }
        Expr::Input(_) => {
            return Err(invalid(
                "an input expression is only valid as a stage start",
            ))
        }
        Expr::Property(property) => ("after_scale", Value::from(property.as_str())),
        Expr::WithAlpha { value, alpha } => {
            inner.insert("value", Value::from(encode_expression(value, producer)?));
            inner.insert("alpha", Value::from(*alpha));
            ("with_alpha", Value::from(inner))
        }
        Expr::Mix {
            left,
            right,
            fraction,
        } => {
            inner.insert("left", Value::from(encode_expression(left, producer)?));
            inner.insert("right", Value::from(encode_expression(right, producer)?));
            inner.insert("fraction", Value::from(*fraction));
            ("mix", Value::from(inner))
        }
        Expr::Stage {
            start,
            after_stat,
            after_scale,
        } => {
            let mut stage = InlineTable::new();
            if let Some(branch) = start {
                match branch.as_ref() {
                    Expr::Input(input) => {
                        stage.insert("start", encode_input(input)?);
                    }
                    _ => return Err(invalid("stage start branch must be a mapping input")),
                }
            }
            if let Some(branch) = after_stat {
                stage.insert(
                    "after_stat",
                    Value::from(encode_expression(branch, producer)?),
                );
            }
            if let Some(branch) = after_scale {
                let nested = encode_expression(branch, producer)?;
                stage.insert("after_scale", Value::from(nested));
            }
            ("stage", Value::from(stage))
        }
        Expr::Stat(field) => {
            let producer = producer.ok_or_else(|| {
                invalid("after_stat requires a statistical producer on the layer")
            })?;
            ("after_stat", Value::from(selection(field, producer)?))
        }
        Expr::Literal(value) => ("literal", literal(value)?),
        Expr::Binary { op, left, right } => {
            inner.insert("op", Value::from(op.as_str()));
            inner.insert("left", Value::from(encode_expression(left, producer)?));
            inner.insert("right", Value::from(encode_expression(right, producer)?));
            ("binary", Value::from(inner))
        }
        Expr::NormalizeMax { value, scope } => {
            inner.insert("value", Value::from(encode_expression(value, producer)?));
            inner.insert("scope", scope.encode());
            ("normalize_max", Value::from(inner))
        }
    };
    table.insert(key, value);
    Ok(table)
}

pub(crate) fn decode_expression(item: &Item, producer: Option<&str>) -> Result<Expr> {
    decode_node(item, producer, false)
}

pub(super) fn decode_mapping(item: &Item, producer: Option<&str>) -> Result<Expr> {
    decode_node(item, producer, true)
}

fn decode_node(item: &Item, producer: Option<&str>, mapping: bool) -> Result<Expr> {
    let fields = crate::recipe::codec::table_checked(item, |key| {
        NODES.contains(&key) || mapping && matches!(key, "target" | "scale")
    })?;
    let mut present: Vec<&str> = NODES
        .iter()
        .copied()
        .filter(|key| fields.contains_key(key))
        .collect();
    if present.len() != 1 {
        return Err(invalid(
            "mapping expression requires exactly one of after_stat, after_scale, literal, binary, normalize_max, with_alpha, mix or stage",
        ));
    }
    let key = present.pop().expect("one node");
    let decode_nested = |parent: &dyn TableLike, name: &str| -> Result<Expr> {
        let nested = parent
            .get(name)
            .ok_or_else(|| invalid(format!("missing mapping operand {name}")))?;
        decode_expression(nested, producer).map_err(|e| e.with_prefix(name))
    };
    match key {
        "after_stat" => Ok(after_stat(output(
            fields.get("after_stat").expect("selected"),
            producer.ok_or_else(|| {
                invalid("after_stat mapping requires a statistical producer on the layer")
            })?,
        )?)),
        "after_scale" => {
            let name = fields
                .get("after_scale")
                .and_then(Item::as_str)
                .ok_or_else(|| invalid("after_scale requires an AestheticProperty string"))?;
            let property = AestheticProperty::from_name(name)
                .ok_or_else(|| invalid(format!("unknown aesthetic property {name:?}")))?;
            Ok(after_scale(property))
        }
        "literal" => Ok(Expr::literal(read_literal(
            fields.get("literal").expect("selected"),
        )?)),
        "binary" => {
            let entry = fields.get("binary").expect("selected");
            let args = table(entry, &["op", "left", "right"])?;
            let op = MappingOp::from_name(str_field(args, "op")?)
                .ok_or_else(|| invalid("unknown arithmetic operation"))?;
            Expr::binary(
                op,
                decode_nested(args, "left")?,
                decode_nested(args, "right")?,
            )
        }
        "normalize_max" => {
            let entry = fields.get("normalize_max").expect("selected");
            let args = table(entry, &["value", "scope"])?;
            decode_nested(args, "value")?.normalize_max(field(args, "scope", None)?)
        }
        "with_alpha" => {
            let entry = fields.get("with_alpha").expect("selected");
            let inner = table(entry, &["value", "alpha"])?;
            let value = decode_nested(inner, "value")?;
            let alpha = super::num(
                inner
                    .get("alpha")
                    .ok_or_else(|| invalid("with_alpha missing alpha"))?,
                "alpha",
            )?;
            value.with_alpha(alpha).map_err(|e| invalid(e.to_string()))
        }
        "mix" => {
            let entry = fields.get("mix").expect("selected");
            let inner = table(entry, &["left", "right", "fraction"])?;
            let left = decode_nested(inner, "left")?;
            let right = decode_nested(inner, "right")?;
            let fraction = super::num(
                inner
                    .get("fraction")
                    .ok_or_else(|| invalid("mix missing fraction"))?,
                "fraction",
            )?;
            left.mix(right, fraction)
                .map_err(|e| invalid(e.to_string()))
        }
        "stage" => {
            let entry = fields.get("stage").expect("selected");
            let inner = table(entry, &["start", "after_stat", "after_scale"])?;
            let start = inner
                .get("start")
                .map(decode_input)
                .transpose()?
                .map(Expr::Input);
            let after_stat = inner
                .get("after_stat")
                .map(|item| decode_expression(item, producer))
                .transpose()?;
            let after_scale = inner
                .get("after_scale")
                .map(|item| decode_expression(item, producer))
                .transpose()?;
            if start.is_none() && after_stat.is_none() && after_scale.is_none() {
                return Err(invalid("stage requires at least one declared branch"));
            }
            Ok(Expr::staged(start, after_stat, after_scale))
        }
        _ => unreachable!("selected node"),
    }
}

pub(crate) fn expression_like(item: &Item) -> bool {
    item.as_table_like()
        .is_some_and(|table| NODES.iter().any(|key| table.contains_key(key)))
}
