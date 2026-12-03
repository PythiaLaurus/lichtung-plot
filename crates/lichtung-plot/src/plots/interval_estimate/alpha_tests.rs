use super::*;

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one source-slot contract compares independent point/interval paints through ordering and unavailable rows"
)]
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
    let mut theme = crate::Theme::publication().resolve().unwrap();
    let interval = theme
        .marks
        .get_strokes()
        .get_summaries()
        .get_estimate_interval()
        .clone()
        .color(crate::Color::rgba(17, 41, 67, 0.0).unwrap())
        .unwrap()
        .width(40.0)
        .unwrap();
    let summaries = theme
        .marks
        .get_strokes()
        .get_summaries()
        .clone()
        .estimate_interval(interval)
        .unwrap();
    let strokes = theme
        .marks
        .get_strokes()
        .clone()
        .summaries(summaries)
        .unwrap();
    theme.marks = theme.marks.clone().strokes(strokes).unwrap();
    let text = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&theme, &text);
    assert_eq!(
        prepared.interval_ink(&theme).unwrap().to_bits(),
        40.0_f64.to_bits()
    );
    crate::orchestrator::with_prepared_plot_for_test(
        &source,
        &theme,
        |_| Ok(()),
        |chart, inputs, _theme, _operation, round| {
            let measurement = inputs.assignment_factory().assign(
                chart
                    .sizing_request()
                    .assigned_size()
                    .unwrap_or(crate::layout::RootSize::new(1, 1)),
            );
            let factory = inputs
                .plot_assignment_factory(&measurement, &inputs.plots[0].scope.id)
                .unwrap();
            let selected = crate::layout::interior::measure_for_test(
                &factory,
                crate::layout::PixelRect::new(40.0, 600.0, 40.0, 420.0),
                round,
            )
            .unwrap();
            let crate::layout::interior::MarkPayload::Estimate(payload) =
                &selected.marks.as_ref().unwrap().payload
            else {
                panic!("Estimate payload")
            };
            assert!(payload.rows[0].point.is_none());
            assert!(payload.rows[0].text.is_some());
            assert_eq!(
                payload.rows[1].point_style.color.get_alpha().to_bits(),
                1.0_f64.to_bits()
            );
            assert_eq!(
                payload.rows[2].point_style.color.get_alpha().to_bits(),
                0.0_f64.to_bits()
            );
            assert!(payload.rows[1].interval.is_some());
            assert!(payload.rows[2].interval.is_some());
            assert_eq!(
                payload.rows[1].interval_style.color,
                crate::Color::rgba(17, 41, 67, 0.0).unwrap()
            );
            assert_eq!(
                payload.rows[2].interval_style.color,
                crate::Color::rgba(17, 41, 67, 230.0 / 255.0).unwrap()
            );
            assert!(payload.rows[1].caps.iter().all(Option::is_some));
            assert!(payload.rows[2].caps.iter().all(Option::is_some));
        },
    )
    .unwrap();
}
