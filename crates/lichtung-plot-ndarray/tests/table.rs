use lichtung_plot_ndarray::{
    binding::{ArraySource, ColumnProjection},
    data::RawKey,
    plots::CellValue,
    AdapterError, Table,
};
use ndarray::{array, s};

#[test]
fn reversed_rectangular_selection_preserves_keys_order_and_source() -> Result<(), AdapterError> {
    let raw = array![[10_i64, 20, 30], [11, 21, 31]];
    let table = Table::from_data(raw.slice(s![..;-1, ..]), [2usize, 0])?;
    assert_eq!(table.table_shape(), (2, 2));
    assert_eq!(table.column_key(0)?, RawKey::from(2usize));
    assert_eq!(table.column_key(1)?, RawKey::from(0usize));
    assert!(table.column_header(0).is_err());
    for (slot, expected) in [31_i64, 11, 30, 10].into_iter().enumerate() {
        let row = slot / 2;
        let column = slot % 2;
        let cell = table.cell(row, column)?;
        assert_eq!(cell.value(), &CellValue::Integer(expected.into()));
        assert_eq!(cell.row_slot(), Some(row));
        assert_eq!(cell.source_slot(), Some(slot));
        let field = table.table_field(column)?.expect("bound field");
        assert_eq!(field.dtype(), Some("i64"));
        assert_eq!(
            field.key(),
            &RawKey::from(if column == 0 { 2usize } else { 0usize })
        );
    }
    let source = table.cell(0, 0)?.source().clone();
    assert_eq!(table.cell(1, 1)?.source(), &source);
    assert_eq!(source.source_shape(), &[2, 3]);
    assert_eq!(source.selected_shape(), &[2, 2]);
    assert_eq!(source.selected_indices(), Some(&[2, 0][..]));
    assert_eq!(
        source
            .selector()
            .and_then(lichtung_plot_ndarray::data::BindingSelector::get_indices),
        Some(&[2, 0][..])
    );
    Ok(())
}

#[test]
fn projections_keep_identities_exact_integers_and_distinct_absent_values(
) -> Result<(), AdapterError> {
    let counts = array![[9_007_199_254_740_992_u64], [9_007_199_254_740_993]];
    let labels = array![[""], ["A"]];
    let columns: [(usize, &dyn ArraySource); 2] = [(2, &counts.view()), (0, &labels.view())];
    let identities = [(2, "count"), (0, "station")];
    let projection = ColumnProjection::new((2, 3), &columns)?.with_identities(&identities)?;
    let table = Table::from_data(projection, [2usize, 0])?;
    assert_eq!(table.column_key(0)?, RawKey::from("count"));
    assert_eq!(table.column_key(1)?, RawKey::from("station"));
    assert_eq!(table.column_header(0)?.display_text().as_str(), "count");
    assert_eq!(table.column_header(1)?.display_text().as_str(), "station");
    assert_eq!(
        table.cell(0, 0)?.value(),
        &CellValue::Integer(9_007_199_254_740_992_u64.into())
    );
    assert_eq!(
        table.cell(1, 0)?.value(),
        &CellValue::Integer(9_007_199_254_740_993_u64.into())
    );
    assert_eq!(table.cell(0, 1)?.value(), &CellValue::Text(String::new()));
    assert_eq!(table.cell(1, 1)?.value(), &CellValue::Text("A".into()));
    assert_eq!(table.table_field(0)?.unwrap().dtype(), Some("u64"));
    assert_eq!(table.table_field(1)?.unwrap().dtype(), Some("str"));
    let source = table.cell(0, 0)?.source().clone();
    assert_eq!(table.cell(1, 1)?.source(), &source);
    assert_eq!(
        source.selected_keys(),
        Some(&[RawKey::from("count"), RawKey::from("station")][..])
    );

    let raw = array![[f64::NAN, 0.0], [3.0, 4.0]];
    let valid = array![[true, true], [true, false]];
    let table = Table::from_data((raw.view(), valid.view()), ..)?;
    let nan_cell = table.cell(0, 0)?;
    assert!(matches!(nan_cell.value(), CellValue::Float(value) if value.is_nan()));
    assert!(table.cell(0, 0)?.is_valid());
    assert_eq!(table.cell(0, 1)?.value(), &CellValue::Float(0.0));
    assert_eq!(table.cell(1, 1)?.value(), &CellValue::Missing);
    assert_eq!(
        table.cell(1, 1)?.source().selected_indices(),
        Some(&[0, 1][..])
    );
    Ok(())
}

#[test]
fn invalid_validity_shape_duplicate_and_missing_columns_fail_at_binding() {
    let raw = array![[1_i64, 2]];
    let narrow = array![[true]];
    let error = Table::from_data((raw.view(), narrow.view()), ..)
        .err()
        .expect("mismatched validity must fail");
    assert!(matches!(
        error,
        AdapterError::Shape {
            operation: "source validity",
            ref expected,
            ref actual,
        } if expected == &vec![1, 2] && actual == &vec![1, 1]
    ));

    let duplicate = Table::from_data(raw.view(), [1usize, 1])
        .err()
        .expect("duplicate selection must fail");
    assert!(duplicate.to_string().contains("duplicate column 1"));
    let missing = Table::from_data(raw.view(), [2usize])
        .err()
        .expect("out-of-range selection must fail");
    assert!(matches!(
        missing,
        AdapterError::Column {
            index: 2,
            columns: 2,
            ..
        }
    ));
}

#[test]
fn table_recipe_bridge_keeps_direct_vector_dtype_and_masks() -> Result<(), AdapterError> {
    use lichtung_plot_ndarray::recipe::RecipeFigure;
    use lichtung_plot_ndarray::{plots::TableColumn, Plot};

    let recipe = Plot::table_columns([TableColumn::new("rate", [1_u64])?])?.get_recipe()?;
    let binding = recipe.bindings()[0].name().to_owned();
    let values = array![9_007_199_254_740_993_u64, 7, 9_007_199_254_740_992];
    let present = array![true, false, true];
    let RecipeFigure::Table(table) = recipe.build_with([(
        binding.as_str(),
        (values.slice(s![..;-1]), present.slice(s![..;-1])),
    )])?
    else {
        panic!("table")
    };
    assert_eq!(
        table.cell(0, 0)?.value(),
        &CellValue::Integer(9_007_199_254_740_992_u64.into())
    );
    assert!(matches!(table.cell(1, 0)?.value(), CellValue::Missing));
    assert_eq!(
        table.cell(2, 0)?.value(),
        &CellValue::Integer(9_007_199_254_740_993_u64.into())
    );
    assert_eq!(table.table_field(0)?.unwrap().dtype(), Some("u64"));
    assert_eq!(table.column_key(0)?, RawKey::from("rate"));
    let short = array![true, false];
    assert!(recipe
        .build_with([(binding.as_str(), (values.view(), short.view()))])
        .is_err());

    let raw = array![[10_i64, 20], [11, 21]];
    let recipe = Table::from_data(raw.slice(s![..;-1, ..]), [1usize])?.get_recipe()?;
    let next = array![[1_i64, 2], [3, 4]];
    let RecipeFigure::Table(table) = recipe.build_with([("data", next.slice(s![..;-1, ..;-1]))])?
    else {
        panic!("table")
    };
    assert_eq!(table.cell(0, 0)?.value(), &CellValue::Integer(3_i64.into()));
    assert_eq!(table.table_field(0)?.unwrap().dtype(), Some("i64"));
    Ok(())
}

#[test]
fn physical_positions_follow_body_columns_without_relabelling_their_source(
) -> Result<(), AdapterError> {
    use lichtung_plot::{
        coordinates::AxisRef,
        units::{Quantity, Unit},
    };
    let data = array![[1_i64, 2, 3]];
    let table = Table::from_data(data.view(), [2usize, 0])?;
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
