//! Native tick-generation declarations, preserving their actual locator branch.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    recipe::codec::{choice, field, invalid, table, Codec},
    Result,
};

use super::{IntervalBinding, Primary, TickGeneration, TickRequirement, TickSingleton, TickSpace};

choice!(TickSpace {Data=>"data",Scale=>"scale"});
choice!(TickRequirement {Fixed=>"fixed",Preferred=>"preferred"});

impl Codec for TickSingleton {
    fn encode(&self) -> Value {
        match self {
            Self::Lower => Value::from("lower"),
            Self::Midpoint => Value::from("midpoint"),
            Self::Upper => Value::from("upper"),
            Self::Position(value) => value.encode(),
        }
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

impl TickGeneration {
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
                table(item, &["kind", "maximum"])?;
                Self::automatic()
            }
            "additive" => {
                table(item, &["kind", "step", "maximum"])?;
                Self::additive(field(fields, "step", None)?)?
            }
            "log10_decades" => {
                table(item, &["kind", "decades", "maximum"])?;
                Self::log10_decades(field(fields, "decades", None)?)?
            }
            "interval" => {
                table(
                    item,
                    &["kind", "step", "origin", "space", "requirement", "maximum"],
                )?;
                Self::interval(
                    field(fields, "step", None)?,
                    field(fields, "origin", Some(0.0))?,
                    field(fields, "space", None)?,
                    field(fields, "requirement", Some(TickRequirement::Preferred))?,
                )?
            }
            "target" => {
                table(item, &["kind", "count", "maximum"])?;
                Self::target(field(fields, "count", None)?)?
            }
            "exact_count" => {
                table(item, &["kind", "count", "space", "singleton", "maximum"])?;
                Self::exact_count(field(fields, "count", None)?, field(fields, "space", None)?)
                    .singleton(field(fields, "singleton", Some(TickSingleton::Lower))?)?
            }
            "multiplicative" => {
                table(item, &["kind", "anchor", "ratio", "requirement", "maximum"])?;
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
