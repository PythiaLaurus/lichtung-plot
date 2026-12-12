use lichtung_plot::{
    coordinates::{DataAreaCorner, DataCoordinate},
    elements::{ElementQuery, ElementRole, MemberKey, PlotTextAnnotation},
    layout::{FacetSpec, PanelPath},
    output::Format,
    plots::{HeatmapNullRowAnnotation, LabelEndpoints, WaterfallLabels},
    recipe::{Bindings, PlotRecipeScope, Recipe, RecipeFigure},
    scales::{ColorExtremes, ContinuousColorScale},
    text::{
        FontFamily, FontStack, TextBounds, TextCoordinate, TextFit, TextLayout, TextOverflow,
        TextPosition, TextVisibility,
    },
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result, Text, TextRun,
    TextRunStyle, TextTarget,
};

fn annotation_style<K: lichtung_plot::kind::Marker>(donor: &Plot<K>) -> Result<Recipe> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    donor.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let direct = std::fs::read_to_string(&path)?;
    for excluded in ["donor", "position =", "markup =", "alt =", "runs ="] {
        assert!(!direct.contains(excluded), "{excluded}");
    }
    donor.get_recipe()?.style()?.write(&path)?;
    assert_eq!(std::fs::read_to_string(&path)?, direct);
    Recipe::read(&path)
}

fn fraction(alt: &str) -> Text {
    Text::runs(vec![TextRun::Math(r"\frac{1}{2}".into())
        .style(TextRunStyle::default().color(Color::rgb(17, 51, 85)))])
    .alt_text(alt)
}

fn missing() -> Result<Text> {
    Ok(Text::runs(vec![TextRun::from("excluded").style(
        TextRunStyle::default().family(FontStack::new([FontFamily::named(
            "Missing annotation family",
        )?])?),
    )]))
}

fn svg(out: &Output) -> Result<String> {
    Ok(String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
}

fn check_fraction(svg: &str, alt: &str) {
    let doc = roxmltree::Document::parse(svg).unwrap();
    let mut groups = doc
        .descendants()
        .filter(|n| n.attribute("aria-label") == Some(alt));
    let group = groups.next().expect(alt);
    assert!(groups.next().is_none());
    let visible: String = group
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(visible, "12");
    assert!(group
        .descendants()
        .any(|n| n.has_tag_name("rect") && n.attribute("fill") == Some("#113355")));
}

fn panel_note_style() -> Result<Recipe> {
    let source = Plot::scatter(
        NumericValues::new("x", [53.]),
        NumericValues::new("y", [83.]),
    )
    .text_annotation(PlotTextAnnotation::new(DataAreaCorner::TopLeft, "donor")?)
    .text_annotation(PlotTextAnnotation::at(
        TextPosition::new(
            TextCoordinate::data(DataCoordinate::numeric(53.)?),
            TextCoordinate::data(DataCoordinate::numeric(83.)?),
        ),
        Text::runs(vec![
            TextRun::Math("x".into()).style(TextRunStyle::default().color(Color::rgb(17, 51, 85)))
        ])
        .alt_text("donor"),
    )?);
    annotation_style(&source)
}

#[test]
fn panel_notes_keep_their_own_projection_clip_and_reading() -> Result<()> {
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 0.]),
    )
    .text_annotation(PlotTextAnnotation::new(
        DataAreaCorner::BottomLeft,
        missing()?.layout(TextLayout::default().visibility(TextVisibility::hidden())),
    )?)
    .x_limits(0., 1.)
    .y_limits(0., 1.)
    .text_annotation(PlotTextAnnotation::new(
        DataAreaCorner::TopLeft,
        Text::math(r"\frac{1}{2}").alt_text("corner"),
    )?)
    .text_annotation(PlotTextAnnotation::at(
        TextPosition::new(
            TextCoordinate::data(DataCoordinate::numeric(1.)?),
            TextCoordinate::data_area_fraction(0.5)?,
        ),
        fraction("edge").layout(TextLayout::default().overflow(TextOverflow::clip())),
    )?)
    .text_annotation(PlotTextAnnotation::at(
        TextPosition::new(
            TextCoordinate::figure_fraction(0.75)?,
            TextCoordinate::figure_fraction(0.5)?,
        ),
        fraction("figure"),
    )?);
    let faceted = plot
        .clone()
        .facet(FacetSpec::column(CategoryValues::new("f", ["A", "B"])?));
    assert!(faceted
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("faceting"));
    let bindings = Bindings::new()
        .bind("x", NumericValues::new("x", [0., 1.]))?
        .bind("y", NumericValues::new("y", [1., 0.]))?;
    let RecipeFigure::Scatter(plot) = plot.get_recipe()?.build_with(&bindings)? else {
        panic!("expected scatter")
    };
    let style = panel_note_style()?;
    let plot = plot.apply_style(&style)?;
    let out = Canvas::grid(1, 2)?
        .size(960, 420)
        .panel(0, 0, plot)?
        .panel(0, 1, lichtung_plot::layout::TextPanel::new("", "")?)?
        .render()?;
    let note = |index| {
        out.text_metrics_in(
            &PanelPath::root().panel(0, 0),
            TextTarget::panel_annotation(index),
        )
    };
    assert!(note(0)?.is_hidden());
    let edge = note(2)?;
    assert!(edge.visible_bounds().unwrap().width() < edge.page_ink_bounds().unwrap().width());
    assert!(
        note(1)?.page_logical_bounds().unwrap().left() < edge.page_logical_bounds().unwrap().left()
    );
    assert!((note(3)?.page_logical_bounds().unwrap().left() - 720.).abs() < 15.);
    assert!(out.text_metrics(TextTarget::panel_annotation(3)).is_err());
    assert!(note(4).is_err());
    let display = svg(&out)?;
    for alt in ["corner", "edge", "figure"] {
        check_fraction(&display, alt);
    }
    let doc = roxmltree::Document::parse(&display).unwrap();
    let rule = |alt: &str| {
        doc.descendants()
            .find(|n| n.attribute("aria-label") == Some(alt))
            .unwrap()
            .descendants()
            .find(|n| n.has_tag_name("rect"))
            .unwrap()
    };
    let x = |alt| rule(alt).attribute("x").unwrap().parse::<f64>().unwrap();
    assert!(x("corner") < x("edge") && x("edge") < x("figure"));
    assert!((x("figure") - 720.).abs() < 15.);
    assert!(
        rule("edge")
            .ancestors()
            .filter(|n| n.has_attribute("clip-path"))
            .count()
            > rule("corner")
                .ancestors()
                .filter(|n| n.has_attribute("clip-path"))
                .count()
    );
    Ok(())
}

#[test]
fn merged_row_rebinds_the_prepared_tree_at_assigned_height() -> Result<()> {
    let x = CategoryValues::new("column", ["A", "B", "A", "B", "A", "B"])?;
    let y = CategoryValues::new("row", ["A", "A", "B", "B", "C", "C"])?;
    let fill = NumericValues::nullable("value", [Some(-1.), Some(1.), None, None, None, None]);
    let heat = Plot::heatmap(x.clone(), y.clone(), fill.clone()).continuous_color_scale(
        ContinuousColorScale::diverging(0., None, None)?.extremes(ColorExtremes::with(
            None,
            None,
            Some(Color::rgb(0, 0, 0)),
        )),
    );
    let source = heat
        .clone()
        .heatmap_null_row_annotation(HeatmapNullRowAnnotation::new(
            "B",
            Text::new("donor").layout(TextLayout::default().visibility(TextVisibility::every(
                2,
                0,
                LabelEndpoints::None,
            )?)),
        )?)
        .heatmap_null_row_annotation(HeatmapNullRowAnnotation::new(
            "C",
            fraction("donor").layout(
                TextLayout::default()
                    .bounds(TextBounds::new(Some(40.), None, None)?)
                    .fit(TextFit::range(9., 14.)?),
            ),
        )?);
    let style = annotation_style(&source)?;
    let plot = heat.heatmap_null_row_annotation(HeatmapNullRowAnnotation::new(
        "C",
        Text::math(r"\frac{1}{2}").alt_text("absent"),
    )?);
    let error = plot.clone().apply_style(&style).err().unwrap().to_string();
    assert!(
        error.contains("heatmap_null_row_annotations[0]") && error.contains("\"B\""),
        "{error}"
    );
    let selected = plot
        .clone()
        .heatmap_null_row_annotation(HeatmapNullRowAnnotation::new("B", missing()?)?)
        .apply_style(&style)?;
    let bindings = Bindings::new()
        .bind("x", x)?
        .bind("y", y)?
        .bind("fill", fill)?;
    let RecipeFigure::Heatmap(selected) = selected.get_recipe()?.build_with(&bindings)? else {
        panic!("expected heatmap")
    };
    let root = selected.element_ref(ElementQuery::root())?;
    let rows = selected.element_ref(ElementQuery::children(&root).role(ElementRole::MissingRow))?;
    let out = selected.render()?;
    assert!(out.text_metrics(&rows).is_err());
    assert!(out
        .text_metrics(rows.member(MemberKey::level("B")?))?
        .is_hidden());
    let visible = out.text_metrics(rows.member(MemberKey::level("C")?))?;
    assert!(visible.visible_bounds().is_some());
    assert_eq!(
        visible,
        out.text_metrics(root.member(MemberKey::level("C")?))?
    );
    assert!(out
        .text_metrics(rows.member(MemberKey::level("A")?))
        .is_err());
    let display = svg(&out)?;
    check_fraction(&display, "absent");
    assert!(!display.contains("excluded"));
    let required =
        plot.heatmap_null_row_annotation(HeatmapNullRowAnnotation::new("B", missing()?)?);
    assert!(required
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("Missing annotation family"));
    Ok(())
}

#[test]
fn reordered_triangle_keeps_the_original_cell_keys_even_when_hidden() -> Result<()> {
    use lichtung_plot::{coordinates::CategoryOrder, plots::HeatmapLayout};
    let heat = Plot::heatmap(
        CategoryValues::new("x", ["A", "A", "B"])?,
        CategoryValues::new("y", ["A", "B", "B"])?,
        NumericValues::new("z", [1., 2., 3.]),
    )
    .layout(HeatmapLayout::LowerTriangle { diagonal: true })
    .x_category_order(CategoryOrder::explicit(["B", "A"]))
    .annotations(true);
    let root = heat.element_ref(ElementQuery::root())?;
    let values = heat.element_ref(ElementQuery::children(&root).role(ElementRole::DataLabel))?;
    let original = values.member(MemberKey::cell("B", "A")?);
    let transposed = values.member(MemberKey::cell("A", "B")?);
    let output = heat.render()?;
    let value = output.text_metrics(&original)?;
    assert_eq!(value, output.text_metrics(values.row_slot(1))?);
    assert!(value.visible_bounds().is_some());
    assert!(output.text_metrics(&transposed).is_err());
    let hidden = heat
        .value_text_layout(TextLayout::default().visibility(TextVisibility::hidden()))
        .render()?;
    assert!(hidden.text_metrics(&original)?.is_hidden());
    assert!(hidden.text_metrics(&transposed).is_err());
    Ok(())
}

fn waterfall() -> Result<Plot<lichtung_plot::kind::Waterfall>> {
    Ok(Plot::waterfall(
        CategoryValues::new("step", ["A", "B"])?,
        NumericValues::new("change", [6., -2.]),
        10.,
    )
    .x_limits(6., 18.)
    .size(800, 400))
}

fn waterfall_total_style() -> Result<Recipe> {
    use lichtung_plot::text::TextFitGrouping;

    let layout =
        TextLayout::default().fit(TextFit::shrink_to(5.)?.grouping(TextFitGrouping::Uniform));
    let donor = waterfall()?.total_labels(WaterfallLabels::new(
        Text::runs(vec![TextRun::Subscript("9".into())
            .style(TextRunStyle::default().color(Color::rgb(17, 51, 85)))])
        .layout(layout.clone())
        .alt_text("donor"),
        Text::runs(vec![
            TextRun::Math("x".into()).style(TextRunStyle::default().color(Color::rgb(34, 68, 102)))
        ])
        .layout(layout.bounds(TextBounds::new(Some(55.), None, Some(1))?)),
    )?);
    annotation_style(&donor)
}

#[test]
fn totals_append_one_literal_number_outside_name_style_and_description() -> Result<()> {
    use lichtung_plot::{
        formatting::{NumericIdentity, NumericLabels, NumericOperand, NumericPurpose, NumericRole},
        NumericFormat, TextSyntax,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let style = waterfall_total_style()?;
    let base =
        Text::runs(vec![TextRun::from("H"), TextRun::Subscript("2".into())]).alt_text("initial");
    let end = Text::from_markup(r"Final $\frac{1}{2}$", TextSyntax::Mathtext)?;
    let labels = WaterfallLabels::new(base, end)?;
    let plot = waterfall()?.total_labels(labels).apply_style(&style)?;
    let bindings = Bindings::new()
        .bind("labels", CategoryValues::new("step", ["A", "B"])?)?
        .bind("deltas", NumericValues::new("change", [6., -2.]))?;
    let RecipeFigure::Waterfall(plot) = plot.get_recipe()?.build_with(&bindings)? else {
        panic!("expected waterfall")
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&calls);
    let format = NumericFormat::default().set_function(move |set| {
        assert_eq!(set.role(), NumericRole::WaterfallTotals);
        assert_eq!(set.purpose(), NumericPurpose::ActualSet);
        assert_eq!(set.domain().unwrap().data_limits(), Some((6., 18.)));
        let [first, last] = set.values() else {
            panic!("expected both endpoints")
        };
        assert!(matches!(first.identity(), NumericIdentity::WaterfallBase));
        assert!(matches!(
            last.identity(),
            NumericIdentity::WaterfallTerminal
        ));
        assert!(matches!(first.operand(), NumericOperand::Binary64(10.)));
        assert!(matches!(last.operand(), NumericOperand::Binary64(14.)));
        count.fetch_add(1, Ordering::Relaxed);
        Ok(NumericLabels::new(vec!["$10_0$".into(), "14.00".into()]))
    });
    let plot = plot.total_format(format).x_reversed(true);
    let root = plot.element_ref(ElementQuery::root())?;
    let labels = plot.element_ref(ElementQuery::children(&root).role(ElementRole::DataLabel))?;
    let out = plot.render()?;
    let base = out.text_metrics(labels.member(MemberKey::level("base")?))?;
    let terminal = out.text_metrics(labels.member(MemberKey::level("terminal")?))?;
    assert_eq!(terminal, out.text_metrics(root.row_slot(1))?);
    assert!(
        base.page_logical_bounds().unwrap().left() > terminal.page_logical_bounds().unwrap().left()
    );
    let display = svg(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let group = |label| {
        doc.descendants()
            .find(|n| n.attribute("aria-label") == Some(label))
            .unwrap()
    };
    let initial = group("initial $10_0$");
    let last = group("Final (1)/(2) 14.00");
    let token = |parent: roxmltree::Node<'_, '_>, value: &str, key: &str| {
        parent
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(value))
            .unwrap()
            .attribute(key)
            .unwrap()
            .to_owned()
    };
    let number = " $10_0$";
    for (metrics, group, value) in [(&base, initial, number), (&terminal, last, " 14.00")] {
        let y = token(group, value, "y").parse::<f64>().unwrap();
        assert_eq!(
            metrics.lines()[0].page_baseline().unwrap()[0].1.to_bits(),
            y.to_bits()
        );
    }
    assert_eq!(token(initial, "2", "fill"), "#113355");
    assert_ne!(token(initial, number, "fill"), "#113355");
    assert_eq!(token(initial, number, "y"), token(initial, "H", "y"));
    assert_ne!(token(initial, number, "y"), token(initial, "2", "y"));
    assert_eq!(
        token(initial, number, "font-size"),
        token(last, " 14.00", "font-size")
    );
    assert!(last
        .descendants()
        .any(|n| n.has_tag_name("rect") && n.attribute("fill") == Some("#224466")));
    assert_ne!(token(last, " 14.00", "fill"), "#224466");
    assert!(!display.contains(r"\frac"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    Ok(())
}

#[test]
fn waterfall_totals_and_bars_match_the_painted_bottom_axis() -> Result<()> {
    fn xs<'a>(node: roxmltree::Node<'a, '_>) -> impl Iterator<Item = f64> + 'a {
        node.attribute("points")
            .unwrap()
            .split_whitespace()
            .map(|p| p.split_once(',').unwrap().0.parse().unwrap())
    }

    let plot = Plot::waterfall(
        CategoryValues::new("Process", ["Intake", "Output"])?,
        NumericValues::new("Transfer", [150., -50.]),
        25.,
    )
    .total_labels(WaterfallLabels::new("Opening total", "Closing")?)
    .size(1100, 620);
    let root = plot.element_ref(ElementQuery::root())?;
    for (reversed, exact) in [(false, false), (true, false), (true, true)] {
        let mut chart = plot.clone().x_reversed(reversed);
        if exact {
            chart = chart.x_limits(-25., 225.).x_ticks(vec![
                (25., Text::new("25")),
                (125., Text::new("125")),
                (175., Text::new("175")),
            ]);
        }
        let out = chart.render()?;
        let display = svg(&out)?;
        let doc = roxmltree::Document::parse(&display).unwrap();
        // Calibrate from the actual tick strokes, not the text pen origins
        // (end labels can be inset) or the projection under test.
        let axes = doc
            .descendants()
            .find(|n| n.attribute("id") == Some("axes"))
            .unwrap();
        let mut ticks = axes
            .children()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| {
                let value = n.text()?.parse::<f64>().ok()?;
                Some((value, xs(n.prev_sibling_element()?).next()?))
            })
            .collect::<Vec<_>>();
        ticks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (lo, x_lo) = ticks[0];
        let (hi, x_hi) = *ticks.last().unwrap();
        assert_eq!(x_lo > x_hi, reversed);
        let project = |value| x_lo + (value - lo) / (hi - lo) * (x_hi - x_lo);
        let marks = doc
            .descendants()
            .find(|n| n.has_tag_name("polygon"))
            .unwrap()
            .parent()
            .unwrap();
        let edges = |tag: &'static str| {
            marks
                .children()
                .filter(move |n| n.has_tag_name(tag))
                .flat_map(xs)
        };
        for (slot, value) in [25., 125., 175.].into_iter().enumerate() {
            let aligned = |x: f64| (x - project(value)).abs() <= 2. / 1024.;
            // Both total references and the intermediate connector meet a bar edge.
            assert!(edges("polygon").any(aligned), "bar misses {value}");
            assert!(edges("polyline").any(aligned), "line misses {value}");
            if slot < 2 {
                let total = out.text_metrics(root.row_slot(slot))?;
                let ink = total.page_ink_bounds().unwrap();
                assert_eq!(Some(ink), total.visible_bounds());
                assert!(aligned(ink.left() + ink.width() / 2.));
            }
        }
    }
    // An exact window cannot grow to accommodate the base at the right edge.
    let error = plot
        .x_reversed(true)
        .x_limits(25., 200.)
        .render()
        .unwrap_err();
    assert!(
        matches!(
            error.diagnostic().unwrap().kind(),
            lichtung_plot::errors::DiagnosticKind::LayoutConflict { .. }
        ),
        "{error}"
    );
    Ok(())
}

#[test]
fn totals_keep_empty_names_and_exclude_unreached_fonts() -> Result<()> {
    let outside = waterfall()?
        .x_limits(11., 18.)
        .total_labels(WaterfallLabels::new(missing()?, Text::runs(vec![]))?);
    let root = outside.element_ref(ElementQuery::root())?;
    let out = outside.render()?;
    assert!(out.text_metrics(root.row_slot(0)).is_err());
    assert!(out
        .text_metrics(root.member(MemberKey::level("base")?))
        .is_err());
    assert_eq!(
        out.text_metrics(&root)?,
        out.text_metrics(root.row_slot(1))?
    );
    let display = svg(&out)?;
    assert!(display.contains("aria-label=\" 14.000\""));
    assert!(!display.contains("excluded"));
    let hidden = missing()?.layout(TextLayout::default().visibility(TextVisibility::hidden()));
    let selected = waterfall()?.total_labels(WaterfallLabels::new(hidden, "$x_2$")?);
    let root = selected.element_ref(ElementQuery::root())?;
    let out = selected.render()?;
    assert!(out
        .text_metrics(root.member(MemberKey::level("base")?))?
        .is_hidden());
    assert!(out
        .text_metrics(root.row_slot(1))?
        .visible_bounds()
        .is_some());
    let display = svg(&out)?;
    assert!(display.contains("$x_2$ 14.000"));
    assert!(!display.contains("excluded"));
    Ok(())
}

#[test]
fn malformed_math_has_the_actual_annotation_owner_even_when_hidden() -> Result<()> {
    let bad =
        Text::math(r"α+\bad").layout(TextLayout::default().visibility(TextVisibility::hidden()));
    for (role, error) in [
        (
            "panel text",
            PlotTextAnnotation::new(DataAreaCorner::TopLeft, bad.clone()).unwrap_err(),
        ),
        (
            "heatmap fully-null row annotation",
            HeatmapNullRowAnnotation::new("X", bad.clone()).unwrap_err(),
        ),
        (
            "waterfall base label",
            WaterfallLabels::new(bad.clone(), "").unwrap_err(),
        ),
        (
            "waterfall terminal label",
            WaterfallLabels::new(missing()?, bad).unwrap_err(),
        ),
    ] {
        let message = error.to_string();
        assert!(
            message.contains(role) && message.contains("text run [0]"),
            "{message}"
        );
        let lichtung_plot::Error::Data(data) = error else {
            panic!("{message}")
        };
        let span = data.context().span().unwrap();
        assert_eq!((span.start(), span.end(), span.column()), (3, 7, 3));
    }
    Ok(())
}

#[test]
fn merged_row_on_a_scientific_overlay_uses_its_own_prepared_appearance() -> Result<()> {
    let heat = |values| -> Result<_> {
        Ok(Plot::heatmap(
            CategoryValues::new("x", ["A", "B", "A", "B"])?,
            CategoryValues::new("y", ["C", "C", "D", "D"])?,
            NumericValues::nullable("z", values),
        ))
    };
    let host = heat([Some(1.), Some(2.), Some(3.), Some(4.)])?.size(600, 400);
    let layer = heat([Some(3.), Some(4.), None, None])?
        .theme(lichtung_plot::Theme::science())
        .heatmap_null_row_annotation(HeatmapNullRowAnnotation::new("D", fraction("overlay"))?);
    let style = annotation_style(&host.clone().overlay(layer)?)?;
    let receiver = heat([Some(5.), Some(6.), None, None])?.heatmap_null_row_annotation(
        HeatmapNullRowAnnotation::new("D", Text::math(r"\frac{1}{2}").alt_text("current"))?,
    );
    let plot = host.overlay(receiver)?.apply_style(&style)?;
    let added = plot
        .element_ref(ElementQuery::default().slot(lichtung_plot::elements::LayerSlot::Added(0)))?;
    let out = plot.render()?;
    assert!(out
        .text_metrics(added.member(MemberKey::level("D")?))?
        .visible_bounds()
        .is_some());
    check_fraction(&svg(&out)?, "current");
    Ok(())
}

#[test]
fn facet_annotations_bind_each_panels_rows_and_terminal_values() -> Result<()> {
    let facets = FacetSpec::column(CategoryValues::new("panel", ["a", "a", "b", "b"])?);
    let heat = Plot::heatmap(
        CategoryValues::new("x", ["A"; 4])?,
        CategoryValues::new("y", ["C", "D", "C", "D"])?,
        NumericValues::nullable("z", [Some(1.), None, Some(2.), None]),
    )
    .facet(facets.clone())
    .size(1100, 500)
    .heatmap_null_row_annotation(HeatmapNullRowAnnotation::new("D", fraction("empty row"))?);
    let heat = heat
        .annotations(true)
        .source_rows(lichtung_plot::data::SourceRows::new([42, 17, 31, 11])?);
    let root = heat.element_ref(ElementQuery::root())?;
    let child = |role| heat.element_ref(ElementQuery::children(&root).role(role));
    let rows = child(ElementRole::MissingRow)?.member(MemberKey::level("D")?);
    let values = child(ElementRole::DataLabel)?;
    let cell = values.member(MemberKey::cell("C", "A")?);
    let out = heat.render()?;
    let a = PanelPath::root().facet("a");
    let b = PanelPath::root().facet("b");
    assert!(out.text_metrics(&rows).is_err());
    assert!(out.text_metrics(&cell).is_err());
    assert!(out.text_metrics_in(&a, &root).is_err());
    assert!(
        out.text_metrics_in(&a, &rows)?
            .page_ink_bounds()
            .unwrap()
            .left()
            < out
                .text_metrics_in(&b, &rows)?
                .page_ink_bounds()
                .unwrap()
                .left()
    );
    assert_eq!(
        out.text_metrics_in(&b, &cell)?,
        out.text_metrics(values.row_id(31))?
    );
    assert_eq!(
        out.text_metrics_in(&b, &cell)?,
        out.text_metrics(values.row_slot(2))?
    );
    assert!(out.text_metrics_in(&a, values.row_slot(2)).is_err());
    assert!(out.text_metrics(values.row_slot(1)).is_err());
    let display = svg(&out)?;
    assert_eq!(display.matches("aria-label=\"empty row\"").count(), 2);

    let totals = Plot::waterfall(
        CategoryValues::new("step", ["A", "B", "A", "B"])?,
        NumericValues::new("change", [6., -2., 8., 1.]),
        10.,
    )
    .facet(facets)
    .size(1100, 500)
    .x_limits(0., 25.)
    .total_labels(WaterfallLabels::new("base", fraction("final"))?);
    let terminal = totals
        .element_ref(ElementQuery::root())?
        .member(MemberKey::level("terminal")?);
    let out = totals.render()?;
    assert!(out.text_metrics(&terminal).is_err());
    assert!(
        out.text_metrics_in(&a, &terminal)?
            .page_ink_bounds()
            .unwrap()
            .left()
            < out
                .text_metrics_in(&b, &terminal)?
                .page_ink_bounds()
                .unwrap()
                .left()
    );
    let display = svg(&out)?;
    for value in ["14.000", "19.000"] {
        assert_eq!(
            display
                .matches(&format!("aria-label=\"final {value}\""))
                .count(),
            1
        );
    }
    Ok(())
}
