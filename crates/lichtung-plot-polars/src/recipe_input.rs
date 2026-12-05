//! Adopt actual Polars dtype and field metadata, snapshotting only selected
//! fields and retaining exact integer identities.

use polars_core::prelude::{AnyValue, Column, DataFrame, DataType, Series};

use crate::{
    data::{RawKey, RawKeyValues},
    recipe::{BindingColumnType, BindingField, BindingInput, BindingObject},
    Error, Result,
};

/// Inferred marker for the Polars source protocol.
#[doc(hidden)]
pub struct PolarsBinding;

fn native_error(error: crate::AdapterError) -> Error {
    match error {
        crate::AdapterError::Native { source, .. } | crate::AdapterError::Plot(source) => source,
        error => Error::Data(error.to_string().into()),
    }
}

/// Snapshot one actual Polars column through the same recipe bridge.
#[doc(hidden)]
pub fn recipe_column<'a>(column: &Column) -> Result<BindingObject<'a>> {
    let name = column.name().as_str();
    let dtype = column.dtype();
    if matches!(
        dtype,
        DataType::String | DataType::Categorical(..) | DataType::Enum(..)
    ) {
        return crate::category::categories(column)
            .map(BindingObject::category)
            .map_err(native_error);
    }
    let logical = if dtype.is_primitive_numeric() {
        BindingColumnType::Numeric
    } else if *dtype == DataType::Boolean {
        BindingColumnType::Boolean
    } else if *dtype == DataType::Null {
        BindingColumnType::Null
    } else {
        return Err(native_error(crate::error::unsupported(
            column,
            "recipe values",
        )));
    };
    let mut values = crate::snapshot::buffer(column, "recipe values").map_err(native_error)?;
    for index in 0..column.len() {
        let value = column
            .get(index)
            .map_err(|error| native_error(crate::error::polars(column, error)))?;
        if value.is_null() {
            values.push(None);
            continue;
        }
        values.push(Some(match value {
            AnyValue::Boolean(value) => RawKey::Boolean(value),
            AnyValue::Int8(value) => RawKey::Integer(value.into()),
            AnyValue::Int16(value) => RawKey::Integer(value.into()),
            AnyValue::Int32(value) => RawKey::Integer(value.into()),
            AnyValue::Int64(value) => RawKey::Integer(value.into()),
            AnyValue::Int128(value) => RawKey::Integer(value.into()),
            AnyValue::UInt8(value) => RawKey::Integer(value.into()),
            AnyValue::UInt16(value) => RawKey::Integer(value.into()),
            AnyValue::UInt32(value) => RawKey::Integer(value.into()),
            AnyValue::UInt64(value) => RawKey::Integer(value.into()),
            AnyValue::UInt128(value) => RawKey::Integer(value.into()),
            AnyValue::Float16(value) => RawKey::Float(f64::from(value)),
            AnyValue::Float32(value) => RawKey::Float(f64::from(value)),
            AnyValue::Float64(value) => RawKey::Float(value),
            _ => {
                return Err(native_error(crate::error::unsupported(
                    column,
                    "recipe values",
                )))
            }
        }));
    }
    Ok(BindingObject::typed_keys(
        RawKeyValues::nullable(name, values)?,
        logical,
    ))
}

impl BindingInput<PolarsBinding> for &DataFrame {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        let fields = self
            .columns()
            .iter()
            .map(|value| {
                BindingField::new(
                    Some(RawKey::from(value.name().as_str())),
                    value.name().as_str(),
                    value.dtype().is_primitive_numeric(),
                    BindingObject::deferred(move || recipe_column(value)),
                )
            })
            .collect();
        Ok(BindingObject::table(self.height(), fields))
    }
}

impl BindingInput<PolarsBinding> for &Column {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        recipe_column(self)
    }
}
impl BindingInput<PolarsBinding> for &Series {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        recipe_column(&Column::from((*self).clone()))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        data::DataRole,
        recipe::{Bindings, RecipeFigure},
        Line,
    };
    use polars_core::prelude::df;

    #[test]
    fn borrowed_polars_recipe_arguments_keep_named_selection() {
        let original = df!("day"=>[0.,2.],"mean"=>[20.,23.]).unwrap();
        let mut recipe = Line::from_data(&original, "day", "mean")
            .unwrap()
            .get_recipe()
            .unwrap();
        assert_eq!(recipe.bindings()[0].name(), "data");
        recipe.rename_binding("data", "trend").unwrap();
        let updated = df!("mean"=>[21.,22.,24.],"day"=>[0.,1.,2.]).unwrap();
        let RecipeFigure::Line(plot) = recipe.build_with([("trend", &updated)]).unwrap() else {
            panic!("Line")
        };
        let values = plot.data(DataRole::Y).unwrap().numeric().unwrap();
        assert_eq!(
            values.iter().collect::<Vec<_>>(),
            [Some(21.), Some(22.), Some(24.)]
        );
        assert_eq!(values.field_key(), Some(&"mean".into()));
        assert_eq!(plot.get_recipe().unwrap().bindings()[0].name(), "trend");

        let direct = Line::new(
            original.column("day").unwrap(),
            original.column("mean").unwrap(),
        )
        .unwrap()
        .get_recipe()
        .unwrap();
        let registry = Bindings::new()
            .bind("x", updated.column("day").unwrap())
            .unwrap()
            .bind("y", updated.column("mean").unwrap())
            .unwrap();
        assert!(direct.build_with(&registry).is_ok());
    }
}
