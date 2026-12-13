use super::*;

#[test]
fn final_equal_series_colors_and_aliases_do_not_replace_typed_facet_targets(
) -> lichtung_plot::Result<()> {
    let category = CategoryValues::new("category", ["same"; 4])?;
    let series = CategoryValues::new("series", ["g1", "g2", "g1", "g2"])?;
    let facet = CategoryValues::new("panel", ["left", "left", "right", "right"])?;
    let plot = Plot::bar(
        category,
        BarInput::estimates(NumericValues::new("value", [2.0, 3.0, 4.0, 5.0])),
    )
    .series(series)
    .categorical_color_scale(CategoricalColorScale::from_map(CategoricalColorMap::new(
        [
            ("g1".into(), OpaqueColor::rgb(20, 40, 60)),
            ("g2".into(), OpaqueColor::rgb(20, 40, 60)),
        ],
    )?))
    .labels(
        Labels::raw()
            .alias("g1", "First display")
            .alias("g2", "Second display"),
    )
    .legend(LegendPolicy::Hidden)
    .facet(FacetSpec::column(facet))
    .significance([Significance::between(
        SignificanceTarget::category_series("same", "g1"),
        SignificanceTarget::category_series("same", "g2"),
        SignificanceMark::OneStar,
    )
    .facet(FacetCell::single("right"))])
    .size(1000, 640);
    let svg = render_svg(plot, "facet-typed-color-target")?;
    // Compare the bracket with the bars themselves: a collapsed pair could
    // still lie entirely inside the correct panel clip.
    let mut bars = svg
        .lines()
        .filter(|line| line.contains(r##"fill="#14283C""##))
        .map(|bar| {
            let mut xs = attribute(bar, "points")
                .split_whitespace()
                .map(|pair| pair.split_once(',').unwrap().0.parse::<f64>().unwrap());
            let first = xs.next().unwrap();
            xs.fold((first, first), |(lo, hi), x| (lo.min(x), hi.max(x)))
        })
        .collect::<Vec<_>>();
    bars.sort_by(|a, b| a.0.total_cmp(&b.0));
    let [_, _, left, right] = bars.as_slice() else {
        panic!("{bars:?}")
    };
    let mut brackets = svg
        .lines()
        .filter(|line| line.contains(r#"class="significance-bracket""#));
    let mut path = attribute(brackets.next().unwrap(), "d").split_whitespace();
    let start = path.nth(1).unwrap().parse::<f64>().unwrap();
    let end = path.nth(2).unwrap().parse::<f64>().unwrap();
    assert!(left.0 < start && start < left.1);
    assert!(right.0 < end && end < right.1);
    assert!(brackets.next().is_none());
    Ok(())
}

#[test]
fn faceted_errors_report_original_source_rows_before_output_creation() -> lichtung_plot::Result<()>
{
    let facet = CategoryValues::new("facet", ["left", "right", "left", "right"])?;
    let x = NumericValues::new("x", [1., 1., 2., 2.]);
    let y = NumericValues::new("y", [1., 2., 3., f64::INFINITY]);
    // The invalid value is slot 1 in its facet, slot 3 in the input, and row 91 to the caller.
    let error = Plot::line(x, y)
        .source_rows(lichtung_plot::data::SourceRows::new([24, 82, 7, 91])?)
        .facet(FacetSpec::column(facet))
        .preflight()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("value \"y\"") && error.contains("source row 91"),
        "{error}"
    );
    Ok(())
}
