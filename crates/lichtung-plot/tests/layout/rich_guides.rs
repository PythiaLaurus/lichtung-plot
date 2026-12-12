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
    let vertical = TextLayout::default().rotation(lichtung_plot::text::TextRotation::degrees(90.)?);
    let heat = Plot::heatmap(
        CategoryValues::new("a", ["A", "B"])?,
        CategoryValues::new("b", ["C", "C"])?,
        NumericValues::new("color", [1., 2.]),
    )
    .color_label(fraction("value").layout(vertical.clone()));
    heat.get_recipe()?;
    let page = Canvas::grid(1, 2)?.size(1200, 540).panel(0, 0, &heat)?;
    let local = page.clone().panel(0, 1, &heat)?;
    check_fraction(&svg(&local.render()?)?, "value", 2);
    let shared = local.legend_policy(CanvasLegendPolicy::Shared);
    let display = svg(&shared.render()?)?;
    check_fraction(&display, "value", 1);
    let doc = roxmltree::Document::parse(&display).unwrap();
    assert!(doc.descendants().any(|n| n.has_tag_name("rect")
        && n.attribute("fill") == Some("#113355")
        && n.attribute("transform")
            .is_some_and(|t| t.starts_with("rotate(90,"))));
    assert!(page
        .panel(0, 1, heat.color_label(fraction("other").layout(vertical)))?
        .legend_policy(CanvasLegendPolicy::Shared)
        .preflight()
        .is_err());
    Ok(())
}

#[test]
fn layer_keys_use_tree_identity_and_full_mark_compatibility() -> Result<()> {
    use lichtung_plot::recipe::{Bindings, RecipeFigure};
    let host = line().point_layer(layer(fraction("first")));
    let with_key = host.clone().overlay_with(
        line().series_key(LayerKey::Label("replaced".into())),
        Overlay::default().key(LayerKey::Label(fraction("second"))),
    )?;
    let x = NumericValues::new("x", [1., 2.]);
    let y = NumericValues::new("y", [2., 3.]);
    let bindings = Bindings::new()
        .bind("x", &x)?
        .bind("y", &y)?
        .bind("points_x", &x)?
        .bind("points_y", &y)?
        .bind("layer_0_x", &x)?
        .bind("layer_0_y", &y)?;
    let RecipeFigure::Line(with_key) = with_key.get_recipe()?.build_with(&bindings)? else {
        panic!("expected line")
    };
    let out = with_key.render()?;
    let display = svg(&out)?;
    check_fraction(&display, "first", 1);
    check_fraction(&display, "second", 1);
    assert!(!display.contains("replaced"));
    assert!(!display.contains("\\frac"));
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
fn attachment_keys_override_only_the_attached_series_request() -> Result<()> {
    use lichtung_plot::recipe::{Bindings, Recipe, RecipeFigure};
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("keys.toml");
    let bindings = Bindings::new()
        .bind("x", NumericValues::new("x", [1., 2.]))?
        .bind("y", NumericValues::new("y", [3., 4.]))?
        .bind("site", CategoryValues::new("site", ["East", "West"])?)?;
    for (directive, mapped, label) in [
        ("", true, Some("source")),
        ("layer_key={kind='auto'}", true, None),
        ("layer_key={kind='hidden'}", false, None),
        (
            "layer_key={kind='label',text='override'}",
            false,
            Some("override"),
        ),
    ] {
        std::fs::write(
            &path,
            format!(
                r#"
recipe_version="0.5.0"
[bindings.x]
[bindings.y]
[bindings.site]
[plot]
kind="line"
input.xy={{x={{binding="x"}},y={{binding="y"}}}}
series_key={{kind="hidden"}}
[[plot.added_layers]]
kind="scientific"
slot=0
{directive}
[plot.added_layers.plot]
kind="scatter"
input.xy={{x={{binding="x"}},y={{binding="y"}}}}
hue={{binding="site"}}
series_key={{kind="label",text="source"}}
"#
            ),
        )?;
        let RecipeFigure::Line(plot) = Recipe::read(&path)?.build_with(&bindings)? else {
            panic!("expected line")
        };
        assert_eq!(plot.get_series_key(), &LayerKey::Hidden);
        let display = svg(&plot.render()?)?;
        for name in ["East", "West", "source", "override"] {
            let expected = if matches!(name, "East" | "West") {
                mapped
            } else {
                label == Some(name)
            };
            assert_eq!(
                display.contains(&format!(">{name}<")),
                expected,
                "{directive} {name}"
            );
        }
        plot.recipe(&path)?;
        let doc = std::fs::read_to_string(&path)?
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        let layer = &doc["plot"]["added_layers"][0];
        assert_eq!(
            layer["plot"].get("series_key").is_some(),
            directive.is_empty()
        );
        assert_eq!(layer.get("layer_key").is_some(), !directive.is_empty());
    }
    Ok(())
}

#[test]
fn shared_series_keeps_mappings_and_independent_point_layers() -> Result<()> {
    let series = line()
        .theme(lichtung_plot::Theme::publication())
        .series_key(LayerKey::Label(fraction("model")));
    let overlay = scatter()
        .hue(CategoryValues::new(
            "site",
            ["East", "East", "West", "West"],
        )?)
        .series_key(LayerKey::Label("hidden".into()))
        .series_key(LayerKey::Hidden)
        .overlay(series.clone().point_layer(layer(Text::new("Sample"))))?;
    let inherited = overlay.clone().series_key(LayerKey::Auto);
    assert!(inherited
        .get_recipe()?
        .style()
        .unwrap_err()
        .to_string()
        .contains("series_key"));
    let page = Canvas::grid(1, 2)?
        .size(1200, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, overlay)?;
    let display = svg(&page.clone().panel(0, 1, &series)?.render()?)?;
    check_fraction(&display, "model", 1);
    let doc = roxmltree::Document::parse(&display).unwrap();
    let labels: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .collect();
    assert!(!labels.contains(&"hidden"));
    for label in ["East", "West", "Sample"] {
        assert_eq!(
            labels.iter().filter(|&&s| s == label).count(),
            1,
            "{labels:?}"
        );
    }
    // A real Line key includes its markers, also when contributed by an overlay.
    assert!(page
        .panel(0, 1, series.show_markers(false))?
        .preflight()
        .is_err());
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
    let hidden = missing
        .clone()
        .layout(TextLayout::default().visibility(TextVisibility::hidden()));
    let plot = line()
        .point_layer(layer(hidden))
        .point_layer(layer(fraction("visible key")));
    check_fraction(&svg(&plot.render()?)?, "visible key", 1);
    let plot = line()
        .facet(FacetSpec::column(CategoryValues::new(
            "panel",
            ["a", "a", "b", "b"],
        )?))
        .series_key(LayerKey::Label(fraction("facet key")))
        .overlay_with(
            line().series_key(LayerKey::Label(missing)),
            Overlay::default().key(LayerKey::Auto),
        )?;
    let bindings = lichtung_plot::recipe::Bindings::new()
        .bind("x", NumericValues::new("x", [1., 2., 3., 4.]))?
        .bind("y", NumericValues::new("y", [3., 1., 4., 2.]))?
        .bind(
            "facet_column",
            CategoryValues::new("panel", ["a", "a", "b", "b"])?,
        )?
        .bind("layer_0_x", NumericValues::new("x", [1., 2.]))?
        .bind("layer_0_y", NumericValues::new("y", [2., 1.]))?;
    check_fraction(
        &svg(&plot.get_recipe()?.build_with(&bindings)?.render()?)?,
        "facet key",
        1,
    );
    Ok(())
}

fn scatter() -> Plot<kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [1., 2., 3., 4.]),
        NumericValues::new("y", [2., 1., 4., 3.]),
    )
}

fn channel() -> NumericValues {
    NumericValues::new("$raw_1$", [1., 2., 3., 4.])
}

#[test]
fn numeric_channel_titles_use_fitted_prose_in_real_panels() -> Result<()> {
    use lichtung_plot::scales::{ColorChannel, SizeScale, WidthScale};
    let points = scatter()
        .point_size(channel(), SizeScale::area(2., 5.)?)
        .point_size_label(fraction("area"))
        .point_color(ColorChannel::numeric(channel()))
        .color_label(fraction("colour"));
    points.get_recipe()?;
    let lines = line()
        .line_width(channel(), WidthScale::linear(1., 4.)?)
        .line_width_label(fraction("width"));
    lines.get_recipe()?;
    let display = svg(&Canvas::grid(1, 2)?
        .size(1300, 550)
        .panel(0, 0, &points)?
        .panel(0, 1, &lines)?
        .render()?)?;
    for alt in ["area", "colour", "width"] {
        check_fraction(&display, alt, 1);
    }
    assert!(!display.contains("\\frac"));
    let facet = points
        .size(1200, 550)
        .facet(FacetSpec::column(CategoryValues::new(
            "panel",
            ["a", "a", "b", "b"],
        )?));
    check_fraction(&svg(&facet.render()?)?, "area", 2);
    let fitted = Text::from_markup("MMMMMMMM $1_2$", TextSyntax::Mathtext)?
        .alt_text("fitted")
        .style(
            lichtung_plot::Theme::publication()
                .typography()
                .get_guides()
                .get_legend_title()
                .clone()
                .font_size(20.)?,
        )
        .layout(
            TextLayout::default()
                .bounds(TextBounds::new(Some(45.), None, None)?)
                .fit(TextFit::shrink_to(3.)?),
        );
    let display = svg(&lines.line_width_label(fitted).render()?)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    assert!(doc.descendants().any(|n| n.has_tag_name("text")
        && n.text().map(str::trim) == Some("MMMMMMMM")
        && n.attribute("font-size").unwrap().parse::<f64>().unwrap() < 20.));
    Ok(())
}

#[test]
fn numeric_channel_visibility_precedes_font_admission_and_fit_errors_propagate() -> Result<()> {
    use lichtung_plot::scales::SizeScale;
    let base = scatter().point_size(channel(), SizeScale::area(2., 5.)?);
    assert!(svg(&base.render()?)?.contains("$raw_1$"));
    assert!(!svg(&base.clone().point_size_label("").render()?)?.contains("$raw_1$"));
    let missing = Text::runs(vec![TextRun::from("absent").style(
        TextRunStyle::default().family(FontStack::new([FontFamily::named(
            "Missing channel family",
        )?])?),
    )]);
    let plot = base.clone().point_size_label(missing.clone());
    assert!(plot
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("Missing channel family"));
    plot.clone().point_size_legend(false).preflight()?;
    Canvas::grid(1, 1)?
        .panel(0, 0, plot)?
        .legend_policy(CanvasLegendPolicy::Hidden)
        .preflight()?;
    let hidden = missing.layout(TextLayout::default().visibility(TextVisibility::hidden()));
    assert!(!svg(&base.clone().point_size_label(hidden).render()?)?.contains("absent"));
    let too_narrow = fraction("cannot fit").layout(TextLayout::default().bounds(TextBounds::new(
        Some(1.),
        None,
        None,
    )?));
    let bad = base.point_size_label(too_narrow);
    assert!(bad.preflight().is_err());
    Ok(())
}

#[test]
fn full_scale_dedup_uses_all_title_semantics() -> Result<()> {
    use lichtung_plot::{
        elements::LayerSlot,
        layout::PanelPath,
        scales::{ColorChannel, ScaleChannel, ScaleRef, ScaleShare},
    };
    let plot = |alt| {
        scatter()
            .point_color(ColorChannel::numeric(channel()))
            .color_label(fraction(alt))
    };
    for (other, expected) in [("one", 1), ("two", 2)] {
        let combined = plot("one")
            .size(900, 600)
            .overlay(plot(other))?
            .scale_group_with(
                ScaleShare::Full,
                [LayerSlot::Primary, LayerSlot::Added(0)]
                    .map(|slot| ScaleRef::at(PanelPath::root(), slot, ScaleChannel::PointColor)),
            )?;
        let display = svg(&combined.render()?)?;
        check_fraction(&display, "one", 1);
        check_fraction(&display, "two", expected - 1);
    }
    Ok(())
}

#[test]
fn unbreakable_channel_title_contributes_to_panel_intrinsics() -> Result<()> {
    use lichtung_plot::scales::SizeScale;
    let title = Text::runs(vec![
        TextRun::from("W".repeat(34)).style(TextRunStyle::default().font_size(26.)?)
    ])
    .alt_text("channel atom");
    let plot = scatter()
        .point_size(channel(), SizeScale::area(2., 5.)?)
        .point_size_label(title);
    let display = svg(&plot.render()?)?;
    assert!(display.contains("aria-label=\"channel atom\""));
    assert!(plot
        .width(320)
        .render()
        .unwrap_err()
        .to_string()
        .contains("layout fit"));
    Ok(())
}

#[test]
fn different_run_trees_survive_shared_guides_and_skipped_runs_need_no_font() -> Result<()> {
    let first = Text::math("x_1").alt_text("same");
    let second = Text::runs(vec![TextRun::from("x"), TextRun::from("_1")]).alt_text("same");
    assert_eq!(first.as_str(), second.as_str());
    let shared = Canvas::grid(1, 2)?
        .size(1200, 540)
        .panel(0, 0, line().point_layer(layer(first.clone())))?
        .legend_policy(CanvasLegendPolicy::Shared);
    let display = svg(&shared
        .clone()
        .panel(0, 1, line().point_layer(layer(second)))?
        .render()?)?;
    assert_eq!(display.matches("aria-label=\"same\"").count(), 2);
    let conflict = first
        .clone()
        .alignment(lichtung_plot::text::TextAlignment::End);
    assert!(shared
        .panel(0, 1, line().point_layer(layer(conflict)))?
        .preflight()
        .is_err());

    let layout = TextLayout::default().visibility(TextVisibility::every(
        2,
        0,
        lichtung_plot::plots::LabelEndpoints::None,
    )?);
    let missing = Text::runs(vec![TextRun::from("skip").style(
        TextRunStyle::default().family(FontStack::new([FontFamily::named(
            "Missing skipped family",
        )?])?),
    )]);
    let every = line()
        .point_layer(layer(first.layout(layout.clone())))
        .point_layer(layer(missing.layout(layout.clone())))
        .point_layer(layer(fraction("third").layout(layout)));
    check_fraction(&svg(&every.render()?)?, "third", 1);
    Ok(())
}

#[test]
fn shared_guide_freezes_the_font_selected_at_parent_width() -> Result<()> {
    let title = Text::from_markup(format!("{} $1_2$", "W".repeat(36)), TextSyntax::Mathtext)?
        .alt_text("parent fit")
        .style(
            lichtung_plot::Theme::publication()
                .typography()
                .get_guides()
                .get_legend_label()
                .clone()
                .font_size(22.)?,
        )
        .layout(TextLayout::default().fit(TextFit::shrink_to(4.)?));
    let plot = line().point_layer(layer(title));
    let page = Canvas::grid(1, 1)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, plot)?;
    let selected = |width| -> Result<f64> {
        let output = page.clone().size(width, 450).render()?;
        let display = svg(&output)?;
        let doc = roxmltree::Document::parse(&display).unwrap();
        let label = doc
            .descendants()
            .find(|n| n.attribute("aria-label") == Some("parent fit"))
            .unwrap();
        let size = label
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text().is_some_and(|s| s.starts_with('W')))
            .unwrap()
            .attribute("font-size")
            .unwrap()
            .parse::<f64>()
            .unwrap();
        assert!(!display.contains("$1_2$"));
        Ok(size)
    };
    assert!(selected(500)? < selected(1100)?);
    Ok(())
}
