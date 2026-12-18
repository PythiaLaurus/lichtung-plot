use super::*;

fn histogram() -> HistogramGeometry {
    HistogramGeometry::bins(
        NumericValues::new("lower", [-2.0]),
        NumericValues::new("upper", [2.0]),
        NumericValues::new("density", [1.0]),
        crate::stats::HistogramStat::Density,
    )
    .kde(
        NumericValues::new("x", [-2.0, 2.0]),
        NumericValues::new("density", [0.5, 0.5]),
    )
    .rug(
        NumericValues::new("x", [0.0]),
        NumericValues::new("baseline", [0.0]),
        NumericValues::new("top", [0.1]),
    )
    .value_dimension("x")
    .height_dimension("y")
}

fn raincloud() -> RaincloudGeometry {
    RaincloudGeometry {
        data: std::sync::Arc::new(super::RaincloudData {
            category_dimension: "x".into(),
            value_dimension: "y".into(),
            hue_dimension: Some("cohort".into()),
            category: CategoryValues::new("x", ["a", "b"]).unwrap(),
            hue: Some(CategoryValues::new("cohort", ["same"; 2]).unwrap()),
            q1: NumericValues::new("q1", [-1.0; 2]),
            median: NumericValues::new("median", [0.0; 2]),
            q3: NumericValues::new("q3", [1.0; 2]),
            density_category: CategoryValues::new("density category", ["b", "a", "b", "a"])
                .unwrap(),
            density_hue: Some(CategoryValues::new("cohort", ["same"; 4]).unwrap()),
            density_y: NumericValues::new("y", [-2.0, -2.0, 2.0, 2.0]),
            normalized_width: NumericValues::new("width", [0.5; 4]),
            point_category: CategoryValues::new("point category", ["b", "a"]).unwrap(),
            point_hue: Some(CategoryValues::new("cohort", ["same"; 2]).unwrap()),
            point_y: NumericValues::new("y", [0.0; 2]),
            normalized_strip: NumericValues::new("strip", [0.5; 2]),
        }),
        result: None,
        origin: None,
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one supplied-input witness verifies independently keyed summary/observation paints and shared guide membership"
)]
fn supplied_geometry_preserves_support_and_rejects_nonfinite_values() {
    let histogram = histogram();
    let raincloud = raincloud();
    assert_eq!(histogram.validate().unwrap(), (-2.0, 2.0));
    assert_eq!(raincloud.membership().unwrap().range, (-2.0, 2.0));
    let supplied =
        crate::Plot::raincloud(crate::plots::RaincloudInput::geometry(raincloud.clone()))
            .with_alpha(
                crate::alpha::AlphaTarget::Point,
                crate::alpha::AlphaEncoding::observations(
                    crate::alpha::AlphaValues::linear(
                        NumericValues::new("confidence", [0.0, 230.0]),
                        (0.0, 255.0),
                        (0.0, 1.0),
                    )
                    .unwrap(),
                ),
            )
            .with_alpha(
                crate::alpha::AlphaTarget::Line,
                crate::alpha::AlphaEncoding::keyed(
                    [
                        CategoryValues::new("x", ["b", "a"]).unwrap(),
                        CategoryValues::new("cohort", ["same"; 2]).unwrap(),
                    ],
                    crate::alpha::AlphaValues::linear(
                        NumericValues::new("summary confidence", [64.0, 128.0]),
                        (0.0, 255.0),
                        (0.0, 1.0),
                    )
                    .unwrap(),
                )
                .unwrap(),
            )
            .with_alpha(
                crate::alpha::AlphaTarget::Fill,
                crate::alpha::AlphaEncoding::keyed(
                    [
                        CategoryValues::new("x", ["b", "a"]).unwrap(),
                        CategoryValues::new("cohort", ["same"; 2]).unwrap(),
                    ],
                    crate::alpha::AlphaValues::linear(
                        NumericValues::new("body confidence", [0.0, 191.0]),
                        (0.0, 255.0),
                        (0.0, 1.0),
                    )
                    .unwrap(),
                )
                .unwrap(),
            );
    assert_eq!(supplied.description().row_count(), 0);
    let theme = crate::Theme::publication().resolve().unwrap();
    let text = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&theme, &text);
    crate::orchestrator::with_prepared_plot_for_test(
        &supplied.erase(),
        &theme,
        |_| Ok(()),
        |chart, inputs, theme, _operation, round| {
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
                crate::layout::PixelRect::new(20.0, 600.0, 20.0, 420.0),
                round,
            )
            .unwrap();
            let crate::layout::interior::MarkPayload::Distribution(payload) =
                &selected.marks.as_ref().unwrap().payload
            else {
                panic!("Raincloud payload")
            };
            let alphas = payload
                .marks
                .iter()
                .filter_map(|mark| match mark {
                    crate::plots::categorical_distribution::Mark::Scatter(points, style) => {
                        Some((points.len(), style.color.get_alpha()))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            // Summary order is a/b; original point rows are b/a. Alpha follows point rows.
            assert_eq!(alphas, [(1, 230.0 / 255.0), (1, 0.0)]);
            let inner_alpha = theme
                .marks
                .get_fills()
                .get_bodies()
                .get_inner_summary()
                .backend_style()
                .color
                .get_alpha();
            assert_eq!(
                payload
                    .marks
                    .iter()
                    .filter_map(|mark| match mark {
                        crate::plots::categorical_distribution::Mark::Polygon(_, style) =>
                            Some(style.color.get_alpha()),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
                [191.0 / 255.0, inner_alpha, 0.0, inner_alpha]
            );
            assert_eq!(
                payload
                    .marks
                    .iter()
                    .filter_map(|mark| match mark {
                        crate::plots::categorical_distribution::Mark::Line(_, style) =>
                            Some(style.color.get_alpha()),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
                [128.0 / 255.0, 64.0 / 255.0]
            );
            let sections = selected
                .discrete_guide
                .as_ref()
                .unwrap()
                .sections
                .iter()
                .filter_map(|section| match &section.body {
                    crate::decorations::legend::discrete::GuideSectionBody::Alpha(alpha) => {
                        Some(alpha)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(sections.len(), 3);
            assert!(sections.iter().all(|section| section.entries.len() == 5
                && section.sources()[0].glyphs[0].members.len() == 2));
            let invalid_histogram = histogram.kde(
                NumericValues::new("x", [-2.0, 2.0]),
                NumericValues::new("density", [f64::INFINITY, 0.5]),
            );
            let mut invalid_raincloud = raincloud;
            std::sync::Arc::make_mut(&mut invalid_raincloud.data).density_y =
                NumericValues::new("y", [f64::INFINITY, -2.0, 2.0, 2.0]);
            assert!(matches!(invalid_histogram.validate(), Err(Error::Data(_))));
            assert!(matches!(
                invalid_raincloud.membership(),
                Err(Error::Data(_))
            ));
        },
    )
    .unwrap();
}

#[test]
fn raincloud_membership_matches_raw_keys_and_retains_child_order() {
    let mut input = raincloud();
    let prepared = input.membership().unwrap();
    assert_eq!(prepared.groups[0].density, [1, 3]);
    assert_eq!(prepared.groups[1].density, [0, 2]);
    assert_eq!(prepared.groups[0].points, [1]);
    assert_eq!(prepared.groups[1].points, [0]);
    std::sync::Arc::make_mut(&mut input.data).point_category =
        CategoryValues::new("point category", ["unknown", "a"]).unwrap();
    assert!(input
        .membership()
        .unwrap_err()
        .to_string()
        .contains("unknown summary group"));
    std::sync::Arc::make_mut(&mut input.data).point_category =
        CategoryValues::new("point category", ["a", "a"]).unwrap();
    assert!(input
        .membership()
        .unwrap_err()
        .to_string()
        .contains("at least one raw point"));
}

#[test]
fn column_domains_reject_misalignment_missing_values_and_incomplete_hue() {
    let histogram = histogram();
    for density in [
        NumericValues::new("density", [0.5]),
        NumericValues::nullable("density", [Some(0.5), None]),
    ] {
        let invalid = histogram
            .clone()
            .kde(NumericValues::new("x", [-2.0, 2.0]), density);
        assert!(matches!(invalid.validate(), Err(Error::Data(_))));
    }
    let mut raincloud = raincloud();
    std::sync::Arc::make_mut(&mut raincloud.data).density_hue = None;
    assert!(matches!(raincloud.membership(), Err(Error::Data(_))));
    std::sync::Arc::make_mut(&mut raincloud.data).density_hue =
        Some(CategoryValues::new("cohort", ["same"; 4]).unwrap());
    std::sync::Arc::make_mut(&mut raincloud.data).q1 = NumericValues::new("q1", [-1.0]);
    assert!(matches!(raincloud.membership(), Err(Error::Data(_))));
}

#[test]
fn raincloud_hue_title_is_authored_prose() -> crate::Result<()> {
    let plot = crate::Plot::raincloud(crate::plots::RaincloudInput::geometry(raincloud()))
        .hue_label(crate::Text::math(r"\frac{1}{2}").alt_text("cohort ratio"));
    let full = plot.get_recipe()?;
    assert!(full.style()?.bindings().is_empty());
    let output = plot.render()?;
    let visible = output.encode(crate::output::Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&visible).unwrap();
    assert_eq!(svg.matches("aria-label=\"cohort ratio\"").count(), 1);
    assert!(!svg.contains("\\frac"));

    let style = crate::Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .color(crate::Color::rgb(38, 71, 93))?;
    let donor = plot.hue_label(crate::Text::new("old name").style(style));
    let appearance = donor.get_recipe_with_scope(crate::recipe::PlotRecipeScope::Style)?;
    let target = crate::Plot::raincloud(crate::plots::RaincloudInput::geometry(raincloud()));
    let projected = target.clone().apply_style(&donor.get_recipe()?.style()?)?;
    let applied = target.apply_style(&appearance)?;
    assert!(applied.get_hue_label().is_none());
    let bytes = applied.encode(crate::output::Format::svg().preserve_text(true))?;
    assert_eq!(
        bytes,
        projected.encode(crate::output::Format::svg().preserve_text(true))?
    );
    let display = std::str::from_utf8(&bytes).unwrap();
    let doc = roxmltree::Document::parse(display).unwrap();
    assert!(doc
        .descendants()
        .any(|node| node.text() == Some("Cohort") && node.attribute("fill") == Some("#26475D")));
    assert!(!display.contains("old name"));
    Ok(())
}
