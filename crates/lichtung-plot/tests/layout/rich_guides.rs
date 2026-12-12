use lichtung_plot::{
    elements::{LayerKey, Overlay, PointLayer},
    guides::{CanvasLegendPolicy, LegendPolicy},
    kind,
    layout::FacetSpec,
    output::Format,
    text::{
        FontFamily, FontStack, TextBounds, TextFit, TextFitGrouping, TextLayout, TextVisibility,
    },
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result, Text, TextRun,
    TextRunStyle, TextSyntax,
};

fn line() -> Plot<kind::Line> {
    Plot::line(
        NumericValues::new("x", [1., 2., 3., 4.]),
        NumericValues::new("y", [3., 1., 4., 2.]),
    )
}

fn layer(label: Text) -> PointLayer {
    PointLayer::new(NumericValues::new("x", [1.]), NumericValues::new("y", [2.]))
        .color(Color::rgb(10, 20, 30))
        .legend_label(label)
}

fn fraction(alt: &str) -> Text {
    Text::runs(vec![TextRun::Math(r"\frac{1}{2}".into())
        .style(TextRunStyle::default().color(Color::rgb(17, 51, 85)))])
    .alt_text(alt)
}

fn svg(output: &Output) -> Result<String> {
    Ok(String::from_utf8(output.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
}

fn check_fraction(svg: &str, alt: &str, count: usize) {
    let doc = roxmltree::Document::parse(svg).unwrap();
    let mut seen = 0;
    for group in doc
        .descendants()
        .filter(|n| n.attribute("aria-label") == Some(alt))
    {
        let visible: String = group
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text())
            .collect();
        assert_eq!(visible, "12");
        assert!(group
            .descendants()
            .any(|n| n.has_tag_name("rect") && n.attribute("fill") == Some("#113355")));
        seen += 1;
    }
    assert_eq!(seen, count, "{alt}");
}

#[test]
fn continuous_titles_use_the_consuming_guide_and_reject_incompatible_shared_text() -> Result<()> {
    let heat = Plot::heatmap(
        CategoryValues::new("a", ["A", "B"])?,
        CategoryValues::new("b", ["C", "C"])?,
        NumericValues::new("color", [1., 2.]),
    )
    .color_label(fraction("value"));
    assert!(heat.get_recipe().is_err());
    let rotated = fraction("vertical")
        .layout(TextLayout::default().rotation(lichtung_plot::text::TextRotation::degrees(90.)?));
    check_fraction(
        &svg(&heat.clone().color_label(rotated).render()?)?,
        "vertical",
        1,
    );
    check_fraction(&svg(&heat.render()?)?, "value", 1);
    let page = Canvas::grid(1, 2)?.size(1200, 540).panel(0, 0, &heat)?;
    let local = page.clone().panel(0, 1, &heat)?;
    check_fraction(&svg(&local.render()?)?, "value", 2);
    let shared = local.legend_policy(CanvasLegendPolicy::Shared);
    check_fraction(&svg(&shared.render()?)?, "value", 1);
    assert!(page
        .panel(0, 1, heat.color_label(fraction("other")))?
        .legend_policy(CanvasLegendPolicy::Shared)
        .preflight()
        .is_err());
    Ok(())
}

#[test]
fn layer_keys_use_tree_identity_and_full_mark_compatibility() -> Result<()> {
    let host = line().point_layer(layer(fraction("first")));
    assert!(host.get_recipe().is_err());
    let with_key = host.clone().overlay_with(
        line(),
        Overlay::default().key(LayerKey::Label(fraction("second"))),
    )?;
    assert!(with_key.get_recipe().is_err());
    let out = with_key.render()?;
    let display = svg(&out)?;
    check_fraction(&display, "first", 1);
    check_fraction(&display, "second", 1);
    assert!(!display.contains("\\frac"));
    let outline = out.encode(Format::svg())?;
    assert!(!std::str::from_utf8(&outline).unwrap().contains("<text"));
    let shared = Canvas::grid(1, 2)?
        .size(1200, 540)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, &host)?;
    check_fraction(
        &svg(&shared.clone().panel(0, 1, &host)?.render()?)?,
        "first",
        1,
    );
    let conflict = line().point_layer(layer(fraction("first")).color(Color::rgb(2, 3, 4)));
    assert!(shared.panel(0, 1, conflict)?.preflight().is_err());
    Ok(())
}

#[test]
fn guide_group_fit_retries_each_original_member() -> Result<()> {
    let layout =
        TextLayout::default().fit(TextFit::shrink_to(3.)?.grouping(TextFitGrouping::Uniform));
    let short = fraction("short").layout(layout.clone());
    let long = Text::from_markup("MMMMMMMM $1_2$", TextSyntax::Mathtext)?
        .alt_text("long")
        .layout(layout.bounds(TextBounds::new(Some(45.), None, None)?));
    let plot = line().point_layer(layer(short)).point_layer(layer(long));
    let display = svg(&plot.render()?)?;
    check_fraction(&display, "short", 1);
    assert!(!display.contains("$1_2$") && display.contains("aria-label=\"long\""));
    Ok(())
}

#[test]
fn guide_font_admission_obeys_visibility_and_facets() -> Result<()> {
    let missing = Text::runs(vec![TextRun::from("hidden").style(
        TextRunStyle::default().family(FontStack::new([FontFamily::named(
            "Missing guide family",
        )?])?),
    )]);
    let plot = line().point_layer(layer(missing.clone()));
    assert!(plot.clone().legend(LegendPolicy::Hidden).render().is_ok());
    assert!(plot
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("Missing guide family"));
    let hidden = missing.layout(TextLayout::default().visibility(TextVisibility::hidden()));
    let plot = line()
        .point_layer(layer(hidden))
        .point_layer(layer(fraction("visible key")));
    check_fraction(&svg(&plot.render()?)?, "visible key", 1);
    let plot = line()
        .facet(FacetSpec::column(CategoryValues::new(
            "panel",
            ["a", "a", "b", "b"],
        )?))
        .overlay_with(
            line(),
            Overlay::default().key(LayerKey::Label(fraction("facet key"))),
        )?;
    check_fraction(&svg(&plot.render()?)?, "facet key", 1);
    Ok(())
}
