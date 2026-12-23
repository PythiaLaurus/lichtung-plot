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

fn native_table_column(column: &Column) -> Result<crate::plots::TableColumn> {
    crate::frontend::table_column(column, None).map_err(native_error)
}

fn table_provider_lazy<'a>(
    len: usize,
    vector: impl Fn() -> Result<BindingObject<'a>> + 'a,
    table: impl Fn() -> Result<crate::plots::TableColumn> + 'a,
) -> BindingObject<'a> {
    BindingObject::with_table_column(BindingObject::deferred(vector), len, table)
}

fn table_provider(column: &Column) -> BindingObject<'_> {
    table_provider_lazy(
        column.len(),
        move || recipe_column(column),
        move || native_table_column(column),
    )
}

fn series_provider(series: &Series) -> BindingObject<'_> {
    table_provider_lazy(
        series.len(),
        move || recipe_column(&Column::from(series.clone())),
        move || native_table_column(&Column::from(series.clone())),
    )
}

/// Snapshot one actual Polars column through the same recipe bridge.
#[doc(hidden)]
pub fn recipe_column<'a>(column: &Column) -> Result<BindingObject<'a>> {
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
    Ok(BindingObject::typed_keys(primitive_keys(column)?, logical))
}

pub(crate) fn primitive_keys(column: &Column) -> Result<RawKeyValues> {
    let name = column.name().as_str();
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
    RawKeyValues::nullable(name, values)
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
                    table_provider(value),
                )
            })
            .collect();
        Ok(BindingObject::table(self.height(), fields))
    }
}

impl BindingInput<PolarsBinding> for &Column {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(table_provider(self))
    }
}
impl BindingInput<PolarsBinding> for &Series {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(series_provider(self))
    }
}

macro_rules! ordered_columns {
    ($type:ty,$function:ident,$provider:expr) => {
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
                        ($provider)(column),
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
ordered_columns!(Column, ordered_native_columns, table_provider);
ordered_columns!(Series, ordered_native_series, series_provider);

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
    use crate::{data::DataRole, recipe::RecipeFigure, Line};
    use polars_core::prelude::df;

    #[test]
    fn text_fields_map_duplicate_headers_to_polars_keys_before_memory_override(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use crate::recipe::{BindingSelector, BindingSource};
        let frame = df!("t" => [0., 1.], "x" => [1.25, 2.25])?;
        let mut recipe = Line::from_data(&frame, "t", "x")?.get_recipe()?;
        let source = BindingSource::file(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/repeated.csv"
        ))
        .schema([
            (BindingSelector::key("t"), "u8"),
            (BindingSelector::index(-1), "i16"),
        ])
        .field_null_values([(BindingSelector::index(2), ["NA"])])
        .key_map([("x", BindingSelector::index(-1))]);
        recipe.set_binding_source("data", source)?;
        let RecipeFigure::Line(file) = recipe.build()? else {
            panic!("line")
        };
        assert_eq!(
            file.data(DataRole::Y)?
                .numeric()?
                .iter()
                .collect::<Vec<_>>(),
            [None, Some(-3.)]
        );
        let RecipeFigure::Line(memory) = recipe.build_with([("data", &frame)])? else {
            panic!("line")
        };
        assert_eq!(
            memory.data(DataRole::Y)?.numeric()?.get(1),
            Some(Some(2.25))
        );
        Ok(())
    }

    #[test]
    fn matrix_numeric_policy_uses_original_named_column() {
        use crate::{formatting::NumericTarget, Matrix, NumericFormat};
        let data = df!("rain"=>[1., 2., 4.],"temperature"=>[3., 1., 6.]).unwrap();
        let format = NumericFormat::default().prefix("selected:").unwrap();
        let matrix = Matrix::from_data(&data, ["temperature", "rain"])
            .unwrap()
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
        use crate::{data::DataPayload, output::Format, Heatmap, Matrix};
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
        let updated = df!("label"=>["North","South"],"b"=>[5.,7.],"a"=>[2.,4.]).unwrap();
        let RecipeFigure::Heatmap(built) = recipe.build_with([("data", &updated)]).unwrap() else {
            panic!("heatmap")
        };
        let svg = built.encode(Format::svg().preserve_text(true)).unwrap();
        let text = std::str::from_utf8(&svg).unwrap();
        assert!(text.contains("North") && text.contains("South") && !text.contains("Alpha"));

        let columns = [table.column("b").unwrap(), table.column("a").unwrap()];
        let plot = Matrix::new(columns.as_slice())
            .unwrap()
            .column_labels(["First", "Second"])
            .unwrap()
            .size(900, 650);
        let recipe = plot.get_recipe().unwrap();
        let next = [updated.column("b").unwrap(), updated.column("a").unwrap()];
        let RecipeFigure::Matrix(built) = recipe.build_with([("variables", next)]).unwrap() else {
            panic!("matrix")
        };
        let data = built.data(DataRole::Variables).unwrap();
        let DataPayload::Variables(vars) = data.value() else {
            panic!("matrix variables")
        };
        let [first, second] = vars.variables() else {
            panic!("two ordered columns")
        };
        assert_eq!(
            first.values.iter().collect::<Vec<_>>(),
            [Some(5.), Some(7.)]
        );
        assert_eq!(
            second.values.iter().collect::<Vec<_>>(),
            [Some(2.), Some(4.)]
        );
        let svg = built.encode(Format::svg().preserve_text(true)).unwrap();
        let text = std::str::from_utf8(&svg).unwrap();
        assert!(text.contains("First") && text.contains("Second"));
    }
}
