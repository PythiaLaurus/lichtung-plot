//! Recipe codecs for Boxenplot depth and width scaling policies.

use crate::plots::{BoxenWidthMethod, KDepth};
use crate::recipe::codec::{field, invalid, table, Codec, Encode};
use crate::recipe::schema::{self as grammar, Schema};
use crate::spec::{DEFAULT_OUTLIER_PROPORTION, DEFAULT_TRUST_ALPHA};
use crate::Result;
use toml_edit::{InlineTable, Item, Value};

impl Encode for BoxenWidthMethod {
    fn encode(&self) -> Value {
        Value::from(self.as_str())
    }
}

impl Codec for BoxenWidthMethod {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::choices(&["exponential", "linear", "area"])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let s = item
            .as_str()
            .ok_or_else(|| invalid("boxenplot_width_method must be a string"))?;
        Self::from_name(s).ok_or_else(|| invalid(format!("unknown boxenplot_width_method {s:?}")))
    }
}

impl Encode for KDepth {
    fn encode(&self) -> Value {
        match *self {
            Self::Tukey => Value::from("tukey"),
            Self::Full => Value::from("full"),
            Self::Count(count) => {
                let mut t = InlineTable::new();
                t.insert("kind", Value::from("count"));
                t.insert("count", crate::data::ExactInteger::from(count).encode());
                t.into()
            }
            Self::Proportion(p) if p.to_bits() == DEFAULT_OUTLIER_PROPORTION.to_bits() => {
                Value::from("proportion")
            }
            Self::Proportion(p) => {
                let mut t = InlineTable::new();
                t.insert("kind", Value::from("proportion"));
                t.insert("outlier_prop", Value::from(p));
                t.into()
            }
            Self::Trustworthy(a) if a.to_bits() == DEFAULT_TRUST_ALPHA.to_bits() => {
                Value::from("trustworthy")
            }
            Self::Trustworthy(a) => {
                let mut t = InlineTable::new();
                t.insert("kind", Value::from("trustworthy"));
                t.insert("alpha", Value::from(a));
                t.into()
            }
        }
    }
}

impl Codec for KDepth {
    fn schema(schema: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::choices(&["tukey", "full", "proportion", "trustworthy"]),
            grammar::object(
                [
                    ("kind", serde_json::json!({"const": "count"})),
                    ("count", crate::data::ExactInteger::schema(schema)),
                ],
                &["kind", "count"],
            ),
            grammar::object(
                [
                    ("kind", serde_json::json!({"const": "proportion"})),
                    (
                        "outlier_prop",
                        serde_json::json!({"type": "number", "exclusiveMinimum": 0.0, "exclusiveMaximum": 1.0}),
                    ),
                ],
                &["kind", "outlier_prop"],
            ),
            grammar::object(
                [
                    ("kind", serde_json::json!({"const": "trustworthy"})),
                    (
                        "alpha",
                        serde_json::json!({"type": "number", "exclusiveMinimum": 0.0, "exclusiveMaximum": 1.0}),
                    ),
                ],
                &["kind", "alpha"],
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(s) = item.as_str() {
            return match s {
                "tukey" => Ok(Self::Tukey),
                "full" => Ok(Self::Full),
                "proportion" => Ok(Self::proportion_default()),
                "trustworthy" => Ok(Self::trustworthy_default()),
                other => Err(invalid(format!("unknown boxenplot_k_depth {other:?}"))),
            };
        }
        let fields = table(item, &["kind", "count", "outlier_prop", "alpha"])?;
        match fields.get("kind").and_then(|v| v.as_str()) {
            Some("count") => {
                let count: crate::data::ExactInteger = field(fields, "count", None)?;
                let count = count
                    .to_usize()
                    .ok_or_else(|| invalid("boxenplot_k_depth.count must fit in usize"))?;
                Self::count(count)
            }
            Some("proportion") => {
                let p: f64 = field(fields, "outlier_prop", Some(DEFAULT_OUTLIER_PROPORTION))?;
                Self::proportion(p)
            }
            Some("trustworthy") => {
                let a: f64 = field(fields, "alpha", Some(DEFAULT_TRUST_ALPHA))?;
                Self::trustworthy(a)
            }
            _ => Err(invalid(
                "boxenplot_k_depth table requires kind = \"count\", \"proportion\", or \"trustworthy\"",
            )),
        }
    }
}
