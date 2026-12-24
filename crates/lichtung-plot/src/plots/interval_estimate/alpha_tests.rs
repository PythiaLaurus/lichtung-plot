use super::*;

#[test]
fn point_interval_alpha_keeps_original_slots_through_category_order_and_unavailable_rows() {
    let source = Plot::point_interval(
        crate::CategoryValues::new("category", ["C", "A", "B"]).unwrap(),
        crate::NumericValues::nullable("estimate", [Some(3.0), None, Some(2.0)]),
        crate::data::Bounds::new(
            crate::NumericValues::nullable("lower", [Some(2.5), None, Some(1.5)]),
            crate::NumericValues::nullable("upper", [Some(3.5), None, Some(2.5)]),
        ),
    )
    .estimate_status([
        EstimateStatus::Estimated,
        EstimateStatus::NotEstimable,
        EstimateStatus::Estimated,
    ])
    .category_order(crate::coordinates::CategoryOrder::explicit(["A", "B", "C"]))
    .with_alpha(
        AlphaTarget::Point,
        crate::alpha::AlphaEncoding::observations(
            crate::alpha::AlphaValues::new("confidence", [0.0, 127.0 / 255.0, 1.0]).unwrap(),
        ),
    )
    .with_alpha(
        AlphaTarget::Line,
        crate::alpha::AlphaEncoding::observations(
            crate::alpha::AlphaValues::new(
                "interval confidence",
                [230.0 / 255.0, 99.0 / 255.0, 0.0],
            )
            .unwrap(),
        ),
    )
    .x_limits(0.0, 4.0)
    .erase();
    let operation = crate::font::canonical::OperationContext::new();
    let scope = crate::orchestrator::registration::Scope::new(
        source.description(),
        &operation,
        0,
        crate::layout::ComponentAddress::root()
            .child(crate::layout::AddressRole::PlotBody, 0)
            .unwrap(),
        crate::orchestrator::registration::RowSelection::Full,
        None,
        None,
    )
    .unwrap();
    let row_source =
        crate::data::source::RowSourceContext::new(source.description(), &scope, &operation);
    let (prepared, _, labels) = PreparedEstimate::new(
        source.description(),
        crate::data::PlotData::checked(source.description(), &scope, &row_source, &operation)
            .unwrap(),
        [],
        scope
            .numeric_binding(source.description(), &row_source, &operation)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(labels, ["A", "B", "C"]);
    assert_eq!(
        prepared
            .alphas
            .iter()
            .map(|alpha| alpha.slot)
            .collect::<Vec<_>>(),
        [1, 2, 0]
    );
    assert_eq!(prepared.primary_mark_count(), 2);
    assert_eq!(
        prepared
            .line_alphas
            .iter()
            .map(|alpha| alpha.slot)
            .collect::<Vec<_>>(),
        [1, 2, 0]
    );
}
