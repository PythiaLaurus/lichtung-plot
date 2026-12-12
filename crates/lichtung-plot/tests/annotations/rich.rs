use lichtung_plot::{
    coordinates::{DataAreaCorner, DataCoordinate},
    elements::PlotTextAnnotation,
    layout::FacetSpec,
    output::Format,
    plots::{HeatmapNullRowAnnotation, LabelEndpoints},
    scales::{ColorExtremes, ContinuousColorScale},
    text::{
        FontFamily, FontStack, TextBounds, TextCoordinate, TextFit, TextLayout, TextOverflow,
        TextPosition, TextVisibility,
    },
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result, Text, TextRun,
    TextRunStyle,
};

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
        fraction("corner"),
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
    assert!(plot.get_recipe().is_err());
    let out = Canvas::grid(1, 2)?
        .size(960, 420)
        .panel(0, 0, plot)?
        .panel(0, 1, lichtung_plot::layout::TextPanel::new("", "")?)?
        .render()?;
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
    let outlined = out.encode(Format::svg())?;
    assert!(!std::str::from_utf8(&outlined).unwrap().contains("<text"));
    out.encode(Format::png())?;
    Ok(())
}

#[test]
fn merged_row_rebinds_the_prepared_tree_at_assigned_height() -> Result<()> {
    let plot = Plot::heatmap(
        CategoryValues::new("column", ["A", "B", "A", "B", "A", "B"])?,
        CategoryValues::new("row", ["A", "A", "B", "B", "C", "C"])?,
        NumericValues::nullable("value", [Some(-1.), Some(1.), None, None, None, None]),
    )
    .continuous_color_scale(
        ContinuousColorScale::diverging(0., None, None)?.extremes(ColorExtremes::with(
            None,
            None,
            Some(Color::rgb(0, 0, 0)),
        )),
    )
    .heatmap_null_row_annotation(HeatmapNullRowAnnotation::new(
        "C",
        fraction("absent").layout(
            TextLayout::default()
                .bounds(TextBounds::new(Some(40.), None, None)?)
                .fit(TextFit::range(9., 14.)?),
        ),
    )?);
    let excluded = missing()?.layout(TextLayout::default().visibility(TextVisibility::every(
        2,
        0,
        LabelEndpoints::None,
    )?));
    let selected = plot
        .clone()
        .heatmap_null_row_annotation(HeatmapNullRowAnnotation::new("B", excluded)?);
    assert!(selected.get_recipe().is_err());
    let display = svg(&selected.render()?)?;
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
