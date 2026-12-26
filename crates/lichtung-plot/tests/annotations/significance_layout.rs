use lichtung_plot::{
    elements::{ElementQuery, ElementRole, MemberKey, Pairwise, Significance, SignificanceMark},
    layout::{LayoutReport, PanelPath, RectRef, SignificanceComparison},
    plots::BarInput,
    CategoryValues, NumericValues, Plot,
};

fn comparisons(report: &LayoutReport) -> &[SignificanceComparison] {
    let mut nodes = report.nodes().iter().collect::<Vec<_>>();
    while let Some(node) = nodes.pop() {
        if !node.significance().is_empty() {
            return node.significance();
        }
        nodes.extend(node.children());
    }
    panic!("expected a panel with significance brackets");
}

#[test]
fn rendered_brackets_stay_inside_axes_clear_data_and_share_only_disjoint_levels(
) -> lichtung_plot::Result<()> {
    let plain = Plot::bar(
        CategoryValues::new("group", ["a", "b", "c", "d"])?,
        BarInput::estimates(NumericValues::new("value", [2., 4., 3., 5.])),
    )
    .size(500, 360);
    let annotated = plain.clone().significance([
        comparison("c", "d", 0.01),
        comparison("a", "c", 0.01),
        comparison("a", "b", 0.01),
    ]);
    let frame = annotated.render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let plot_area = RectRef::plot_area(PanelPath::root());
    let area = report.rect(&plot_area)?;
    assert_eq!(area, plain.render()?.layout_report()?.rect(&plot_area)?);
    let [right, spanning, left] = comparisons(report) else {
        panic!("expected three comparisons in declaration order");
    };
    assert_eq!(
        [right, spanning, left].map(SignificanceComparison::level),
        [Some(0), Some(1), Some(0)]
    );
    let highest_bar = frame
        .elements()
        .iter()
        .filter(|mark| mark.role() == ElementRole::Bar)
        .map(|mark| mark.ink_bounds().unwrap().top())
        .min_by(f64::total_cmp)
        .unwrap();
    let root = annotated.element_ref(ElementQuery::root())?;
    let marks =
        annotated.element_ref(ElementQuery::children(&root).role(ElementRole::Significance))?;
    for item in [right, spanning, left] {
        let key = MemberKey::index([item.source_index()])?;
        let ink = out
            .text_metrics(marks.member(key))?
            .page_ink_bounds()
            .unwrap();
        let [(start, line), (end, _)] = item.line().unwrap();
        assert!(area.top() <= ink.top() && ink.top() + ink.height() < line);
        assert!(start < ink.left() && ink.left() + ink.width() < end);
        assert!(item
            .tips()
            .unwrap()
            .iter()
            .all(|&(_, y)| line < y && y < highest_bar));
    }
    Ok(())
}

#[test]
fn packing_reorders_shelves_without_renumbering_supplied_results() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::{SignificanceLayout, SignificanceOrder};

    let plot = Plot::bar(
        CategoryValues::new("group", ["A", "B", "C", "D"])?,
        BarInput::estimates(NumericValues::new("height", [3.; 4])),
    )
    .significance([
        comparison("A", "C", 0.05),
        comparison("A", "D", 0.04),
        comparison("B", "C", 0.001),
    ])
    .size(720, 520);
    let root = plot.element_ref(ElementQuery::root())?;
    let marks = plot.element_ref(ElementQuery::children(&root).role(ElementRole::Significance))?;
    let member = |i| marks.member(MemberKey::index([i]).unwrap());
    let packing = SignificanceLayout::inside()
        .hide_ns(true)
        .step_px(64.)?
        .tick_height_px(0.)?;
    let anchored = plot.clone().significance_layout(packing)?.render()?;
    let by_span = plot
        .clone()
        .significance_layout(packing.order(SignificanceOrder::SpanAscending))?;
    let out = by_span.render()?;
    let baseline = |out: &lichtung_plot::Output, i| {
        out.text_metrics(member(i)).unwrap().lines()[0]
            .page_baseline()
            .unwrap()[0]
            .1
    };
    assert!(baseline(&anchored, 1) > baseline(&anchored, 2));
    assert!((baseline(&out, 2) - baseline(&out, 1) - 64.).abs() < 0.002);
    assert!(out.text_metrics(member(0)).is_err());
    assert_eq!(by_span.get_significance(), plot.get_significance());
    let restored = by_span.significance_layout(None)?.render()?;
    assert!(!restored.text_metrics(member(0))?.is_hidden());
    Ok(())
}

#[test]
fn outside_comparisons_follow_reversed_value_edge_and_dodged_series() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::DataCoordinate,
        elements::{SignificanceLayout, SignificanceTarget},
    };
    let result = |a, b| {
        Significance::between(
            SignificanceTarget::category_series("A", a),
            SignificanceTarget::category_series("B", b),
            SignificanceMark::FourStars,
        )
    };
    let plot = Plot::horizontal_bar(
        CategoryValues::new("group", ["A", "A", "B", "B"])?,
        BarInput::estimates(NumericValues::new("value", [5., 3., 4., 5.])),
    )
    .series(CategoryValues::new("sample", ["x", "y", "x", "y"])?)
    .significance([result("x", "y"), result("y", "x")])
    .x_limits(0., 5.)
    .x_reversed(true)
    .size(720, 420);
    // Both compared outer bars touch the exact limit; no inside shelf fits.
    assert!(plot.clone().render().is_err());
    let outside = plot.significance_layout(SignificanceLayout::outside().tick_height_px(6.)?)?;
    let frame = outside.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let area = report.rect(&RectRef::plot_area(PanelPath::root()))?;
    let items = comparisons(report);
    let [first, second] = items else {
        panic!("expected both supplied results")
    };
    assert_eq!((first.level(), second.level()), (Some(0), Some(1)));
    let line = first.line().unwrap();
    let tips = first.tips().unwrap();
    assert!(second.line().unwrap()[0].0 < line[0].0);
    for (index, (group, sample)) in [("A", "x"), ("B", "y")].into_iter().enumerate() {
        let (x, y) = frame
            .project((5., DataCoordinate::category_series(group, sample)))?
            .unwrap();
        assert!((x - area.left()).abs() < 0.001);
        assert!(tips[index].0 < x && (y - line[index].1).abs() < 0.001);
        assert!((tips[index].0 - line[index].0 - 6.).abs() < 0.001);
    }
    assert!(outside.size(80, 420).render().is_err());
    Ok(())
}

fn comparison(endpoint_a: &str, endpoint_b: &str, p_value: f64) -> Significance<Pairwise> {
    Significance::between(endpoint_a, endpoint_b, SignificanceMark::PValue(p_value))
}

#[test]
fn attached_and_pairwise_members_keep_original_indices_across_facets() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        layout::{FacetCell, FacetSpec},
        text::{TextLayout, TextVisibility},
    };
    let chart = Plot::bar(
        CategoryValues::new("group", ["A", "B", "C", "A", "B", "C"])?,
        BarInput::estimates(NumericValues::new("value", [2., 3., 4., 2., 3., 4.])),
    )
    .facet(FacetSpec::column(CategoryValues::new(
        "site",
        ["a", "a", "a", "b", "b", "b"],
    )?))
    .size(1100, 500)
    .significance([
        comparison("A", "B", 0.01).facet(FacetCell::single("b")),
        comparison("A", "B", 0.01).facet(FacetCell::single("a")),
    ])
    .significance([Significance::at("C", SignificanceMark::OneStar).facet(FacetCell::single("b"))]);
    let root = chart.element_ref(ElementQuery::root())?;
    let marks = chart.element_ref(ElementQuery::children(&root).role(ElementRole::Significance))?;
    let out = chart.render()?;
    let a = PanelPath::root().facet("a");
    let b = PanelPath::root().facet("b");
    let key = |i| marks.member(MemberKey::index([i]).unwrap());
    assert!(out.text_metrics_in(&a, key(0)).is_err());
    assert_eq!(out.text_metrics_in(&a, &marks)?, out.text_metrics(key(1))?);
    assert!(out.text_metrics_in(&b, &marks).is_err());
    assert!(
        out.text_metrics_in(&b, key(2))?
            .page_ink_bounds()
            .unwrap()
            .left()
            > out
                .text_metrics_in(&b, key(0))?
                .page_ink_bounds()
                .unwrap()
                .left()
    );
    let hidden = chart
        .significance_text_layout(TextLayout::default().visibility(TextVisibility::hidden()))
        .render()?;
    let svg = hidden.encode(lichtung_plot::output::Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&svg).unwrap();
    assert_eq!(svg.matches("class=\"significance-bracket").count(), 2);
    assert!(!svg.contains(">*</text>"));
    for i in 0..3 {
        assert!(hidden.text_metrics(key(i))?.is_hidden());
    }
    Ok(())
}

#[test]
fn coefficient_stars_keep_the_annotation_and_observation_domains() -> lichtung_plot::Result<()> {
    let plot = Plot::coefficient(
        CategoryValues::new("term", ["A", "B"])?,
        lichtung_plot::plots::CoefficientInput::estimates(NumericValues::new("estimate", [1., 2.])),
    )
    .source_rows(lichtung_plot::data::SourceRows::new([42, 17])?)
    .significance([
        Significance::at("B", SignificanceMark::OneStar),
        Significance::at("A", SignificanceMark::OneStar),
    ]);
    let root = plot.element_ref(ElementQuery::root())?;
    let marks = plot.element_ref(ElementQuery::children(&root).role(ElementRole::Significance))?;
    let out = plot.render()?;
    assert_eq!(
        out.text_metrics(marks.member(MemberKey::index([0])?))?,
        out.text_metrics(marks.row_id(17))?
    );
    assert_eq!(
        out.text_metrics(marks.member(MemberKey::index([1])?))?,
        out.text_metrics(root.row_slot(0))?
    );
    Ok(())
}
