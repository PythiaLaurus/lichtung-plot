//! Portable policies for summary producers. Callables never reach a portable recipe.
use super::{grammar, invalid, str_field, table, InlineTable, Item, Result, Schema, Value};
use crate::{
    data::ExactInteger,
    recipe::codec::{field, Codec, Encode, TryEncode, Writer},
    stats::{DisplayInterval, IntervalMethod, Stat, Summary},
};

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::object(
        [
            ("kind", grammar::literal("summary")),
            ("statistic", ctx.reference::<Summary>()),
            ("missing", grammar::choices(&["error", "omit_null"])),
            ("interval", ctx.reference::<DisplayInterval>()),
        ],
        &["kind", "statistic"],
    )
}

pub(super) fn encode(stat: &Stat, fields: &mut InlineTable) -> Result<()> {
    let Some(spec) = stat.summary_spec() else {
        return Ok(());
    };
    fields.insert("statistic", spec.statistic.try_encode(None)?);
    if !matches!(spec.interval, DisplayInterval::None) {
        fields.insert("interval", spec.interval.try_encode(None)?);
    }
    Ok(())
}

pub(super) fn decode(item: &Item) -> Result<Stat> {
    let fields = table(item, &["kind", "statistic", "interval", "missing"])?;
    let center = field(fields, "statistic", None)?;
    let interval = field(fields, "interval", Some(DisplayInterval::None))?;
    let stat = Stat::summary(center).interval(interval);
    stat.validate()?;
    match fields.get("missing").map(Item::as_str) {
        None | Some(Some("error")) => Ok(stat.into()),
        Some(Some("omit_null")) => Ok(stat.omit_null().into()),
        _ => Err(invalid("summary.missing must be error or omit_null")),
    }
}

impl TryEncode for DisplayInterval {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        let kind = match self {
            Self::None => return Ok(Value::from(false)),
            Self::SD(scale) | Self::SE(scale) => {
                fields.insert("scale", scale.encode());
                if matches!(self, Self::SD(_)) {
                    "sd"
                } else {
                    "se"
                }
            }
            Self::Percentile(lo, hi) => {
                fields.insert("lower", lo.encode());
                fields.insert("upper", hi.encode());
                "percentile"
            }
            Self::Bootstrap {
                level,
                resamples,
                seed,
            } => {
                fields.insert("level", level.encode());
                fields.insert("resamples", resamples.encode());
                fields.insert("seed", ExactInteger::from(*seed).encode());
                "bootstrap"
            }
            Self::Levels(spec) => {
                let method = match spec.method() {
                    IntervalMethod::Quantile => "quantile",
                    IntervalMethod::Hdi => "hdi",
                };
                fields.insert(
                    "levels",
                    Value::Array(spec.levels().iter().map(Encode::encode).collect()),
                );
                fields.insert("method", Value::from(method));
                "levels"
            }
            Self::Function(_) => {
                return Err(invalid("a custom summary interval cannot be exported"))
            }
        };
        fields.insert("kind", Value::from(kind));
        Ok(fields.into())
    }
}

impl Codec for DisplayInterval {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let p = serde_json::json!({"type":"number","minimum":0,"maximum":100});
        grammar::one_of([
            grammar::literal(false),
            grammar::object(
                [
                    ("kind", grammar::choices(&["sd", "se"])),
                    (
                        "scale",
                        serde_json::json!({"type":"number","exclusiveMinimum":0}),
                    ),
                ],
                &["kind", "scale"],
            ),
            grammar::object(
                [
                    ("kind", grammar::literal("percentile")),
                    ("lower", p.clone()),
                    ("upper", p),
                ],
                &["kind", "lower", "upper"],
            ),
            grammar::object(
                [
                    ("kind", grammar::literal("bootstrap")),
                    (
                        "level",
                        serde_json::json!({"type":"number","exclusiveMinimum":0,"exclusiveMaximum":1}),
                    ),
                    (
                        "resamples",
                        serde_json::json!({"type":"integer","minimum":1,"maximum":1_000_000}),
                    ),
                    ("seed", ctx.reference::<ExactInteger>()),
                ],
                &["kind", "level", "resamples", "seed"],
            ),
            grammar::object(
                [
                    ("kind", grammar::literal("levels")),
                    (
                        "levels",
                        serde_json::json!({"type":"array","minItems":1,"uniqueItems":true,"items":{"type":"number","exclusiveMinimum":0,"maximum":1}}),
                    ),
                    ("method", grammar::choices(&["quantile", "hdi"])),
                ],
                &["kind", "levels", "method"],
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_bool() == Some(false) {
            return Ok(Self::None);
        }
        let obj = item
            .as_table_like()
            .ok_or_else(|| invalid("expected summary interval table"))?;
        let policy = match str_field(obj, "kind")? {
            kind @ ("sd" | "se") => {
                let fields = table(item, &["kind", "scale"])?;
                let scale = field(fields, "scale", None)?;
                if kind == "sd" {
                    Self::SD(scale)
                } else {
                    Self::SE(scale)
                }
            }
            "percentile" => {
                let fields = table(item, &["kind", "lower", "upper"])?;
                Self::Percentile(field(fields, "lower", None)?, field(fields, "upper", None)?)
            }
            "bootstrap" => {
                let fields = table(item, &["kind", "level", "resamples", "seed"])?;
                let seed: ExactInteger = field(fields, "seed", None)?;
                Self::Bootstrap {
                    level: field(fields, "level", None)?,
                    resamples: field(fields, "resamples", None)?,
                    seed: seed
                        .to_u128()
                        .and_then(|v| u64::try_from(v).ok())
                        .ok_or_else(|| invalid("invalid bootstrap seed"))?,
                }
            }
            "levels" => {
                let fields = table(item, &["kind", "method", "levels"])?;
                let method = match str_field(fields, "method")? {
                    "quantile" => IntervalMethod::Quantile,
                    "hdi" => IntervalMethod::Hdi,
                    _ => return Err(invalid("unknown summary interval method")),
                };
                let levels: Vec<f64> = field(fields, "levels", None)?;
                Self::levels(levels, method)?
            }
            _ => return Err(invalid("unknown summary interval kind")),
        };
        policy.validate()?;
        Ok(policy)
    }
}
