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
}

impl LayoutTarget {
    /// Select a page by name or by its zero-based position. Strings remain names.
    pub fn page(selector: impl Into<ItemSelector>) -> Self {
        Self::Page(selector.into())
    }
}

const FIELDS: &[grammar::Field] = &[grammar::custom("page", true, |_| {
    serde_json::json!({"oneOf":[
        {"type":"integer","minimum":0,"maximum":i64::MAX},
        {"type":"string","minLength":1}
    ]})
})];

impl Codec for LayoutTarget {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, FIELDS)
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, FIELDS)?;
        let page = fields
            .get("page")
            .ok_or_else(|| invalid("layout_target requires page"))?;
        if let Some(name) = page.as_str().filter(|s| !s.is_empty()) {
            return Ok(Self::page(name));
        }
        page.as_integer()
            .and_then(|value| usize::try_from(value).ok())
            .map(Self::page)
            .ok_or_else(|| invalid("layout_target.page requires a name or zero-based position"))
    }
}

impl LayoutTarget {
    pub(super) fn declaration(&self) -> Result<Item> {
        let mut fields = InlineTable::new();
        match self {
            Self::Page(selector) => {
                let value = match selector {
                    ItemSelector::Name(name) => name.encode(),
                    ItemSelector::Index(index) => {
                        Value::from(i64::try_from(*index).map_err(|_| {
                            invalid("layout_target.page exceeds TOML integer range")
                        })?)
                    }
                };
                fields.insert("page", value);
            }
        }
        Ok(Item::Value(Value::InlineTable(fields)))
    }
}
