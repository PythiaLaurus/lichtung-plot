//! Native tick-generation declarations, preserving their actual locator branch.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    recipe::codec::{choice, field, invalid, table, Codec, Encode},
    Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{IntervalBinding, Primary, TickGeneration, TickRequirement, TickSingleton, TickSpace};

choice!(TickSpace {Data=>"data",Scale=>"scale"});
choice!(TickRequirement {Fixed=>"fixed",Preferred=>"preferred"});

impl Encode for TickSingleton {
    fn encode(&self) -> Value {
        match self {
            Self::Lower => Value::from("lower"),
            Self::Midpoint => Value::from("midpoint"),
            Self::Upper => Value::from("upper"),
            Self::Position(value) => value.encode(),
        }
    }
}

impl Codec for TickSingleton {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            grammar::choices(&["lower", "midpoint", "upper"]),
            ctx.reference::<f64>(),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        match item.as_str() {
            Some("lower") => Ok(Self::Lower),
            Some("midpoint") => Ok(Self::Midpoint),
            Some("upper") => Ok(Self::Upper),
            _ => f64::decode(item, None).map(Self::Position),
        }
    }
}

const TICK_AUTOMATIC: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("automatic")),
    grammar::optional::<Option<usize>>("maximum"),
];
const TICK_ADDITIVE: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("additive")),
    grammar::mandatory::<f64>("step"),
    grammar::optional::<Option<usize>>("maximum"),
];
const TICK_LOG10_DECADES: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("log10_decades")),
    grammar::mandatory::<u32>("decades"),
    grammar::optional::<Option<usize>>("maximum"),
];
const TICK_INTERVAL: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("interval")),
    grammar::mandatory::<f64>("step"),
    grammar::optional::<f64>("origin"),
    grammar::mandatory::<TickSpace>("space"),
    grammar::optional::<TickRequirement>("requirement"),
    grammar::optional::<Option<usize>>("maximum"),
];
const TICK_TARGET: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("target")),
    grammar::mandatory::<usize>("count"),
    grammar::optional::<Option<usize>>("maximum"),
];
const TICK_EXACT_COUNT: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("exact_count")),
    grammar::mandatory::<usize>("count"),
    grammar::mandatory::<TickSpace>("space"),
    grammar::optional::<TickSingleton>("singleton"),
    grammar::optional::<Option<usize>>("maximum"),
];
const TICK_MULTIPLICATIVE: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("multiplicative")),
    grammar::mandatory::<f64>("anchor"),
    grammar::mandatory::<f64>("ratio"),
    grammar::optional::<TickRequirement>("requirement"),
    grammar::optional::<Option<usize>>("maximum"),
];

impl TickGeneration {
    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("TickGeneration", |ctx| {
            grammar::one_of([
                grammar::literal("automatic"),
                grammar::record(ctx, TICK_AUTOMATIC),
                grammar::record(ctx, TICK_ADDITIVE),
                grammar::record(ctx, TICK_LOG10_DECADES),
                grammar::record(ctx, TICK_INTERVAL),
                grammar::record(ctx, TICK_TARGET),
                grammar::record(ctx, TICK_EXACT_COUNT),
                grammar::record(ctx, TICK_MULTIPLICATIVE),
            ])
        })
    }

    pub(crate) fn recipe_value(&self) -> Result<Value> {
        let mut fields = InlineTable::new();
        let kind = match &self.primary {
            Primary::Automatic => "automatic",
            Primary::Interval {
                step,
                binding: IntervalBinding::Linear,
                ..
            } => {
                fields.insert("step", step.encode());
                "additive"
            }
            Primary::Interval {
                binding: IntervalBinding::Log10,
                ..
            } => {
                fields.insert(
                    "decades",
                    self.decade_step()
                        .expect("actual logarithmic step")
                        .encode(),
                );
                "log10_decades"
            }
            Primary::Interval {
                step,
                origin,
                space,
                requirement,
                binding: IntervalBinding::Context,
            } => {
                fields.insert("step", step.encode());
                fields.insert("origin", origin.encode());
                fields.insert("space", space.encode());
                fields.insert("requirement", requirement.encode());
                "interval"
            }
            Primary::Target(count) => {
                fields.insert("count", count.encode());
                "target"
            }
            Primary::ExactCount {
                count,
                space,
                singleton,
            } => {
                fields.insert("count", count.encode());
                fields.insert("space", space.encode());
                fields.insert("singleton", singleton.encode());
                "exact_count"
            }
            Primary::Multiplicative {
                anchor,
                ratio,
                requirement,
            } => {
                fields.insert("anchor", anchor.encode());
                fields.insert("ratio", ratio.encode());
                fields.insert("requirement", requirement.encode());
                "multiplicative"
            }
            Primary::Function(_) => {
                return Err(invalid(
                    "tick position callback cannot be represented as a recipe",
                ))
            }
        };
        fields.insert("kind", Value::from(kind));
        if let Some(maximum) = self.maximum {
            fields.insert("maximum", maximum.encode());
        }
        Ok(fields.into())
    }

    pub(crate) fn from_recipe_value(item: &Item) -> Result<Self> {
        if item.as_str() == Some("automatic") {
            return Ok(Self::automatic());
        }
        let fields = table(
            item,
            &[
                "kind",
                "step",
                "decades",
                "origin",
                "space",
                "requirement",
                "count",
                "singleton",
                "anchor",
                "ratio",
                "maximum",
            ],
        )?;
        let value = match field::<String>(fields, "kind", None)?.as_str() {
            "automatic" => {
                grammar::record_fields(item, TICK_AUTOMATIC)?;
                Self::automatic()
            }
            "additive" => {
                grammar::record_fields(item, TICK_ADDITIVE)?;
                Self::additive(field(fields, "step", None)?)?
            }
            "log10_decades" => {
                grammar::record_fields(item, TICK_LOG10_DECADES)?;
                Self::log10_decades(field(fields, "decades", None)?)?
            }
            "interval" => {
                grammar::record_fields(item, TICK_INTERVAL)?;
                Self::interval(
                    field(fields, "step", None)?,
                    field(fields, "origin", Some(0.0))?,
                    field(fields, "space", None)?,
                    field(fields, "requirement", Some(TickRequirement::Preferred))?,
                )?
            }
            "target" => {
                grammar::record_fields(item, TICK_TARGET)?;
                Self::target(field(fields, "count", None)?)?
            }
            "exact_count" => {
                grammar::record_fields(item, TICK_EXACT_COUNT)?;
                Self::exact_count(field(fields, "count", None)?, field(fields, "space", None)?)
                    .singleton(field(fields, "singleton", Some(TickSingleton::Lower))?)?
            }
            "multiplicative" => {
                grammar::record_fields(item, TICK_MULTIPLICATIVE)?;
                Self::multiplicative(
                    field(fields, "anchor", None)?,
                    field(fields, "ratio", None)?,
                    field(fields, "requirement", Some(TickRequirement::Preferred))?,
                )?
            }
            _ => return Err(invalid("unknown tick generation program")),
        };
        value.maximum_count(field(fields, "maximum", Some(None))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_locator_declaration_preserves_branch_and_cap() {
        let locators = [
            TickGeneration::automatic(),
            TickGeneration::maximum(6).unwrap(),
            TickGeneration::additive(0.2).unwrap(),
            TickGeneration::log10_decades(2).unwrap(),
            TickGeneration::interval(2.5, -1., TickSpace::Scale, TickRequirement::Fixed).unwrap(),
            TickGeneration::target(4).unwrap(),
            TickGeneration::exact_count(0, TickSpace::Data),
            TickGeneration::exact_count(1, TickSpace::Scale)
                .singleton(TickSingleton::Position(-0.))
                .unwrap(),
            TickGeneration::multiplicative(1., 0.5, TickRequirement::Preferred).unwrap(),
        ];
        for locator in locators {
            let item = Item::Value(locator.recipe_value().unwrap());
            assert_eq!(TickGeneration::from_recipe_value(&item).unwrap(), locator);
        }
    }
}
