//! A report addresses one native occurrence within the selected document.
use super::{grammar, invalid, Codec, Encode, Item, Result, Schema, Value};
use crate::output::ItemSelector;
use toml_edit::InlineTable;

/// The single native occurrence whose measured layout is requested.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayoutTarget {
    /// A zero-based occurrence or its explicit declaration name.
    Page(ItemSelector),
    /// A zero-based frame occurrence or its declaration name.
    Frame(ItemSelector),
}

impl LayoutTarget {
    /// Select a frame. Numeric strings remain names.
    pub fn frame(selector: impl Into<ItemSelector>) -> Self {
        Self::Frame(selector.into())
    }

    /// Select a page by name or by its zero-based position. Strings remain names.
    pub fn page(selector: impl Into<ItemSelector>) -> Self {
        Self::Page(selector.into())
    }
}

fn address(_: &mut Schema) -> serde_json::Value {
    serde_json::json!({"oneOf":[
        {"type":"integer","minimum":0,"maximum":i64::MAX},
        {"type":"string","minLength":1}
    ]})
}
const FIELDS: &[grammar::Field] = &[
    grammar::custom("page", false, address),
    grammar::custom("frame", false, address),
];

impl Codec for LayoutTarget {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, FIELDS),
            grammar::exclusive(&["page", "frame"]),
        )
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, FIELDS)?;
        let (name, value) = match (fields.get("page"), fields.get("frame")) {
            (Some(page), None) => ("page", page),
            (None, Some(frame)) => ("frame", frame),
            _ => {
                return Err(invalid(
                    "layout_target requires exactly one of page or frame",
                ))
            }
        };
        let selector = if let Some(value) = value.as_str().filter(|s| !s.is_empty()) {
            ItemSelector::from(value)
        } else {
            value
                .as_integer()
                .and_then(|v| usize::try_from(v).ok())
                .map(ItemSelector::Index)
                .ok_or_else(|| {
                    invalid(format!(
                        "layout_target.{name} requires a name or zero-based position"
                    ))
                })?
        };
        Ok(if name == "page" {
            Self::Page(selector)
        } else {
            Self::Frame(selector)
        })
    }
}

impl LayoutTarget {
    pub(super) fn declaration(&self) -> Result<Item> {
        let mut fields = InlineTable::new();
        let (key, selector) = match self {
            Self::Page(item) => ("page", item),
            Self::Frame(item) => ("frame", item),
        };
        let value =
            match selector {
                ItemSelector::Name(name) => name.encode(),
                ItemSelector::Index(index) => Value::from(i64::try_from(*index).map_err(|_| {
                    invalid(format!("layout_target.{key} exceeds TOML integer range"))
                })?),
            };
        fields.insert(key, value);
        Ok(Item::Value(Value::InlineTable(fields)))
    }
}
