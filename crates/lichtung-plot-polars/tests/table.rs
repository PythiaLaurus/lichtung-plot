use lichtung_plot_polars::{plots::CellValue, AdapterError, Table};
use polars_core::prelude::*;

#[test]
fn table_reads_an_exact_integer_after_a_null_chunk() -> Result<(), AdapterError> {
    let mut ids = Series::new("id".into(), [None::<u64>]);
    ids.append(&Series::new("id".into(), [u64::MAX])).unwrap();
    let table = Table::new([&ids])?;
    assert_eq!(table.cell(0, 0)?.value(), &CellValue::Missing);
    assert_eq!(
        table.cell(1, 0)?.value(),
        &CellValue::Integer(u64::MAX.into())
    );
    Ok(())
}
