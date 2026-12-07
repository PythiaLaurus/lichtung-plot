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
    match dtype {
        DataType::Date => {
            let dates =
                crate::input::bind_polars_date(column, "recipe values").map_err(native_error)?;
            let raw = RawKeyValues::nullable(
                dates.name(),
                dates.iter().map(|value| value.map(RawKey::Date)),
            )?;
            return Ok(BindingObject::keys(raw, false));
        }
        DataType::Datetime(unit, tz) => {
            let times = crate::input::bind_polars_datetime(
                column,
                *unit,
                tz.as_ref().map(|zone| zone.as_str()),
                "recipe values",
            )
            .map_err(native_error)?;
            let raw = RawKeyValues::nullable(
                times.name(),
                times
                    .iter()
                    .map(|value| value.cloned().map(RawKey::Instant)),
            )?;
            return Ok(BindingObject::keys(raw, false));
        }
        DataType::Duration(unit) => {
            let durations = crate::input::bind_polars_duration(column, *unit, "recipe values")
                .map_err(native_error)?;
            let raw = RawKeyValues::nullable(
                durations.name(),
                durations.iter().map(|value| value.map(RawKey::Duration)),
            )?;
            return Ok(BindingObject::keys(raw, false));
        }
        _ => {}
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

macro_rules! ordered_columns {
    ($type:ty,$function:ident,$convert:expr) => {
        fn $function<'a>(columns: &[&'a $type]) -> Result<BindingObject<'a>> {
            let rows = columns
                .first()
                .ok_or_else(|| Error::Data("at least one variable is required".into()))?
                .len();
            let fields = columns
                .iter()
                .copied()
                .map(|column| {
                    if column.len() != rows {
                        return Err(Error::Data(
                            "ordered recipe variables must align on their actual row axis".into(),
                        ));
                    }
                    Ok(BindingField::new(
                        Some(RawKey::from(column.name().as_str())),
                        column.name().as_str(),
                        column.dtype().is_primitive_numeric(),
                        BindingObject::deferred(move || $convert(column)),
                    ))
                })
                .collect::<Result<_>>()?;
            Ok(BindingObject::table(rows, fields))
        }

        impl BindingInput<PolarsBinding> for &[&$type] {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                $function(self)
            }
        }
        impl<const N: usize> BindingInput<PolarsBinding> for [&$type; N] {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                $function(self.as_slice())
            }
        }
        impl<const N: usize> BindingInput<PolarsBinding> for &[&$type; N] {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                $function(self.as_slice())
            }
        }
    };
}
ordered_columns!(Column, ordered_native_columns, recipe_column);
ordered_columns!(Series, ordered_native_series, |series: &Series| {
    recipe_column(&Column::from(series.clone()))
});

impl<K: crate::kind::Marker> BindingInput<PolarsBinding> for &crate::frontend::PlotAdapter<'_, K> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::content((*self).into()))
    }
}
impl<K: crate::kind::Marker> BindingInput<PolarsBinding> for crate::frontend::PlotAdapter<'_, K> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::content(self.into()))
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
    fn matrix_numeric_policy_uses_original_named_column() {
        use crate::{formatting::NumericTarget, output::Format, Matrix, NumericFormat};
        let data = df!("rain"=>[1., 2., 4.],"temperature"=>[3., 1., 6.]).unwrap();
        let format = NumericFormat::default().prefix("selected:").unwrap();
        let matrix = Matrix::from_data(&data, ["temperature", "rain"])
            .unwrap()
            .size(1000, 850)
            .matrix_tick_format("rain", format.clone())
            .unwrap();
        assert_eq!(
            matrix
                .get_numeric_format(NumericTarget::matrix_tick("rain"))
                .unwrap(),
            Some(&format)
        );
        assert!(matrix
            .get_numeric_format(NumericTarget::matrix_tick(1))
            .is_err());
        assert!(String::from_utf8_lossy(
            &matrix.encode(Format::svg().preserve_text(true)).unwrap()
        )
        .contains("selected:"));
        let matrix = matrix
            .numeric_format(None, NumericTarget::matrix_tick("rain"))
            .unwrap();
        assert!(matrix
            .get_numeric_format(NumericTarget::matrix_tick("rain"))
            .unwrap()
            .is_none());
    }

    #[test]
    fn style_application_keeps_the_adapter_lookup_context() {
        use crate::{formatting::NumericTarget, recipe::PlotRecipeScope, NumericFormat, Theme};
        let january = df!("day"=>[0.,1.],"mean"=>[20.,21.]).unwrap();
        let february = df!("day"=>[4.,5.],"mean"=>[24.,26.],"record"=>[101_u64,102]).unwrap();
        let source = Line::from_data(&january, "day", "mean").unwrap();
        let target = Line::from_data(&february, "day", "mean").unwrap();
        let id = "record";
        let format = NumericFormat::from_specifier(".1f").unwrap();
        let style = source
            .numeric_format(&format, NumericTarget::X_TICK)
            .unwrap()
            .theme(Theme::nature())
            .get_recipe_with_scope(PlotRecipeScope::Style)
            .unwrap();
        let updated = target
            .default_theme(Theme::chi())
            .apply_style(&style)
            .unwrap()
            .source_rows(id)
            .unwrap();
        assert_eq!(
            updated.get_numeric_format(NumericTarget::X_TICK).unwrap(),
            Some(&format)
        );
        assert_eq!(updated.get_theme(), Some(&Theme::nature()));
        assert_eq!(updated.get_default_theme(), Some(&Theme::chi()));
        assert_eq!(
            updated
                .data(DataRole::Y)
                .unwrap()
                .numeric()
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            [Some(24.), Some(26.)]
        );
        let updated = updated.x_tick_format(None);
        assert!(updated
            .get_numeric_format(NumericTarget::X_TICK)
            .unwrap()
            .is_none());
        let recipe = updated.get_recipe().unwrap();
        assert_eq!(recipe.bindings().len(), 1);
        assert!(recipe.bindings()[0]
            .requirements()
            .iter()
            .any(|role| role.role() == "plot.source_rows"));
    }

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
    #[test]
    fn dynamic_indexed_recipe_keeps_single_column_row_scope_when_width_changes() {
        use crate::data::{BindingGeneration, BindingSelector};
        let original = df!("A"=>[1.,2.,3.],"site"=>["north","south","north"]).unwrap();
        let plot = Line::indexed_numeric_from_data(&original)
            .unwrap()
            .hue("site")
            .unwrap();
        let recipe = plot.get_recipe().unwrap();
        assert_eq!(recipe.bindings().len(), 1);
        assert!(recipe.bindings()[0]
            .requirements()
            .iter()
            .any(|r| r.role() == "plot.input.indexed.y"
                && r.selector() == &BindingSelector::NumericOnly));
        let replacement =
            df!("B"=>[7.,8.,9.,10.],"site"=>["north","south","north","south"],"A"=>[2.,3.,4.,5.])
                .unwrap();
        let RecipeFigure::Line(built) = recipe.build_with([("data", &replacement)]).unwrap() else {
            panic!("Line")
        };
        let x = built.data(DataRole::X).unwrap().numeric().unwrap();
        assert_eq!(
            x.get_source().generation(),
            Some(BindingGeneration::RowPosition)
        );
        assert_eq!(
            x.iter().collect::<Vec<_>>(),
            [
                Some(0.),
                Some(0.),
                Some(1.),
                Some(1.),
                Some(2.),
                Some(2.),
                Some(3.),
                Some(3.)
            ]
        );
        let y = built.data(DataRole::Y).unwrap().numeric().unwrap();
        assert_eq!(
            y.iter().collect::<Vec<_>>(),
            [
                Some(7.),
                Some(2.),
                Some(8.),
                Some(3.),
                Some(9.),
                Some(4.),
                Some(10.),
                Some(5.)
            ]
        );
        let group = built.data(DataRole::Group).unwrap().category().unwrap();
        assert_eq!(
            group.iter().collect::<Vec<_>>(),
            [
                Some("B"),
                Some("A"),
                Some("B"),
                Some("A"),
                Some("B"),
                Some("A"),
                Some("B"),
                Some("A")
            ]
        );
        let hue = built.data(DataRole::Hue).unwrap().category().unwrap();
        assert_eq!(
            hue.iter().collect::<Vec<_>>(),
            [
                Some("north"),
                Some("north"),
                Some("south"),
                Some("south"),
                Some("north"),
                Some("north"),
                Some("south"),
                Some("south")
            ]
        );
        assert_eq!(built.get_recipe().unwrap().bindings().len(), 1);
    }
    #[test]
    fn heatmap_bound_row_labels_and_direct_ordered_matrix_columns_rebuild() {
        use crate::{Heatmap, Matrix};
        let table = df!("a"=>[1.,2.,3.],"b"=>[3.,4.,6.],"label"=>["Alpha","Beta","Gamma"]).unwrap();
        let plot = Heatmap::from_data(&table, ["b", "a"])
            .unwrap()
            .row_labels("label")
            .unwrap()
            .size(900, 650);
        let recipe = plot.get_recipe().unwrap();
        assert_eq!(recipe.bindings().len(), 1);
        assert_eq!(
            recipe.bindings()[0]
                .requirements()
                .iter()
                .find(|r| r.role() == "plot.labels.row_labels")
                .unwrap()
                .shape(),
            ["plot.rows"]
        );
        let RecipeFigure::Heatmap(built) = recipe.build_with([("data", &table)]).unwrap() else {
            panic!("heatmap")
        };
        assert_eq!(
            built
                .render()
                .unwrap()
                .encode(lichtung_plot::output::Format::png())
                .unwrap(),
            plot.render()
                .unwrap()
                .encode(lichtung_plot::output::Format::png())
                .unwrap()
        );
        let columns = [table.column("b").unwrap(), table.column("a").unwrap()];
        let plot = Matrix::new(columns.as_slice())
            .unwrap()
            .column_labels(["First", "Second"])
            .unwrap()
            .size(900, 650);
        let recipe = plot.get_recipe().unwrap();
        let RecipeFigure::Matrix(built) = recipe.build_with([("variables", columns)]).unwrap()
        else {
            panic!("matrix")
        };
        assert_eq!(
            built
                .render()
                .unwrap()
                .encode(lichtung_plot::output::Format::png())
                .unwrap(),
            plot.render()
                .unwrap()
                .encode(lichtung_plot::output::Format::png())
                .unwrap()
        );
    }
}
