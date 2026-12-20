use lichtung_plot_polars::{data::DataPayload, stats::SummaryField, AdapterError, Bar};
use polars_core::prelude::{Column, DataFrame};

#[test]
fn independent_intervals_bind_named_columns_without_reducing_them() -> Result<(), AdapterError> {
    let frame = DataFrame::new_infer_height(vec![
        Column::new("category".into(), ["A"]),
        Column::new("mean".into(), [20.]),
        Column::new("q1".into(), [1.]),
        Column::new("q3".into(), [3.]),
    ])
    .unwrap();
    let result = Bar::estimates_with_intervals_from_data(&frame, "category", "mean", "q1", "q3")?
        .stat_result()?;
    for (field, expected) in [
        (SummaryField::Estimate, 20.),
        (SummaryField::Lower, 1.),
        (SummaryField::Upper, 3.),
    ] {
        let DataPayload::Numeric(values) = result.values(field)? else {
            panic!("expected numeric summary");
        };
        assert_eq!(values.get(0), Some(Some(expected)));
    }
    assert!(result.values(SummaryField::N).is_err());
    Ok(())
}
