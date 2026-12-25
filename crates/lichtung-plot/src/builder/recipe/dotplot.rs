//! Recipe codecs for Dotplot (`27bo`) and Equal-Probability Quantile Dotplot (`G13`).

use toml_edit::{InlineTable, Item, Value};

use crate::{
    plots::{DotplotBinning, QuantileDotLayout, StackDirection},
    recipe::{
        codec::{field, invalid, table_checked, Codec, Encode, TryEncode},
        schema::{self as grammar, Schema},
    },
    spec::{BinClosure, HistogramBins},
    Result,
};

impl Encode for StackDirection {
    fn encode(&self) -> Value {
        Value::from(self.as_str())
    }
}

impl Codec for StackDirection {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::choices(&["up", "down", "center", "center_whole"])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let s = item
            .as_str()
            .ok_or_else(|| invalid("stack_direction must be a string"))?;
        Self::from_name(s).ok_or_else(|| invalid(format!("unknown stack_direction {s:?}")))
    }
}

impl Encode for QuantileDotLayout {
    fn encode(&self) -> Value {
        Value::from(self.as_str())
    }
}

impl Codec for QuantileDotLayout {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::choices(&["stack", "weave", "swarm"])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let s = item
            .as_str()
            .ok_or_else(|| invalid("dotplot layout must be a string"))?;
        Self::from_name(s).ok_or_else(|| invalid(format!("unknown dotplot layout {s:?}")))
    }
}

impl TryEncode for DotplotBinning {
    fn try_encode(&self, writer: crate::recipe::codec::Writer<'_>) -> Result<Value> {
        let mut t = InlineTable::new();
        match self {
            Self::DotDensity { bin_width } => {
                t.insert("kind", Value::from("dotdensity"));
                if let Some(width) = bin_width {
                    t.insert("bin_width", width.encode());
                }
            }
            Self::Histodot { bins, closure } => {
                t.insert("kind", Value::from("histodot"));
                t.insert("bins", bins.try_encode(writer)?);
                if *closure != BinClosure::Left {
                    t.insert("closure", closure.encode());
                }
            }
        }
        Ok(Value::from(t))
    }
}

impl Codec for DotplotBinning {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("DotplotBinning", |ctx| {
            grammar::one_of([
                grammar::object(
                    [
                        ("kind", grammar::literal("dotdensity")),
                        ("bin_width", ctx.reference::<f64>()),
                    ],
                    &["kind"],
                ),
                grammar::object(
                    [
                        ("kind", grammar::literal("histodot")),
                        ("bins", ctx.reference::<HistogramBins>()),
                        ("closure", ctx.reference::<BinClosure>()),
                    ],
                    &["kind"],
                ),
            ])
        })
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let kind = item
            .get("kind")
            .and_then(Item::as_str)
            .ok_or_else(|| invalid("dotplot binning requires kind"))?;
        match kind {
            "dotdensity" => {
                let t = table_checked(item, |k| matches!(k, "kind" | "bin_width"))?;
                let bin_width: Option<f64> = field(t, "bin_width", Some(None))?;
                let spec = match bin_width {
                    Some(w) => Self::dotdensity_width(w)?,
                    None => Self::dotdensity(),
                };
                Ok(spec)
            }
            "histodot" => {
                let t = table_checked(item, |k| matches!(k, "kind" | "bins" | "closure"))?;
                let bins = field(t, "bins", Some(HistogramBins::Auto))?;
                let closure = field(t, "closure", Some(BinClosure::Left))?;
                let spec = Self::histodot_closed(bins, closure);
                spec.validate()?;
                Ok(spec)
            }
            _ => Err(invalid(format!("unknown dotplot binning kind {kind:?}"))),
        }
    }
}
