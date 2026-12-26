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

#[test]
fn anonymous_bar_columns_keep_distinct_cell_addresses() -> Result<(), AdapterError> {
    use lichtung_plot_ndarray::{data::MemberAddress, Bar};

    let data = array![[0.25, 2., 1., 3.], [0.5, 4., 2., 6.]];
    // Both error arms use the same cell. The other three columns are independent.
    let plot =
        Bar::spans_with_offsets_from_data(data.view(), 1usize, 2usize, 3usize, 0usize, 0usize)?
            .source_rows(array![29, 17].view())?;
    let result = plot.stat_result()?;
    let origins = result.get_members(SummaryField::Lower)?[1]
        .as_ref()
        .unwrap();
    let mut columns = Vec::new();
    for entry in origins.entries() {
        let [member] = entry.members().unwrap() else {
            panic!("expected one occurrence of each contributing cell");
        };
        let MemberAddress::Index(index) = member.address() else {
            panic!("lost the anonymous source column");
        };
        assert_eq!(member.row_id(), Some(17));
        columns.push(index.clone());
    }
    columns.sort_unstable();
    assert_eq!(columns, [vec![1, 0], vec![1, 1], vec![1, 2], vec![1, 3]]);
    Ok(())
}
