use lichtung_plot_ndarray::{data::DataPayload, stats::SummaryField, AdapterError, HorizontalBar};
use ndarray::array;

#[test]
fn independent_intervals_bind_direct_views_in_logical_order() -> Result<(), AdapterError> {
    let plot = HorizontalBar::estimates_with_intervals(
        array!["A", "B"].view(),
        array![20., -20.].view(),
        array![1., -3.].view(),
        array![3., -1.].view(),
    )?;
    let result = plot.stat_result()?;
    for (field, expected) in [
        (SummaryField::Estimate, [20., -20.]),
        (SummaryField::Lower, [1., -3.]),
        (SummaryField::Upper, [3., -1.]),
    ] {
        let DataPayload::Numeric(values) = result.values(field)? else {
            panic!("expected numeric summary");
        };
        assert_eq!(values.iter().collect::<Vec<_>>(), expected.map(Some));
    }
    assert!(result.values(SummaryField::N).is_err());
    Ok(())
}
