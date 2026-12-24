//! Keyed auxiliary tables have no implicit connection to the plot binding.
use super::{
    field, grammar, invalid, BindingRequirement, BindingValueType, Capture, Group, InlineTable,
    Item, Resolver, Result, Schema, Value,
};
use crate::{
    data::{AxisValues, GroupDimensionRef, GroupKeys, KeyValues, RawKey},
    CellValueData, CellValues,
};

const FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<RawKey>("row_field"),
    grammar::mandatory::<RawKey>("column_field"),
    grammar::role("row", true),
    grammar::role("column", true),
    grammar::role("values", true),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::group(ctx, FIELDS)
}

pub(super) struct Request {
    dimensions: Vec<GroupDimensionRef>,
    keys: [BindingRequirement; 2],
    values: BindingRequirement,
    kind: BindingValueType,
}

impl Request {
    pub(super) fn read(
        item: Option<&Item>,
        path: &str,
        role: &str,
        kind: BindingValueType,
        requirements: &mut Vec<BindingRequirement>,
    ) -> Result<Option<Self>> {
        let Some(item) = item else { return Ok(None) };
        let domain = format!("{path}.{role}");
        let mut group = Group::new(
            item,
            &grammar::names(FIELDS),
            &domain,
            &domain,
            None,
            requirements,
        )?;
        let dimensions = ["row_field", "column_field"]
            .map(|name| field(group.fields, name, None).map(GroupDimensionRef::Named))
            .into_iter()
            .collect::<Result<_>>()?;
        let keys = [
            group.required("row", BindingValueType::Key)?,
            group.required("column", BindingValueType::Key)?,
        ];
        let values = group.required("values", kind)?;
        Ok(Some(Self {
            dimensions,
            keys,
            values,
            kind,
        }))
    }

    pub(super) fn build(self, resolver: &mut Resolver<'_>) -> Result<CellValues> {
        let columns = self
            .keys
            .iter()
            .map(|key| key.key_category(resolver).map(AxisValues::Category))
            .collect::<Result<_>>()?;
        let keys = GroupKeys::new(self.dimensions, columns)?;
        let values = match self.kind {
            BindingValueType::Numeric => CellValueData::Numeric(self.values.numeric(resolver)?),
            BindingValueType::Boolean => CellValueData::Boolean(self.values.boolean(resolver)?),
            BindingValueType::TextValues => CellValueData::Text(
                resolver
                    .literal_text(&self.values.reference)
                    .map_err(|e| self.values.context(e))?,
            ),
            _ => return Err(invalid("unknown cell table value type")),
        };
        CellValues::keyed(keys, values)
    }
}

pub(super) fn capture(
    source: &CellValues,
    context: &mut Capture,
    path: &str,
    role: &str,
) -> Result<Value> {
    let mut table = InlineTable::new();
    for (index, name) in ["row", "column"].into_iter().enumerate() {
        let GroupDimensionRef::Named(key) = &source.keys().dimensions()[index] else {
            return Err(invalid(format!(
                "{path}.{role}: expected a named row and column dimension"
            )));
        };
        table.insert(
            format!("{name}_field"),
            crate::recipe::capture::portable_key(key)?,
        );
        let alias = format!("{role}_{name}");
        let field = format!("{path}.{role}.{name}");
        let key = match &source.keys().columns()[index] {
            AxisValues::Category(v) => context.category(v, &alias, &field)?,
            AxisValues::Keys(v) => context.keys(&KeyValues::Raw(v.clone()), &alias, &field)?,
            AxisValues::Numeric(v) => context.numeric(v, &alias, &field)?,
            AxisValues::Instant(v) => context.temporal_instants(v, &alias, &field)?,
            AxisValues::Date(v) => context.temporal_dates(v, &alias, &field)?,
            AxisValues::Duration(v) => context.temporal_durations(v, &alias, &field)?,
        };
        table.insert(name, key);
    }
    let field = format!("{path}.{role}.values");
    let values = match source.values() {
        CellValueData::Boolean(v) => context.boolean(v, role, &field)?,
        CellValueData::Text(v) => context.text_values(v, role, &field)?,
        CellValueData::Numeric(v) => context.numeric(v, role, &field)?,
        CellValueData::Axis(_) | CellValueData::Duration(_) => {
            return Err(invalid("unsupported cell value axis"))
        }
    };
    table.insert("values", values);
    Ok(table.into())
}
