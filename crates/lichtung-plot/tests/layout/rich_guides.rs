use lichtung_plot::{
    elements::{LayerKey, LayerSlot, Overlay, PointLayer},
    guides::{CanvasLegendPolicy, GuideTextRole, LegendComposition, LegendPolicy},
    kind,
    layout::{FacetSpec, PanelPath},
    output::Format,
    scales::{ScaleChannel, ScaleRef},
    text::{
        FontFamily, FontStack, TextBounds, TextFit, TextFitGrouping, TextLayout, TextVisibility,
    },
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result, Text, TextRun,
    TextRunStyle, TextSyntax, TextTarget,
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
        CategoryValues::new("a", ["A", "B", "D"])?,
        CategoryValues::new("b", ["C", "C", "C"])?,
        NumericValues::nullable("color", [Some(1.), Some(2.), None]),
    )
    .color_label(fraction("value").layout(vertical.clone()));
    heat.get_recipe()?;
    let page = Canvas::grid(1, 2)?.size(1200, 540).panel(0, 0, &heat)?;
    let local = page.clone().panel(0, 1, &heat)?;
    let out = local.render()?;
    check_fraction(&svg(&out)?, "value", 2);
    let title = TextTarget::guide_title(0);
    let left = PanelPath::root().panel(0, 0);
    let right = PanelPath::root().panel(0, 1);
    assert!(out.text_metrics(title.clone()).is_err());
    let a = out.text_metrics_in(&left, title.clone())?;
    let b = out.text_metrics_in(&right, title.clone())?;
    assert!(a.page_logical_bounds().unwrap().left() < b.page_logical_bounds().unwrap().left());
    let shared = local.legend_policy(CanvasLegendPolicy::Shared);
    let out = shared.render()?;
    assert!(out.text_metrics_in(&left, title.clone()).is_err());
    let [start, end] = out.text_metrics(title)?.lines()[0].page_baseline().unwrap();
    assert!((end.0 - start.0).abs() < 1e-9);
    let display = svg(&out)?;
    check_fraction(&display, "value", 1);
    let doc = roxmltree::Document::parse(&display).unwrap();
    let missing = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("Missing"))
        .unwrap();
    let coord = |attr| missing.attribute(attr).unwrap().parse::<f64>().unwrap();
    assert_eq!(
        out.text_metrics(TextTarget::guide_missing(0))?.lines()[0]
            .page_baseline()
            .unwrap()[0],
        (coord("x"), coord("y"))
    );
    assert!(out.text_metrics(TextTarget::guide_entry(0, 0)).is_err());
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
            "layer_key={kind='label',text={plain='override',layout={alignment='end'}}}",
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
series_key={{kind="label",text={{plain="source",layout={{alignment="start"}}}}}}
"#
            ),
        )?;
        let recipe = Recipe::read(&path)?;
        let style = recipe.style()?;
        assert!(style.bindings().is_empty());
        let RecipeFigure::Line(plot) = recipe.build_with(&bindings)? else {
            panic!("expected line")
        };
        style.write(&path)?;
        let projected = std::fs::read_to_string(&path)?;
        plot.recipe_with_scope(&path, lichtung_plot::recipe::PlotRecipeScope::Style)?;
        assert_eq!(projected, std::fs::read_to_string(&path)?);
        let style = projected.parse::<toml_edit::DocumentMut>().unwrap();
        let request = style["plot"].get("added_layers");
        assert_eq!(request.is_some(), label.is_some());
        if let Some(layers) = request {
            let key = &layers[0]["layer_key"];
            assert_eq!(
                key["layout"]["alignment"].as_str(),
                Some(if directive.is_empty() { "start" } else { "end" })
            );
            assert!(key.get("text").is_none());
        }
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
    let style = inherited.get_recipe()?.style()?;
    let receiver = scatter()
        .hue(CategoryValues::new(
            "site",
            ["East", "East", "West", "West"],
        )?)
        .series_key(LayerKey::Hidden)
        .overlay(
            line()
                .series_key(LayerKey::Label(
                    Text::math(r"\frac{1}{2}").alt_text("receiver"),
                ))
                .point_layer(layer(Text::new("Current"))),
        )?;
    let applied = receiver.apply_style(&style)?;
    assert_eq!(applied.get_series_key(), &LayerKey::Hidden);
    let display = svg(&applied.render()?)?;
    check_fraction(&display, "receiver", 1);
    assert!(display.contains(">Current<") && !display.contains("model"));
    let page = Canvas::grid(1, 2)?
        .size(1200, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, overlay)?;
    let out = page.clone().panel(0, 1, &series)?.render()?;
    let display = svg(&out)?;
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
    // The supplemental series is merged once, alongside its independent
    // point layer. Separate restarts entry indices after the hue section.
    let separate = page
        .clone()
        .legend_composition(LegendComposition::Separate)
        .panel(0, 1, &series)?
        .render()?;
    for (output, section, first) in [(&out, 0, 2), (&separate, 1, 0)] {
        let data = svg(output)?;
        let doc = roxmltree::Document::parse(&data).unwrap();
        for (target, source) in [
            (TextTarget::guide_title(0), "Site"),
            (TextTarget::guide_entry(0, 0), "East"),
            (TextTarget::guide_entry(0, 1), "West"),
            (TextTarget::guide_entry(section, first + 1), "Sample"),
        ] {
            let text = doc
                .descendants()
                .find(|n| n.has_tag_name("text") && n.text() == Some(source))
                .unwrap();
            let coord = |attr| text.attribute(attr).unwrap().parse::<f64>().unwrap();
            assert_eq!(
                output.text_metrics(target)?.lines()[0]
                    .page_baseline()
                    .unwrap()[0],
                (coord("x"), coord("y"))
            );
        }
        assert!(output
            .text_metrics(TextTarget::guide_entry(section, first))?
            .visible_bounds()
            .is_some());
        assert!(output
            .text_metrics(TextTarget::guide_entry(section, first + 2))
            .is_err());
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
    let absent = plot.clone().legend(LegendPolicy::Hidden).render()?;
    assert!(absent.text_metrics(TextTarget::guide_entry(0, 0)).is_err());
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
    let out = plot
        .point_layer(layer(
            Text::new("cut").layout(
                TextLayout::default()
                    .bounds(TextBounds::new(Some(0.), None, None)?)
                    .overflow(lichtung_plot::text::TextOverflow::clip()),
            ),
        ))
        .render()?;
    assert!(out.text_metrics(TextTarget::guide_entry(0, 0))?.is_hidden());
    assert!(out
        .text_metrics(TextTarget::guide_entry(0, 1))?
        .visible_bounds()
        .is_some());
    let clipped = out.text_metrics(TextTarget::guide_entry(0, 2))?;
    assert!(clipped.page_ink_bounds().is_some() && clipped.visible_bounds().is_none());
    check_fraction(&svg(&out)?, "visible key", 1);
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
    let out = plot.get_recipe()?.build_with(&bindings)?.render()?;
    let key = TextTarget::guide_entry(0, 0);
    assert!(out.text_metrics(key.clone())?.visible_bounds().is_some());
    assert!(out
        .text_metrics_in(&PanelPath::root().facet("a"), key)
        .is_err());
    check_fraction(&svg(&out)?, "facet key", 1);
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
    let out = Canvas::grid(1, 2)?
        .size(1300, 550)
        .panel(0, 0, &points)?
        .name_panel(0, 0, "points")?
        .panel(0, 1, &lines)?
        .render()?;
    let title =
        |panel, channel| TextTarget::scale_title(ScaleRef::at(panel, LayerSlot::Primary, channel));
    let area = title(
        PanelPath::root().panel_named("points"),
        ScaleChannel::PointSize,
    );
    let left = PanelPath::root().panel(0, 0);
    let right = PanelPath::root().panel(0, 1);
    assert!(out.text_metrics_in(&right, area.clone()).is_err());
    let a = out.text_metrics_in(&left, area)?;
    let color = out.text_metrics(title(left, ScaleChannel::PointColor))?;
    assert_ne!(
        a.lines()[0].page_baseline(),
        color.lines()[0].page_baseline()
    );
    let display = svg(&out)?;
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
    let out = facet.render()?;
    check_fraction(&svg(&out)?, "area", 2);
    let cell = |name| {
        out.text_metrics(title(
            PanelPath::root().facet(name),
            ScaleChannel::PointSize,
        ))
    };
    assert!(
        cell("a")?.page_logical_bounds().unwrap().left()
            < cell("b")?.page_logical_bounds().unwrap().left()
    );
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
    let out = lines.line_width_label(fitted).render()?;
    let metrics = out.text_metrics(title(PanelPath::root(), ScaleChannel::LineWidth))?;
    let display = svg(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    assert!(doc.descendants().any(|n| n.has_tag_name("text")
        && n.text().map(str::trim) == Some("MMMMMMMM")
        && n.attribute("font-size")
            .unwrap()
            .parse::<f64>()
            .unwrap()
            .to_bits()
            == metrics.font_size().to_bits()));
    assert!(metrics.font_size() < 20.);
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
    let target = TextTarget::scale_title(ScaleRef::at(
        PanelPath::root(),
        LayerSlot::Primary,
        ScaleChannel::PointSize,
    ));
    let absent = plot.clone().point_size_legend(false).render()?;
    assert!(absent.text_metrics(target.clone()).is_err());
    Canvas::grid(1, 1)?
        .panel(0, 0, plot)?
        .legend_policy(CanvasLegendPolicy::Hidden)
        .preflight()?;
    let hidden = missing.layout(TextLayout::default().visibility(TextVisibility::hidden()));
    let out = base.clone().point_size_label(hidden).render()?;
    assert!(out.text_metrics(target)?.is_hidden());
    assert!(!svg(&out)?.contains("absent"));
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
fn categorical_channel_and_series_key_keep_distinct_owners() -> Result<()> {
    let out = scatter()
        .point_color(lichtung_plot::scales::ColorChannel::categorical(
            CategoryValues::new("site", ["West", "West", "East", "West"])?,
        ))
        .overlay(line().series_key(LayerKey::Label("East".into())))?
        .size(900, 540)
        .render()?;
    let color = ScaleRef::at(
        PanelPath::root(),
        LayerSlot::Primary,
        ScaleChannel::PointColor,
    );
    let group = out.text_metrics(TextTarget::scale_entry(color.clone(), 1))?;
    let series = out.text_metrics(TextTarget::guide_entry(0, 0))?;
    assert_ne!(
        group.lines()[0].page_baseline(),
        series.lines()[0].page_baseline()
    );
    let display = svg(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let positions: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("text") && n.text() == Some("East"))
        .map(|n| {
            let coord = |attr| n.attribute(attr).unwrap().parse::<f64>().unwrap();
            (coord("x"), coord("y"))
        })
        .collect();
    for label in [group, series] {
        assert!(positions.contains(&label.lines()[0].page_baseline().unwrap()[0]));
    }
    assert!(out
        .text_metrics(TextTarget::scale_number(color, 1))
        .is_err());
    Ok(())
}

#[test]
fn full_scale_dedup_uses_all_title_semantics() -> Result<()> {
    use lichtung_plot::scales::{ColorChannel, ScaleShare};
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
        let out = combined.render()?;
        let title = |layer| {
            out.text_metrics(TextTarget::scale_title(ScaleRef::at(
                PanelPath::root(),
                layer,
                ScaleChannel::PointColor,
            )))
        };
        let primary = title(LayerSlot::Primary)?;
        let added = title(LayerSlot::Added(0));
        if expected == 1 {
            assert!(added.is_err());
        } else {
            assert_ne!(
                primary.lines()[0].page_baseline(),
                added?.lines()[0].page_baseline()
            );
        }
        let display = svg(&out)?;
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
    let out = shared
        .clone()
        .panel(0, 1, line().point_layer(layer(second)))?
        .render()?;
    let display = svg(&out)?;
    let widths = [0, 1].map(|i| {
        out.text_metrics(TextTarget::guide_entry(0, i))
            .unwrap()
            .lines()[0]
            .advance()
    });
    assert_ne!(widths[0].to_bits(), widths[1].to_bits());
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
    let out = every.render()?;
    assert!(out.text_metrics(TextTarget::guide_entry(0, 1))?.is_hidden());
    assert!(!out
        .text_metrics(TextTarget::Guide(0, GuideTextRole::Entry, 2))?
        .is_hidden());
    check_fraction(&svg(&out)?, "third", 1);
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
        assert_eq!(
            size.to_bits(),
            output
                .text_metrics(TextTarget::guide_entry(0, 0))?
                .font_size()
                .to_bits()
        );
        Ok(size)
    };
    assert!(selected(500)? < selected(1100)?);
    Ok(())
}
