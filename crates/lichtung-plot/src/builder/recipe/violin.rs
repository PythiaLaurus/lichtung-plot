//! Recipe codecs for Violin side, spine, inner representation, normalization, and orientation.

use crate::plots::{Side, ViolinInner, ViolinNormalization, ViolinSide, ViolinSpine};
use crate::recipe::codec::{invalid, table, Codec, Encode};
use crate::recipe::schema::{self as grammar, Schema};
use crate::Result;
use toml_edit::{InlineTable, Item, Value};

impl Encode for ViolinInner {
    fn encode(&self) -> Value {
        Value::from(self.as_str())
    }
}

impl Codec for ViolinInner {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::choices(&["auto", "box", "quartiles", "points", "stick", "none"])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let s = item
            .as_str()
            .ok_or_else(|| invalid("violin_inner must be a string"))?;
        Self::from_name(s).ok_or_else(|| invalid(format!("unknown violin_inner {s:?}")))
    }
}

impl Encode for ViolinNormalization {
    fn encode(&self) -> Value {
        Value::from(self.as_str())
    }
}

impl Codec for ViolinNormalization {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::choices(&["width", "area", "count"])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let s = item
            .as_str()
            .ok_or_else(|| invalid("violin_normalization must be a string"))?;
        Self::from_name(s).ok_or_else(|| invalid(format!("unknown violin_normalization {s:?}")))
    }
}

impl Encode for ViolinSide {
    fn encode(&self) -> Value {
        match self {
            Self::Both => Value::from("both"),
            Self::Left => Value::from("left"),
            Self::Right => Value::from("right"),
            Self::Split {
                sides: None,
                spine: ViolinSpine::SlotEdge,
            } => Value::from("split"),
            Self::Split { sides, spine } => {
                let mut t = InlineTable::new();
                t.insert("mode", Value::from("split"));
                if *spine != ViolinSpine::SlotEdge {
                    t.insert("spine", Value::from(spine.as_str()));
                }
                if let Some(entries) = sides {
                    let mut map = InlineTable::new();
                    for (k, s) in entries {
                        map.insert(k, Value::from(s.as_str()));
                    }
                    t.insert("sides", Value::InlineTable(map));
                }
                t.into()
            }
        }
    }
}

impl Codec for ViolinSide {
    fn schema(_: &mut Schema) -> serde_json::Value {
        let side_choice = grammar::choices(&["left", "right"]);
        let sides_map = serde_json::json!({
            "type": "object",
            "additionalProperties": side_choice,
            "minProperties": 1,
        });
        grammar::one_of([
            grammar::choices(&["both", "left", "right", "split"]),
            grammar::object(
                [
                    ("mode", serde_json::json!({"const": "split"})),
                    ("spine", grammar::choices(&["slot_edge", "center"])),
                    ("sides", sides_map),
                ],
                &["mode"],
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(s) = item.as_str() {
            return match s {
                "both" => Ok(Self::Both),
                "left" => Ok(Self::Left),
                "right" => Ok(Self::Right),
                "split" => Ok(Self::split()),
                other => Err(invalid(format!("unknown violin_side {other:?}"))),
            };
        }
        let fields = table(item, &["mode", "spine", "sides"])?;
        match fields.get("mode").and_then(|v| v.as_str()) {
            Some("split") => {}
            _ => return Err(invalid("violin_side table requires mode = \"split\"")),
        }
        let spine = match fields.get("spine") {
            None => ViolinSpine::SlotEdge,
            Some(v) => v
                .as_str()
                .and_then(ViolinSpine::from_name)
                .ok_or_else(|| invalid("violin_side.spine must be \"slot_edge\" or \"center\""))?,
        };
        let sides = if let Some(map_item) = fields.get("sides") {
            let map_table = map_item
                .as_table_like()
                .ok_or_else(|| invalid("violin_side.sides must be a table mapping series keys to \"left\" or \"right\""))?;
            let mut entries = Vec::new();
            for (k, v) in map_table.iter() {
                let side = v.as_str().and_then(Side::from_name).ok_or_else(|| {
                    invalid(format!(
                        "violin_side.sides.{k} must be \"left\" or \"right\""
                    ))
                })?;
                entries.push((k.to_string(), side));
            }
            if entries.is_empty() {
                return Err(invalid("violin_side.sides requires at least one entry"));
            }
            Some(entries)
        } else {
            None
        };
        Ok(Self::Split { sides, spine })
    }
}
