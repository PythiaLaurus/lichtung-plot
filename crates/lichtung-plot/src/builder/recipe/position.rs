//! Each occurrence stores the ordered declaration, never the fitted offsets.
use super::population::{decode_dimensions, dimension_schema, encode_dimensions};
use crate::{
    data::Duration,
    plots::{Position, PositionAxis, PositionKind, PositionOffset, Positions},
    recipe::{
        codec::{field, invalid, table, try_array, Codec, Encode, TryEncode, Writer},
        schema::{self as grammar, Schema},
    },
    Result,
};
use toml_edit::{InlineTable, Item, Value};

impl Encode for PositionOffset {
    fn encode(&self) -> Value {
        let mut t = InlineTable::new();
        let (key, value) = match self {
            Self::Data(v) => ("data", v.encode()),
            Self::Slot(v) => ("slot", v.encode()),
            Self::Px(v) => ("px", v.encode()),
            Self::Duration(v) => ("duration_ns", Value::from(v.nanoseconds().to_string())),
        };
        t.insert(key, value);
        t.into()
    }
}

impl Codec for PositionOffset {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let number = ctx.reference::<f64>();
        grammar::one_of([
            grammar::object([("data", number.clone())], &["data"]),
            grammar::object([("slot", number.clone())], &["slot"]),
            grammar::object([("px", number)], &["px"]),
            grammar::object(
                [(
                    "duration_ns",
                    serde_json::json!({"type":"string","pattern":"^-?[0-9]+$"}),
                )],
                &["duration_ns"],
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["data", "slot", "px", "duration_ns"])?;
        if fields.len() != 1 {
            return Err(invalid(
                "expected exactly one of data, slot, px or duration_ns",
            ));
        }
        let (key, value) = fields.iter().next().expect("one offset");
        match key {
            "data" => f64::decode(value, None).map(Self::Data),
            "px" => f64::decode(value, None).map(Self::Px),
            "slot" => f64::decode(value, None).map(Self::Slot),
            "duration_ns" => value
                .as_str()
                .filter(|s| !s.starts_with('+'))
                .and_then(|s| s.parse().ok())
                .map(|n| Self::Duration(Duration::from_nanos(n)))
                .ok_or_else(|| invalid("duration_ns requires a signed decimal nanosecond string")),
            _ => unreachable!("checked offset"),
        }
    }
}

impl TryEncode for Position {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        self.validate()?;
        let mut t = InlineTable::new();
        let kind = match self.kind() {
            PositionKind::Identity => "identity",
            PositionKind::Stack => "stack",
            PositionKind::Fill => "fill",
            PositionKind::Jitter => "jitter",
            PositionKind::Nudge => "nudge",
            PositionKind::Dodge => "dodge",
            PositionKind::JitterDodge => "jitter_dodge",
            PositionKind::Swarm => "swarm",
            PositionKind::Function => {
                return Err(invalid(
                    "a position function cannot be exported to a full recipe",
                ))
            }
        };
        t.insert("kind", Value::from(kind));
        if let Some(axis) = self.get_axis() {
            t.insert("axis", Value::from(axis.as_str()));
        }
        if let Some(by) = self.get_by() {
            t.insert("by", encode_dimensions(by));
        }
        if self.get_compact() {
            t.insert("compact", true.encode());
        }
        if let Some(fraction) = self.get_jitter_fraction() {
            t.insert("jitter_fraction", fraction.encode());
        }
        if let Some(seed) = self.get_seed() {
            t.insert("seed", Value::from(seed.to_string()));
        }
        for (key, offset) in ["x", "y"].into_iter().zip(self.offsets()) {
            if let Some(offset) = offset {
                t.insert(key, offset.encode());
            }
        }
        Ok(t.into())
    }
}

impl Codec for Position {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let axis = ctx.reference::<PositionOffset>();
        let seed = serde_json::json!({"type":"string","pattern":"^[0-9]+$"});
        let dodge = |name: &'static str, jitter: bool| {
            let mut fields = vec![
                ("kind", grammar::literal(name)),
                ("by", dimension_schema()),
                ("compact", grammar::primitive("boolean")),
                ("x", axis.clone()),
                ("y", axis.clone()),
            ];
            if jitter {
                fields.push(("seed", seed.clone()));
                fields.push((
                    "jitter_fraction",
                    serde_json::json!({"type":"number","minimum":0,"maximum":0.5}),
                ));
            }
            grammar::with(
                grammar::object(fields, &["kind"]),
                grammar::at_most_one(&["x", "y"]),
            )
        };
        grammar::one_of([
            grammar::object([("kind", grammar::literal("identity"))], &["kind"]),
            grammar::object([("kind", grammar::literal("stack"))], &["kind"]),
            grammar::object([("kind", grammar::literal("fill"))], &["kind"]),
            grammar::object(
                [
                    ("kind", grammar::literal("swarm")),
                    ("axis", grammar::choices(&["x", "y"])),
                ],
                &["kind"],
            ),
            dodge("dodge", false),
            dodge("jitter_dodge", true),
            grammar::object(
                [
                    ("kind", grammar::literal("jitter")),
                    ("x", axis.clone()),
                    ("y", axis.clone()),
                    ("seed", seed),
                ],
                &["kind"],
            ),
            grammar::with(
                grammar::object(
                    [
                        ("kind", grammar::literal("nudge")),
                        ("x", axis.clone()),
                        ("y", axis),
                    ],
                    &["kind"],
                ),
                grammar::any_of([grammar::required(&["x"]), grammar::required(&["y"])]),
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(
            item,
            &[
                "kind",
                "x",
                "y",
                "seed",
                "by",
                "compact",
                "jitter_fraction",
                "axis",
            ],
        )?;
        let mut step = match field::<String>(fields, "kind", None)?.as_str() {
            "identity" => Self::identity(),
            "stack" => Self::stack(),
            "fill" => Self::fill(),
            "nudge" => Self::nudge(),
            "jitter" => Self::jitter(),
            "dodge" => Self::dodge(),
            "jitter_dodge" => Self::jitter_dodge(),
            "swarm" => Self::swarm(),
            _ => return Err(invalid("unknown position kind")),
        };
        if let Some(axis) = fields.get("axis") {
            if step.kind() != PositionKind::Swarm {
                return Err(invalid("only swarm accepts an axis"));
            }
            let axis = axis
                .as_str()
                .ok_or_else(|| invalid("swarm axis must be 'x' or 'y'"))?;
            let axis = match axis {
                "x" => PositionAxis::X,
                "y" => PositionAxis::Y,
                _ => return Err(invalid("swarm axis must be 'x' or 'y'")),
            };
            step = step.axis(axis);
        }
        if matches!(step.kind(), PositionKind::Dodge | PositionKind::JitterDodge) {
            if let Some(by) = fields.get("by") {
                step = step.by(decode_dimensions(by)?)?;
            }
            step = step.compact(field(fields, "compact", Some(false))?);
        } else if fields.contains_key("by") || fields.contains_key("compact") {
            return Err(invalid("by and compact require a dodged position"));
        }
        if fields.contains_key("jitter_fraction") {
            step = step.jitter_fraction(field(fields, "jitter_fraction", None)?);
        }
        if let Some(seed) = fields.get("seed") {
            if step.get_seed().is_none() {
                return Err(invalid("only jitter and jitter_dodge accept a seed"));
            }
            step = step.seed(
                seed.as_str()
                    .filter(|s| !s.starts_with('+'))
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| invalid("seed requires an unsigned 64-bit decimal string"))?,
            );
        }
        for (idx, key) in ["x", "y"].into_iter().enumerate() {
            if fields.contains_key(key) {
                step.offsets[idx] = Some(field(fields, key, None)?);
            }
        }
        step.validate()?;
        Ok(step)
    }
}

impl TryEncode for Positions {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        try_array(self.steps(), writer)
    }
}

impl Codec for Positions {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::array(ctx.reference::<Position>())
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        Vec::decode(item, None).map(Self)
    }
}
