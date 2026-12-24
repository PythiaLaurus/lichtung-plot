//! A named map and a list of single-column records describe the same fields.
//! Keep negative indices unresolved until a concrete source supplies its width.

use std::collections::HashSet;

use toml_edit::{InlineTable, Item, Value};

use super::{
    codec::{array_items, field, invalid, Encode},
    keys::single_selector_schema,
    schema::{self as grammar, Schema},
    units::unit_schema,
};
use crate::{
    data::{BindingSelector, RawKey},
    Result,
};

#[derive(Clone, Copy)]
pub(super) enum ColumnOption {
    Dtype,
    Nulls,
    Unit,
}

impl ColumnOption {
    fn fields(self) -> [grammar::Field; 2] {
        let source = match self {
            Self::Unit => grammar::custom("source", true, single_selector_schema),
            Self::Dtype | Self::Nulls => grammar::custom("source", true, text_selector_schema),
        };
        let value = match self {
            Self::Dtype => grammar::mandatory::<String>("dtype"),
            Self::Nulls => grammar::mandatory::<Vec<String>>("values"),
            Self::Unit => grammar::custom("unit", true, unit_schema),
        };
        [source, value]
    }

    pub(super) fn schema(self, ctx: &mut Schema) -> serde_json::Value {
        let value = match self {
            Self::Dtype => ctx.reference::<String>(),
            Self::Nulls => ctx.reference::<Vec<String>>(),
            Self::Unit => unit_schema(ctx),
        };
        grammar::any_of([
            grammar::dictionary(value),
            grammar::array(grammar::record(ctx, &self.fields())),
        ])
    }

    pub(super) fn read<T>(
        self,
        item: &Item,
        decode: impl Fn(&Item) -> Result<T>,
    ) -> Result<Vec<(BindingSelector, T)>> {
        let read = |selector, item: &Item| {
            let value = decode(item).map_err(|e| e.with_prefix(&format!("column {selector:?}")))?;
            Ok((selector, value))
        };
        if let Some(table) = item.as_table_like() {
            return table
                .iter()
                .map(|(key, value)| read(key.into(), value))
                .collect();
        }
        let spec = self.fields();
        let name = spec[1].name;
        let mut seen = HashSet::new();
        array_items(item)?
            .map(|entry| {
                let fields = grammar::record_fields(entry, &spec)?;
                let selector = field(fields, "source", None)?;
                self.check(&mut seen, &selector)?;
                read(
                    selector,
                    fields
                        .get(name)
                        .ok_or_else(|| invalid(format!("missing column {name}")))?,
                )
            })
            .collect()
    }

    pub(super) fn check(
        self,
        seen: &mut HashSet<BindingSelector>,
        selector: &BindingSelector,
    ) -> Result<()> {
        let option = match self {
            Self::Dtype => "text schema field",
            Self::Nulls => "null_values field",
            Self::Unit => "column unit",
        };
        match selector {
            BindingSelector::Index(_) | BindingSelector::Key(RawKey::String(_)) => {}
            BindingSelector::Key(_) if matches!(self, Self::Unit) => {}
            _ => {
                return Err(invalid(format!(
                    "{option} requires one original key or index"
                )))
            }
        }
        if !seen.insert(selector.clone()) {
            return Err(invalid(format!("duplicate {option} for {selector:?}")));
        }
        Ok(())
    }

    pub(super) fn record(self, selector: &BindingSelector, value: Value) -> Value {
        let mut record = InlineTable::new();
        record.insert("source", selector.encode());
        record.insert(self.fields()[1].name, value);
        record.into()
    }
}

fn text_selector_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("TextColumnSelector", |ctx| {
        let fields = [
            grammar::optional::<String>("key"),
            grammar::optional::<isize>("index"),
        ];
        let record = grammar::with(
            grammar::record(ctx, &fields),
            grammar::exclusive(&["key", "index"]),
        );
        grammar::any_of([ctx.reference::<String>(), record])
    })
}
