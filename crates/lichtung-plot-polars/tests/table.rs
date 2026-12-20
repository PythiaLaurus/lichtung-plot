use lichtung_plot_polars::{
    data::{Duration, RawKey},
    plots::CellValue,
    AdapterError, Table,
};
use polars_core::prelude::*;

fn frame() -> DataFrame {
    let mut counts = Series::new(
        "n".into(),
        [Some(9_007_199_254_740_992_u64), None].as_slice(),
    );
    counts
        .append(&Series::new("n".into(), [9_007_199_254_740_993_u64]))
        .unwrap();
    let station = Series::new("station".into(), [Some(""), None, Some("B")]);
    let rate = Series::new("rate".into(), [Some(f64::NAN), None, Some(-0.0)]);
    let day = Int32Chunked::new("day".into(), [0, 10, -1])
        .into_date()
        .into_column();
    let instant = Int64Chunked::new("instant".into(), [0, 1_000, -1_000])
        .into_datetime(
            TimeUnit::Microseconds,
            Some(polars_core::prelude::TimeZone::UTC),
        )
        .into_column();
    let local = Int64Chunked::new("local".into(), [0, 1_500, -1])
        .into_datetime(TimeUnit::Microseconds, None)
        .into_column();
    let elapsed = Int64Chunked::new("elapsed".into(), [1_500, 2_500, -2])
        .into_duration(TimeUnit::Microseconds)
        .into_column();
    let nested = Column::full_null(
        "nested".into(),
        3,
        &DataType::List(Box::new(DataType::Int64)),
    );
    DataFrame::new_infer_height(vec![
        station.into_column(),
        counts.into_column(),
        rate.into_column(),
        day,
        instant,
        local,
        elapsed,
        nested,
    ])
    .unwrap()
}

#[test]
fn selected_columns_keep_exact_values_order_dtypes_units_and_shared_source(
) -> Result<(), AdapterError> {
    let data = frame();
    let table = Table::from_data(
        &data,
        ["n", "station", "rate", "day", "instant", "local", "elapsed"],
    )?;
    assert_eq!(table.table_shape(), (3, 7));
    for (slot, key) in ["n", "station", "rate", "day", "instant", "local", "elapsed"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(table.column_key(slot)?, RawKey::from(key));
        assert_eq!(table.table_field(slot)?.unwrap().key(), &RawKey::from(key));
        assert_eq!(table.column_header(slot)?.display_text().as_str(), key);
    }
    assert_eq!(table.table_field(0)?.unwrap().dtype(), Some("UInt64"));
    assert_eq!(table.table_field(1)?.unwrap().dtype(), Some("String"));
    assert_eq!(table.table_field(2)?.unwrap().dtype(), Some("Float64"));
    assert_eq!(table.table_field(3)?.unwrap().dtype(), Some("Date"));
    assert_eq!(
        table.table_field(4)?.unwrap().dtype(),
        Some("Datetime('μs', 'UTC')")
    );
    assert_eq!(table.table_field(4)?.unwrap().unit(), Some("us"));
    assert_eq!(table.table_field(6)?.unwrap().unit(), Some("us"));

    assert_eq!(
        table.cell(0, 0)?.value(),
        &CellValue::Integer(9_007_199_254_740_992_u64.into())
    );
    assert_eq!(
        table.cell(2, 0)?.value(),
        &CellValue::Integer(9_007_199_254_740_993_u64.into())
    );
    assert!(matches!(table.cell(1, 0)?.value(), CellValue::Missing));
    assert_eq!(table.cell(0, 1)?.value(), &CellValue::Text(String::new()));
    assert!(matches!(table.cell(1, 1)?.value(), CellValue::Missing));
    assert!(matches!(
        table.cell(0, 2)?.value(),
        CellValue::Float(value) if value.is_nan()
    ));
    assert!(matches!(table.cell(1, 2)?.value(), CellValue::Missing));
    assert!(matches!(
        table.cell(2, 2)?.value(),
        CellValue::Float(value) if *value == 0.0 && value.is_sign_negative()
    ));
    assert!(matches!(table.cell(0, 3)?.value(), CellValue::Date(_)));
    assert_eq!(
        table.cell(1, 5)?.value(),
        &CellValue::LocalTimestamp(
            lichtung_plot_polars::data::LocalTimestamp::new(
                lichtung_plot_polars::data::Date::new(1970, 1, 1).unwrap(),
                0,
                0,
                0,
                1_500_000,
            )
            .unwrap()
        )
    );
    assert_eq!(
        table.cell(0, 6)?.value(),
        &CellValue::Duration(Duration::from_nanos(1_500_000))
    );
    assert!(matches!(table.cell(0, 4)?.value(), CellValue::Instant(_)));

    let source = table.cell(0, 0)?.source().clone();
    assert_eq!(table.cell(2, 6)?.source(), &source);
    assert_eq!(source.source_shape(), &[3, 8]);
    assert_eq!(source.selected_shape(), &[3, 7]);
    assert_eq!(source.selected_indices(), Some(&[1, 0, 2, 3, 4, 5, 6][..]));
    assert_eq!(table.cell(2, 6)?.source_slot(), Some(20));
    Ok(())
}

#[test]
fn independent_columns_and_failures_keep_names_dtypes_and_no_coercion() -> Result<(), AdapterError>
{
    let data = frame();
    let direct = Table::new([data.column("station").unwrap(), data.column("n").unwrap()])?;
    assert_eq!(direct.column_key(0)?, RawKey::from("station"));
    assert_eq!(direct.column_key(1)?, RawKey::from("n"));
    let left = direct.cell(0, 0)?.source().clone();
    let right = direct.cell(0, 1)?.source().clone();
    assert_ne!(left.reference(), right.reference());
    assert_eq!(left.selector(), None);
    assert_eq!(right.selector(), None);
    assert_eq!(left.selected_shape(), &[3]);
    assert_eq!(right.selected_shape(), &[3]);

    let duplicated = Table::new([data.column("n").unwrap(), data.column("n").unwrap()])
        .err()
        .expect("duplicate field identity must fail");
    assert!(duplicated.to_string().contains("duplicate key"));

    let short = Column::new("short".into(), [1_u64, 2]);
    let mismatch = Table::new([data.column("n").unwrap(), &short])
        .err()
        .expect("mismatched column lengths must fail");
    assert!(matches!(
        mismatch,
        AdapterError::Length {
            ref name,
            expected: 3,
            actual: 2,
            ..
        } if name == "short"
    ));

    let nested = Table::from_data(&data, ["nested"])
        .err()
        .expect("unsupported dtype must fail");
    assert!(matches!(
        nested,
        AdapterError::UnsupportedDtype {
            ref name,
            dtype: DataType::List(_),
            channel: "table values",
        } if name == "nested"
    ));

    let selected = Table::from_data(&data, ["n", "station"])?;
    assert_eq!(selected.column_key(1)?, RawKey::from("station"));
    let unknown = Table::from_data(&data, ["absent"])
        .err()
        .expect("unknown field must fail");
    assert!(unknown.to_string().contains("absent"));
    Ok(())
}

#[test]
fn table_recipe_bridge_keeps_polars_column_dtype_and_categories() -> Result<(), AdapterError> {
    use lichtung_plot_polars::recipe::RecipeFigure;

    let categorical = |values: [Option<&str>; 2]| -> Column {
        Series::new("cat".into(), values)
            .strict_cast(&DataType::from_categories(Categories::new(
                "cat".into(),
                "test".into(),
                CategoricalPhysical::U8,
            )))
            .unwrap()
            .into_column()
    };
    let source = DataFrame::new_infer_height(vec![
        Series::new("n".into(), [Some(9_007_199_254_740_993_u64), None]).into_column(),
        categorical([Some("A"), None]),
    ])
    .unwrap();
    let recipe = Table::from_data(&source, ["n", "cat"])?.get_recipe()?;
    let next = DataFrame::new_infer_height(vec![
        Series::new("n".into(), [Some(9_007_199_254_740_992_u64), Some(1)]).into_column(),
        categorical([Some("C"), Some("A")]),
    ])
    .unwrap();
    let RecipeFigure::Table(table) = recipe.build_with([("data", &next)])? else {
        panic!("table")
    };
    assert_eq!(table.table_field(0)?.unwrap().dtype(), Some("UInt64"));
    assert!(table
        .table_field(1)?
        .unwrap()
        .dtype()
        .unwrap()
        .starts_with("Categorical"));
    assert_eq!(
        table.cell(0, 0)?.value(),
        &CellValue::Integer(9_007_199_254_740_992_u64.into())
    );
    assert_eq!(
        table.cell(0, 1)?.value(),
        &CellValue::Category(RawKey::from("C"))
    );
    Ok(())
}

#[test]
fn physical_positions_follow_body_columns_without_relabelling_their_source(
) -> Result<(), AdapterError> {
    use lichtung_plot::{
        coordinates::AxisRef,
        units::{Quantity, Unit},
    };
    let data = frame();
    let table = Table::from_data(&data, ["n", "station"])?;
    let key = table.column_key(0)?;
    let table = table
        .align_columns("clock", AxisRef::X, [0., 1.])?
        .column_position_reference("s")?;
    assert_eq!(
        table.get_column_position_references().unwrap()[1],
        Unit::parse("s")?
    );
    let table = table.align_columns(
        "clock",
        AxisRef::X,
        [Quantity::new(500., "ms")?, Quantity::new(1., "s")?],
    )?;
    assert_eq!(
        table.get_column_position_references().unwrap()[0],
        Unit::parse("ms")?
    );
    assert_eq!(table.column_key(0)?, key);
    assert!(table.get_column_position_unit().is_none());
    Ok(())
}
