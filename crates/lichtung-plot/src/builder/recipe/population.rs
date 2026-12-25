//! Authored population dimensions are distinct from literal column names.
use crate::{
    data::GroupDimensionRef,
    recipe::codec::{invalid, Codec, Encode},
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
    Vec::<GroupDimensionRef>::decode(by, None)
}

pub(super) fn encode_dimensions(dimensions: &[GroupDimensionRef]) -> Value {
    Value::Array(dimensions.iter().map(Encode::encode).collect())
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
