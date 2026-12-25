//! Recipe codecs for Boxplot quartile, whisker, notch, mean, and flier policies (DF16 §27g, §27ce).

use crate::plots::{BoxFliers, BoxMeanStyle, BoxNotch, BoxWhiskers, QuartileMethod};
use crate::recipe::codec::{field, invalid, table, Codec, Encode};
use crate::recipe::schema::{self as grammar, Schema};
use crate::Result;
use toml_edit::{InlineTable, Item, Value};

impl Encode for QuartileMethod {
    fn encode(&self) -> Value {
        Value::from(self.as_str())
    }
}

impl Codec for QuartileMethod {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::choices(&["linear", "plotly_linear", "inclusive", "exclusive"])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let s = item
            .as_str()
            .ok_or_else(|| invalid("boxplot_quartile_method must be a string"))?;
        Self::from_name(s).ok_or_else(|| invalid(format!("unknown boxplot_quartile_method {s:?}")))
    }
}

impl Encode for BoxMeanStyle {
    fn encode(&self) -> Value {
        Value::from(self.as_str())
    }
}

impl Codec for BoxMeanStyle {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::choices(&["point", "line"])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let s = item
            .as_str()
            .ok_or_else(|| invalid("boxplot_mean_style must be a string"))?;
        Self::from_name(s).ok_or_else(|| invalid(format!("unknown boxplot_mean_style {s:?}")))
    }
}

impl Encode for BoxFliers {
    fn encode(&self) -> Value {
        Value::from(self.as_str())
    }
}

impl Codec for BoxFliers {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::choices(&["all", "classified", "none"])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let s = item
            .as_str()
            .ok_or_else(|| invalid("boxplot_fliers must be a string"))?;
        Self::from_name(s).ok_or_else(|| invalid(format!("unknown boxplot_fliers {s:?}")))
    }
}

impl Encode for BoxWhiskers {
    fn encode(&self) -> Value {
        match *self {
            Self::Iqr(factor) if (factor - 1.5).abs() == 0.0 => Value::from("iqr"),
            Self::Iqr(factor) => {
                let mut t = InlineTable::new();
                t.insert("kind", Value::from("iqr"));
                t.insert("factor", Value::from(factor));
                t.into()
            }
            Self::TheoreticalFences(factor) if (factor - 1.5).abs() == 0.0 => {
                Value::from("theoretical_fences")
            }
            Self::TheoreticalFences(factor) => {
                let mut t = InlineTable::new();
                t.insert("kind", Value::from("theoretical_fences"));
                t.insert("factor", Value::from(factor));
                t.into()
            }
            Self::Percentiles(lower, upper) => {
                let mut t = InlineTable::new();
                t.insert("kind", Value::from("percentiles"));
                t.insert("lower", Value::from(lower));
                t.insert("upper", Value::from(upper));
                t.into()
            }
        }
    }
}

impl Codec for BoxWhiskers {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::choices(&["iqr", "theoretical_fences"]),
            grammar::object(
                [
                    ("kind", serde_json::json!({"const": "iqr"})),
                    (
                        "factor",
                        serde_json::json!({"type": "number", "minimum": 0.0}),
                    ),
                ],
                &["kind", "factor"],
            ),
            grammar::object(
                [
                    ("kind", serde_json::json!({"const": "theoretical_fences"})),
                    (
                        "factor",
                        serde_json::json!({"type": "number", "minimum": 0.0}),
                    ),
                ],
                &["kind", "factor"],
            ),
            grammar::object(
                [
                    ("kind", serde_json::json!({"const": "percentiles"})),
                    (
                        "lower",
                        serde_json::json!({"type": "number", "minimum": 0.0, "maximum": 100.0}),
                    ),
                    (
                        "upper",
                        serde_json::json!({"type": "number", "minimum": 0.0, "maximum": 100.0}),
                    ),
                ],
                &["kind", "lower", "upper"],
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(s) = item.as_str() {
            return match s {
                "iqr" => Ok(Self::Iqr(1.5)),
                "theoretical_fences" => Ok(Self::TheoreticalFences(1.5)),
                other => Err(invalid(format!("unknown boxplot_whiskers {other:?}"))),
            };
        }
        let fields = table(item, &["kind", "factor", "lower", "upper"])?;
        match fields.get("kind").and_then(|v| v.as_str()) {
            Some("iqr") => {
                let factor: f64 = field(fields, "factor", Some(1.5))?;
                Self::iqr(factor)
            }
            Some("theoretical_fences") => {
                let factor: f64 = field(fields, "factor", Some(1.5))?;
                Self::theoretical_fences_scale(factor)
            }
            Some("percentiles") => {
                let lower: f64 = field(fields, "lower", None)?;
                let upper: f64 = field(fields, "upper", None)?;
                Self::percentiles(lower, upper)
            }
            _ => Err(invalid(
                "boxplot_whiskers table requires kind = \"iqr\", \"theoretical_fences\", or \"percentiles\"",
            )),
        }
    }
}

impl Encode for BoxNotch {
    fn encode(&self) -> Value {
        match *self {
            Self::None => Value::from("none"),
            Self::Asymptotic => Value::from("asymptotic"),
            Self::Supplied => Value::from("supplied"),
            Self::Bootstrap { resamples, seed } => {
                let mut t = InlineTable::new();
                t.insert("kind", Value::from("bootstrap"));
                t.insert(
                    "resamples",
                    crate::data::ExactInteger::from(resamples).encode(),
                );
                t.insert("seed", crate::data::ExactInteger::from(seed).encode());
                t.into()
            }
        }
    }
}

impl Codec for BoxNotch {
    fn schema(schema: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::choices(&["none", "asymptotic", "supplied"]),
            grammar::object(
                [
                    ("kind", serde_json::json!({"const": "bootstrap"})),
                    ("resamples", crate::data::ExactInteger::schema(schema)),
                    ("seed", crate::data::ExactInteger::schema(schema)),
                ],
                &["kind", "resamples", "seed"],
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(s) = item.as_str() {
            return match s {
                "none" => Ok(Self::None),
                "asymptotic" => Ok(Self::Asymptotic),
                "supplied" => Ok(Self::Supplied),
                other => Err(invalid(format!("unknown boxplot_notch {other:?}"))),
            };
        }
        let fields = table(item, &["kind", "resamples", "seed"])?;
        match fields.get("kind").and_then(|v| v.as_str()) {
            Some("bootstrap") => {
                let resamples: crate::data::ExactInteger = field(fields, "resamples", None)?;
                let resamples = resamples
                    .to_usize()
                    .ok_or_else(|| invalid("boxplot_notch.resamples must fit in usize"))?;
                let seed: crate::data::ExactInteger = field(fields, "seed", None)?;
                let seed = seed
                    .to_u128()
                    .and_then(|value| u64::try_from(value).ok())
                    .ok_or_else(|| {
                        invalid("boxplot_notch.seed must be a non-negative 64-bit integer")
                    })?;
                Self::bootstrap(resamples, seed)
            }
            _ => Err(invalid(
                "boxplot_notch table requires kind = \"bootstrap\" with resamples and seed",
            )),
        }
    }
}
