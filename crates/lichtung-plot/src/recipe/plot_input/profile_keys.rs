//! Ordered group dimensions for supplied distributions and their auxiliary tables.

use toml_edit::{InlineTable, Value};

use super::{
    grammar, modes,
    position::{self, Position},
    BindingValueType, Capture, Group, Resolver,
};
use crate::{
    data::{AxisValues, GroupDimension, GroupDimensionRef, GroupKeys},
    input::Positions,
    recipe::codec::{array_items, field, invalid, Encode},
    Result,
};

const ROLES: [GroupDimension; 3] = [
    GroupDimension::Series,
    GroupDimension::FacetRow,
    GroupDimension::FacetColumn,
];

pub(super) struct ProfileKeyRefs {
    category: Position,
    dimension: Option<GroupDimensionRef>,
    columns: Vec<(GroupDimensionRef, Position)>,
}

impl ProfileKeyRefs {
    pub(super) fn read(group: &mut Group<'_, '_>) -> Result<Self> {
        let category = Position::read(group, false)?;
        let dimension = field(group.fields, "category_dimension", Some(None))?;
        let mut columns = Vec::new();
        if let Some(items) = group.fields.get("group_columns") {
            if ROLES
                .iter()
                .any(|role| group.fields.contains_key(role.name()))
            {
                return Err(invalid(
                    "group_columns replaces series, facet_row and facet_column",
                ));
            }
            let allowed = grammar::names(modes::GROUP_COLUMN);
            for (i, item) in array_items(items)?.enumerate() {
                crate::operation::check()?;
                let mut column =
                    group.nested_item(&format!("group_columns[{i}]"), item, &allowed)?;
                let dim = field(column.fields, "dimension", None)?;
                columns.push((dim, Position::read(&mut column, false)?));
            }
            if columns.is_empty() {
                return Err(invalid("group_columns requires at least one column"));
            }
        } else {
            for role in ROLES {
                if let Some(binding) = group.optional(role.name(), BindingValueType::Category)? {
                    columns.push((role.into(), Position::categorical(binding)));
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        if dimension
            .iter()
            .chain(columns.iter().map(|(dim, _)| dim))
            .any(|dim| !seen.insert(dim))
        {
            return Err(invalid("group dimensions must be distinct"));
        }
        Ok(Self {
            category,
            dimension,
            columns,
        })
    }

    pub(super) fn resolve(&self, resolver: &mut Resolver<'_>) -> Result<GroupKeys> {
        let cat = self.category.resolve(resolver)?;
        let mut dims = vec![self.dimension.clone().unwrap_or_else(|| cat.name().into())];
        let mut columns = vec![cat];
        for (dim, position) in &self.columns {
            dims.push(dim.clone());
            columns.push(position.resolve(resolver)?);
        }
        GroupKeys::new(dims, columns)
    }
}

// The short form fixes both the order and the types of its columns.
fn use_role_fields(keys: &GroupKeys) -> bool {
    let mut remaining = ROLES.into_iter();
    keys.dimensions()
        .iter()
        .zip(keys.columns())
        .skip(1)
        .all(|(dim, column)| {
            matches!(column, AxisValues::Category(_) | AxisValues::Keys(_))
                && remaining.any(|role| *dim == GroupDimensionRef::Role(role))
        })
}

pub(super) fn capture_profile_keys(
    keys: &GroupKeys,
    prefix: &str,
    fields: &mut InlineTable,
    context: &mut Capture,
) -> Result<()> {
    let position = Positions::new(keys.columns()[0].clone());
    position::capture(&position, prefix, fields, context)?;
    fields.insert("category_dimension", keys.dimensions()[0].encode());
    let extras = keys.dimensions().iter().zip(keys.columns()).skip(1);
    if use_role_fields(keys) {
        for (dim, column) in extras {
            let GroupDimensionRef::Role(role) = dim else {
                unreachable!("checked role fields")
            };
            let name = role.name();
            let position = Positions::new(column.clone());
            fields.insert(
                name,
                context.category(position.groups(false)?, name, &format!("{prefix}.{name}"))?,
            );
        }
    } else {
        let mut columns = toml_edit::Array::new();
        for (i, (dimension, column)) in extras.enumerate() {
            let mut declaration = InlineTable::new();
            declaration.insert("dimension", dimension.encode());
            position::capture(
                &Positions::new(column.clone()),
                &format!("{prefix}.group_columns[{i}]"),
                &mut declaration,
                context,
            )?;
            columns.push(Value::InlineTable(declaration));
        }
        fields.insert("group_columns", Value::Array(columns));
    }
    Ok(())
}
