#![allow(
    clippy::float_cmp,
    reason = "validate exact retained finite opacity coefficients"
)]

use super::*;
use crate::alpha::{AlphaEncoding, AlphaValues};
use crate::{plots::BarInput, CategoryValues, NumericValues};

#[test]
fn uncertainty_alpha_matches_aggregate_keys_after_faceting() {
    let category =
        CategoryValues::new("category", ["B", "B", "A", "A", "B", "B", "A", "A"]).unwrap();
    let values = NumericValues::new("value", [1.0, 3.0, 2.0, 4.0, 5.0, 7.0, 6.0, 8.0]);
    let input = BarInput::samples(values).error_bar(crate::stats::ErrorBar::standard_deviation());
    let series = CategoryValues::new("cohort", ["u", "u", "v", "v", "u", "u", "v", "v"]).unwrap();
    let facet = crate::layout::FacetSpec::column(
        CategoryValues::new("panel", ["L", "L", "L", "L", "R", "R", "R", "R"]).unwrap(),
    );
    let source = Plot::bar(category, input)
        .series(series)
        .facet(facet)
        .erase()
        .with_alpha(
            AlphaTarget::Line,
            AlphaEncoding::keyed(
                [
                    CategoryValues::new("panel", ["R", "L", "R", "L"]).unwrap(),
                    CategoryValues::new("category", ["A", "A", "B", "B"]).unwrap(),
                    CategoryValues::new("cohort", ["v", "v", "u", "u"]).unwrap(),
                ],
                AlphaValues::new(
                    "uncertainty confidence",
                    [230.0 / 255.0, 64.0 / 255.0, 0.0, 128.0 / 255.0],
                )
                .unwrap(),
            )
            .unwrap(),
        );
    let theme = crate::Theme::publication().resolve().unwrap();
    let text = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&theme, &text);
    crate::orchestrator::with_prepared_plot_for_test(
        &source,
        &theme,
        |_| Ok(()),
        |_, inputs, _, _, _| {
            let panels = &inputs.plots;
            assert_eq!(panels.len(), 2);
            for (registered, expected) in panels
                .iter()
                .zip([[128.0 / 255.0, 64.0 / 255.0], [0.0, 230.0 / 255.0]])
            {
                let crate::orchestrator::registration::PreparedFamily::Bars {
                    marks: prepared, ..
                } = &registered.family
                else {
                    panic!("prepared Bars")
                };
                assert_eq!(
                    prepared
                        .bars
                        .iter()
                        .map(|bar| bar.line_alpha.unwrap().alpha)
                        .collect::<Vec<_>>(),
                    expected
                );
            }
        },
    )
    .unwrap();
}

#[test]
fn zero_stack_segment_does_not_shift_later_fill_assignments() {
    let category = CategoryValues::new("category", ["B", "A", "B", "A", "B", "A"]).unwrap();
    let values = NumericValues::new("value", [1.0, 2.0, -3.0, 4.0, 3.0, -2.0]);
    let series = CategoryValues::new("cohort", ["u", "u", "v", "v", "v", "w"]).unwrap();
    let source = Plot::stacked_bar(category, values, series)
        .erase()
        .with_alpha(
            AlphaTarget::Fill,
            AlphaEncoding::keyed(
                [
                    CategoryValues::new("cohort", ["w", "v", "v", "u", "u"]).unwrap(),
                    CategoryValues::new("category", ["A", "A", "B", "A", "B"]).unwrap(),
                ],
                AlphaValues::new(
                    "body confidence",
                    [
                        17.0 / 255.0,
                        64.0 / 255.0,
                        0.0,
                        230.0 / 255.0,
                        128.0 / 255.0,
                    ],
                )
                .unwrap(),
            )
            .unwrap(),
        );
    let theme = crate::Theme::publication().resolve().unwrap();
    let text = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&theme, &text);
    crate::orchestrator::with_prepared_plot_for_test(
        &source,
        &theme,
        |_| Ok(()),
        |chart, inputs, _theme, _operation, round| {
            let registered = &inputs.plots[0];
            let measurement = inputs.assignment_factory().assign(
                chart
                    .sizing_request()
                    .assigned_size()
                    .unwrap_or(crate::layout::RootSize::new(1, 1)),
            );
            let factory = inputs
                .plot_assignment_factory(&measurement, &registered.scope.id)
                .unwrap();
            let selected = crate::layout::interior::measure_for_test(
                &factory,
                crate::layout::PixelRect::new(20.0, 1000.0, 20.0, 800.0),
                round,
            )
            .unwrap();
            let crate::layout::interior::MarkPayload::Bars(payload) =
                &selected.marks.as_ref().unwrap().payload
            else {
                panic!("stacked Bar payload")
            };
            assert_eq!(
                payload
                    .bars
                    .iter()
                    .map(|bar| bar.fill.color.get_alpha())
                    .collect::<Vec<_>>(),
                [
                    128.0 / 255.0,
                    230.0 / 255.0,
                    0.0,
                    64.0 / 255.0,
                    17.0 / 255.0
                ]
            );
        },
    )
    .unwrap();
}
