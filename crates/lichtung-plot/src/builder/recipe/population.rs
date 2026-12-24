//! Authored population dimensions are distinct from literal column names.
use crate::{
    data::{GroupDimension, GroupDimensionRef, RawKey},
    recipe::codec::{array_items, invalid, Codec, Encode},
    recipe::schema::{self as grammar, Schema},
    stats::{DistributionDimensions, DistributionNormalization, DistributionScope},
    Result,
};
use toml_edit::{InlineTable, Item, Value};

pub(super) fn dimension_schema() -> serde_json::Value {
    let role = grammar::choices(&["facet_row", "facet_column", "hue", "group", "series"]);
    let mut by = grammar::array(grammar::one_of([
        grammar::object([("role", role)], &["role"]),
        grammar::primitive("string"),
    ]));
    by["minItems"] = 1.into();
    by["uniqueItems"] = true.into();
    by
}

fn dimensions(item: &Item) -> Result<Vec<GroupDimensionRef>> {
    let by = item
        .as_table_like()
        .filter(|fields| fields.len() == 1)
        .and_then(|f| f.get("by"))
        .ok_or_else(|| invalid("expected a distribution scope or a by list"))?;
    decode_dimensions(by)
}

pub(super) fn decode_dimensions(by: &Item) -> Result<Vec<GroupDimensionRef>> {
    array_items(by)?
        .map(|item| {
            if let Some(name) = item.as_str() {
                return Ok(GroupDimensionRef::from(name));
            }
            let fields = item
                .as_table_like()
                .filter(|t| t.len() == 1)
                .ok_or_else(|| invalid("each distribution dimension requires one name or role"))?;
            let role = match fields.get("role").and_then(Item::as_str) {
                Some("facet_row") => GroupDimension::FacetRow,
                Some("facet_column") => GroupDimension::FacetColumn,
                Some("group") => GroupDimension::Group,
                Some("hue") => GroupDimension::Hue,
                Some("series") => GroupDimension::Series,
                _ => return Err(invalid("expected a grouping role or a variable name")),
            };
            Ok(GroupDimensionRef::Role(role))
        })
        .collect()
}

pub(super) fn encode_dimensions(dimensions: &[GroupDimensionRef]) -> Value {
    let fields = dimensions.iter().map(|dimension| match dimension {
        GroupDimensionRef::Named(RawKey::String(name)) => Value::from(name.as_str()),
        GroupDimensionRef::Role(role) => {
            let mut entry = InlineTable::new();
            entry.insert("role", Value::from(role.name()));
            Value::InlineTable(entry)
        }
        GroupDimensionRef::Named(_) => unreachable!("validated variable name"),
    });
    Value::Array(fields.collect())
}

fn by_value(by: &DistributionDimensions) -> Value {
    let mut table = InlineTable::new();
    table.insert("by", encode_dimensions(by.dimensions()));
    Value::InlineTable(table)
}

macro_rules! population {
    ($kind:ident, $($choice:ident => $text:literal),+) => {
        impl Encode for $kind {
            fn encode(&self) -> Value {
                match self {
                    $(Self::$choice => Value::from($text),)+
                    Self::By(by) => by_value(by),
                }
            }
        }
        impl Codec for $kind {
            fn schema(_: &mut Schema) -> serde_json::Value {
                grammar::one_of([grammar::choices(&[$($text),+]), grammar::object([("by", dimension_schema())], &["by"])])
            }
            fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
                match item.as_str() {
                    $(Some($text) => Ok(Self::$choice),)+
                    Some(value) => Err(invalid(format!("unknown distribution policy {value:?}"))),
                    None => Self::by(dimensions(item)?),
                }
            }
        }
    }
}

population!(DistributionScope, Group => "group", Panel => "panel", Plot => "plot");
population!(DistributionNormalization,
    WithinGroup => "within_group", WithinPanel => "within_panel", Pooled => "pooled");
