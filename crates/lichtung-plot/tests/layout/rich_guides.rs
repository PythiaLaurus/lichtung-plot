use lichtung_plot::{
    coordinates::Orientation,
    elements::{LayerKey, LayerSlot, PointLayer},
    guides::{
        CanvasLegendPolicy, GuideHit, LegendComposition, LegendEntry, LegendGroup, LegendSymbol,
    },
    kind,
    layout::PanelPath,
    output::Format,
    scales::{ColorDomain, ContinuousColorScale, Normalization, ScaleChannel, ScaleRef},
    text::{FontFamily, FontStack, TextFit, TextLayout, TextVisibility},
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

#[test]
fn continuous_titles_use_the_consuming_guide_and_reject_incompatible_shared_text() -> Result<()> {
    let vertical = TextLayout::default().rotation(lichtung_plot::text::TextRotation::degrees(90.)?);
    let heat = Plot::heatmap(
        CategoryValues::new("a", ["A", "B", "D"])?,
        CategoryValues::new("b", ["C", "C", "C"])?,
        NumericValues::nullable("color", [Some(1.), Some(2.), None]),
    )
    .color_label(fraction("value").layout(vertical.clone()));
    let page = Canvas::grid(1, 2)?.size(1200, 540).panel(0, 0, &heat)?;
    let local = page.clone().panel(0, 1, &heat)?;
    let out = local.render()?;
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
fn shared_series_keeps_mappings_and_independent_point_layers() -> Result<()> {
    let series = line()
        .theme(lichtung_plot::Theme::publication())
        .series_key(LayerKey::Label(fraction("model")));
    let overlay = scatter()
        .hue(CategoryValues::new(
            "site",
            ["East", "East", "West", "West"],
        )?)
        .series_key(LayerKey::Hidden)
        .overlay(series.clone().point_layer(layer(Text::new("Sample"))))?;
    let page = Canvas::grid(1, 2)?
        .size(1200, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, overlay)?;
    let out = page.clone().panel(0, 1, &series)?.render()?;
    // The supplemental series is merged once, alongside its independent
    // point layer. Separate restarts entry indices after the hue section.
    let separate = page
        .clone()
        .legend_composition(LegendComposition::Separate)
        .panel(0, 1, &series)?
        .render()?;
    for (output, section, first) in [(&out, 0, 2), (&separate, 1, 0)] {
        let data = svg(output)?;
        assert_eq!(data.matches("aria-label=\"model\"").count(), 1);
        let doc = roxmltree::Document::parse(&data).unwrap();
        for (target, source) in [
            (TextTarget::guide_entry(0, 0), "East"),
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
fn scale_title_requires_the_emitting_panel_even_with_a_named_reference() -> Result<()> {
    use lichtung_plot::scales::SizeScale;
    let points = scatter()
        .point_size(channel(), SizeScale::area(2., 5.)?)
        .point_size_label(fraction("area"));
    let out = Canvas::grid(1, 2)?
        .size(1300, 550)
        .panel(0, 0, &points)?
        .name_panel(0, 0, "points")?
        .panel(0, 1, &points)?
        .render()?;
    let title = |panel| {
        TextTarget::scale_title(ScaleRef::at(
            panel,
            LayerSlot::Primary,
            ScaleChannel::PointSize,
        ))
    };
    let area = title(PanelPath::root().panel_named("points"));
    let left = PanelPath::root().panel(0, 0);
    let right = PanelPath::root().panel(0, 1);
    assert!(out.text_metrics_in(&right, area.clone()).is_err());
    let a = out.text_metrics_in(&left, area)?;
    let b = out.text_metrics(title(right))?;
    assert!(a.page_logical_bounds().unwrap().left() < b.page_logical_bounds().unwrap().left());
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
    }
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
    assert!(!out.text_metrics(TextTarget::guide_entry(0, 2))?.is_hidden());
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

fn polygon_corner(polygon: roxmltree::Node<'_, '_>) -> (f64, f64) {
    let vertices = polygon.attribute("points").unwrap();
    let (x, y) = vertices
        .split_whitespace()
        .next()
        .unwrap()
        .split_once(',')
        .unwrap();
    (x.parse().unwrap(), y.parse().unwrap())
}

#[test]
fn authored_keys_keep_ordinal_paint_and_text_at_their_own_anchor() -> Result<()> {
    use lichtung_plot::{
        layout::{InkExtent, PaintRole, RectRef},
        recipe::CanvasRecipeScope,
    };
    let blue = Color::rgba(16, 32, 48, 0.375)?;
    let other = Color::rgb(171, 205, 239);
    let clear = Color::rgba(1, 2, 3, 0.)?;
    let keys = LegendGroup::entries([
        LegendEntry::new("same", LegendSymbol::fill(blue)),
        LegendEntry::new("same", LegendSymbol::fill(other)),
        LegendEntry::new(fraction("ratio"), LegendSymbol::fill(clear)),
        LegendEntry::new("same", LegendSymbol::fill(blue)),
    ])?;
    let mut page = Canvas::grid(2, 2)?
        .legend_policy(CanvasLegendPolicy::Hidden)
        .panel_span(0, 1, 2, 1, &keys)?
        .name_panel(0, 1, "key")?;
    let frame = page.render_for_picking()?;
    let out = frame.output();
    let owner = PanelPath::root().panel_named("key");
    let report = out.layout_report()?;
    assert!(frame.elements().is_empty());
    assert!(report.rect(&RectRef::plot_area("key")).is_err());
    let batch = report
        .paint_order()
        .iter()
        .find(|b| b.role() == PaintRole::Legend)
        .unwrap();
    assert_eq!(batch.owner(), &PanelPath::root().panel(0, 1));
    assert!(matches!(batch.ink(), InkExtent::Bounds(_)));
    assert!(out
        .text_metrics_in(&owner, TextTarget::guide_title(0))
        .is_err());
    let entry = |i| out.text_metrics_in(&owner, TextTarget::guide_entry(0, i));
    let tops = [0, 1, 2, 3].map(|i| entry(i).unwrap().page_logical_bounds().unwrap().top());
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]));
    let display = svg(out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let swatches: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("polygon"))
        .collect();
    let fills: Vec<_> = swatches
        .iter()
        .map(|n| n.attribute("fill").unwrap())
        .collect();
    assert_eq!(fills, ["#102030", "#ABCDEF", "#010203", "#102030"]);
    assert_eq!(swatches[0].attribute("fill-opacity"), Some("0.375"));
    assert_eq!(display.matches(">same</text>").count(), 3);
    assert!(display.contains("aria-label=\"ratio\""));

    for scope in [
        CanvasRecipeScope::Full,
        CanvasRecipeScope::Style,
        CanvasRecipeScope::Layout,
    ] {
        assert!(page
            .get_recipe_with_scope(scope)
            .unwrap_err()
            .to_string()
            .contains("LegendGroup"));
    }
    page.place_panel_named("key", keys.title(Text::math("x_1")), true)?;
    let titled = page.render()?;
    let title = titled.text_metrics_in(&owner, TextTarget::guide_title(0))?;
    assert!(title.visible_bounds().is_some());
    assert!(titled.height() > out.height());
    assert_eq!(svg(out)?, display);

    // Probe the old frame at the published keys, not at the label boxes.
    for (index, color) in [blue, other, clear, blue].into_iter().enumerate() {
        let (x, y) = polygon_corner(swatches[index]);
        let y = y - 0.5;
        assert!(frame.hit_test((x - 0.5, y))?.is_empty());
        let hits = frame.hit_test((x + 0.5, y))?;
        if color == clear {
            assert!(hits.is_empty());
            continue;
        }
        let [hit] = hits.as_slice() else {
            panic!("{hits:?}")
        };
        let expected = GuideHit::Swatch {
            section: 0,
            index,
            color,
        };
        assert_eq!(hit.guide(), Some(&expected));
        assert_eq!(hit.panel(), batch.owner());
        assert!(hit.element().is_none() && hit.layer_slot().is_none());
        assert!(hit.source_rows().is_none() && hit.data_position().is_none());
    }
    Ok(())
}

#[test]
fn overlaid_key_keeps_repeated_strokes_in_paint_order() -> Result<()> {
    use lichtung_plot::style::{LinePattern, PointShape, StyleOverride};

    let ink = Color::rgb(24, 36, 48);
    let wash = ink.alpha(0.375)?;
    let stroke = LegendSymbol::line(wash)
        .width(2.)?
        .pattern(LinePattern::Solid)?;
    let marker = LegendSymbol::point(ink)
        .shape(PointShape::Circle)?
        .radius(3)?
        .point_outline(StyleOverride::Disabled)?;
    let key = LegendSymbol::combine([stroke.clone(), marker, LegendSymbol::fill(wash), stroke])?;
    let group = LegendGroup::entries([LegendEntry::new("overlay", key)])?;
    let frame = Canvas::grid(1, 1)?
        .panel(0, 0, group)?
        .render_for_picking()?;
    let display = svg(frame.output())?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let circle = doc
        .descendants()
        .find(|n| n.has_tag_name("circle"))
        .unwrap();
    let coord = |name| circle.attribute(name).unwrap().parse::<f64>().unwrap();
    let parts = |dx| -> Result<Vec<_>> {
        let hits = frame.hit_test((coord("cx") + dx, coord("cy")))?;
        Ok(hits
            .iter()
            .map(|hit| match hit.guide() {
                Some(&GuideHit::Symbol { part, color, .. }) => (part, color),
                _ => panic!("unexpected key hit: {hit:?}"),
            })
            .collect())
    };
    // Only the opaque marker hides the first stroke. Both strokes survive beside it.
    assert_eq!(parts(0.)?, [(3, wash), (2, wash), (1, ink)]);
    assert_eq!(parts(4.)?, [(3, wash), (2, wash), (0, wash)]);
    Ok(())
}

#[test]
fn authored_group_does_not_join_a_shared_continuous_guide() -> Result<()> {
    let heat = Plot::heatmap(
        CategoryValues::new("x", ["A", "B"])?,
        CategoryValues::new("y", ["run", "run"])?,
        NumericValues::new("temperature", [20., 30.]),
    );
    let group = LegendGroup::entries([LegendEntry::new(
        "temperature",
        LegendSymbol::fill(Color::rgb(55, 66, 77)),
    )])?;
    let out = Canvas::grid(1, 2)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .theme(lichtung_plot::Theme::nature())
        .panel(0, 0, heat)?
        .panel(0, 1, group)?
        .render()?;
    let key = PanelPath::root().panel(0, 1);
    let local = out.text_metrics_in(&key, TextTarget::guide_entry(0, 0))?;
    let scale = out.text_metrics(TextTarget::guide_number(0, 0))?;
    assert!(local.visible_bounds().is_some() && scale.visible_bounds().is_some());
    assert!(out.text_metrics(TextTarget::guide_entry(0, 0)).is_err());
    assert!(out
        .text_metrics_in(&key, TextTarget::guide_number(0, 0))
        .is_err());
    Ok(())
}

#[test]
fn unlabelled_strip_keeps_duplicate_identity_across_a_transparent_cell() -> Result<()> {
    use lichtung_plot::layout::{InkExtent, PaintRole};

    let blue = Color::rgba(0, 24, 96, 0.5)?;
    let strip = LegendGroup::swatches([blue, Color::rgba(1, 2, 3, 0.)?, blue])?.cell_size(19.25)?;
    let frame = Canvas::grid(1, 2)?
        .panel(0, 1, strip)?
        .render_for_picking()?;
    assert!(!svg(frame.output())?.contains("<text "));
    let report = frame.output().layout_report()?;
    let batch = report
        .paint_order()
        .iter()
        .find(|b| b.role() == PaintRole::Legend)
        .unwrap();
    let InkExtent::Bounds(b) = batch.ink() else {
        panic!("missing strip ink")
    };
    let center = (b.left() + b.width() / 2., b.top() + b.height() / 2.);
    assert!(frame.hit_test(center)?.is_empty());
    let hits = frame.hit_test((center.0 + 19.25, center.1))?;
    assert_eq!(hits[0].panel(), &PanelPath::from((0, 1)));
    assert_eq!(
        hits[0].guide(),
        Some(&GuideHit::Swatch {
            section: 0,
            index: 2,
            color: blue
        })
    );
    Ok(())
}

#[test]
fn reused_colorbar_formats_at_each_canvas_anchor() -> Result<()> {
    let value = 7_f64.next_up();
    let scale = ContinuousColorScale::sequential(None, Some(ColorDomain::exact(value, value)?))?;
    let bar = LegendGroup::colorbar(scale)?.format(
        lichtung_plot::NumericFormat::default().set_function(|ctx| {
            let (_, column) = ctx.owner().canvas_cell().unwrap();
            Ok(lichtung_plot::formatting::NumericLabels::new(vec![
                format!("column {column}"),
            ]))
        }),
    );
    let frame = Canvas::grid(1, 2)?
        .panel(0, 0, &bar)?
        .panel(0, 1, bar)?
        .render_for_picking()?;
    let out = frame.output();
    let display = svg(out)?;
    assert!(display.contains(">column 0</text>") && display.contains(">column 1</text>"));
    let panel = PanelPath::from((0, 1));
    let ink = out
        .text_metrics_in(&panel, TextTarget::guide_number(0, 0))?
        .page_ink_bounds()
        .unwrap();
    let center = (ink.left() + ink.width() / 2., ink.top() + ink.height() / 2.);
    let hits = frame.hit_test_with_radius(center, ink.height())?;
    let expected = GuideHit::ColorbarTick {
        section: 0,
        index: 0,
        value,
    };
    assert_eq!(hits[0].panel(), &panel);
    assert_eq!(hits[0].guide(), Some(&expected));
    Ok(())
}

#[test]
fn routed_colorbar_picks_the_source_interval_beside_a_transparent_bin() -> Result<()> {
    use lichtung_plot::{data::IntervalClosed, guides::Legend};

    let ramp = lichtung_plot::Theme::publication()
        .color_scales()
        .get_sequential()
        .reversed();
    let scale = ContinuousColorScale::binned([0., 2., 9.], true, Some(ramp))?
        .alpha_range(Some((0., 0.375)))?;
    let color = scale.map_value(Some(9.))?;
    let plot = Plot::heatmap(
        CategoryValues::new("x", ["A", "B"])?,
        CategoryValues::new("y", ["run", "run"])?,
        NumericValues::new("mass", [1., 8.]),
    )
    .continuous_color_scale(scale);
    let frame = Canvas::grid(1, 2)?
        .panel(0, 0, plot)?
        .panel(0, 1, Legend::from_panel((0, 0)))?
        .render_for_picking()?;
    // Probe both sides of the published join in the destination, not the heatmap.
    let display = svg(frame.output())?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let tile = doc
        .descendants()
        .rfind(|n| n.has_tag_name("polygon"))
        .unwrap();
    let (x, y) = polygon_corner(tile);
    assert!(frame.hit_test((x + 1., y + 0.25))?.is_empty());
    let hits = frame.hit_test((x + 1., y - 0.25))?;
    let expected = GuideHit::ColorbarBin {
        section: 0,
        index: 1,
        lower: 2.,
        upper: 9.,
        closed: IntervalClosed::Right,
        color,
    };
    assert_eq!(hits[0].guide(), Some(&expected));
    assert_eq!(hits[0].panel(), &PanelPath::from((0, 1)));
    assert!(hits[0].element().is_none() && hits[0].source_rows().is_none());
    Ok(())
}

#[test]
fn binned_colorbar_png_samples_one_bin_per_pixel_at_uneven_boundaries() -> Result<()> {
    let scale = ContinuousColorScale::binned([0., 2., 7., 10.], false, None)?
        .alpha_range(Some((0.25, 0.75)))?;
    let bar = LegendGroup::colorbar(scale)?.orientation(Orientation::Horizontal);
    let out = Canvas::grid(1, 1)?
        .panel(0, 0, bar)?
        .size(384, 160)
        .render()?;
    let png = resvg::tiny_skia::Pixmap::decode_png(&out.encode(Format::png().transparent(true))?)
        .unwrap();
    // A scan through the middle bin must cross both joins without extra
    // opacity levels, gaps or overlaps. Locate it without assuming a font.
    let row = png
        .pixels()
        .chunks_exact(png.width() as usize)
        .max_by_key(|row| row.iter().filter(|p| p.alpha() == 128).count())
        .unwrap();
    let first = row.iter().position(|p| p.alpha() == 64).unwrap();
    let last = row.iter().rposition(|p| p.alpha() == 191).unwrap();
    let runs: Vec<_> = row[first..=last]
        .chunk_by(|a, b| a.alpha() == b.alpha())
        .map(|run| (run[0].alpha(), run.len()))
        .collect();
    let &[(64, low), (128, middle), (191, high)] = runs.as_slice() else {
        panic!("unexpected colorbar coverage: {runs:?}");
    };
    let width = low + middle + high;
    assert!(low.abs_diff(width / 5) <= 1 && middle.abs_diff(width / 2) <= 1);
    Ok(())
}

#[test]
fn opposite_extreme_control_points_preserve_the_midpoint() -> Result<()> {
    let span = (-f64::MAX, f64::MAX);
    let norm = Normalization::control_points([(span.0, 0.), (span.1, 1.)])?;
    assert_eq!(norm.forward_scalar(0.)?.to_bits(), 0.5_f64.to_bits());
    assert_eq!(norm.inverse(span, 0.5)?.to_bits(), 0);
    Ok(())
}

#[test]
fn cropped_colorbar_keeps_source_paint_and_projects_the_center_tick() -> Result<()> {
    let ramp = lichtung_plot::Theme::publication()
        .color_scales()
        .get_diverging()
        .clone();
    let scale =
        ContinuousColorScale::diverging(0., Some(ramp), Some(ColorDomain::exact(-4., 4.)?))?
            .normalization(Normalization::control_points([
                (-4., 0.25),
                (0., 0.375),
                (4., 0.75),
            ])?)?
            .alpha_range(Some((1., 0.)))?;
    let expected = scale.map_value(Some(-4.))?;
    let bar = LegendGroup::colorbar(scale)?.orientation(Orientation::Horizontal);
    let out = Canvas::grid(1, 1)?.panel(0, 0, bar)?.render()?;
    let display = svg(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let first = doc.descendants().find(|n| n.has_tag_name("stop")).unwrap();
    let paint = Color::hex(first.attribute("stop-color").unwrap())?
        .alpha(first.attribute("stop-opacity").unwrap().parse().unwrap())?;
    assert_eq!(paint, expected);

    let [low, center, high] = [0, 1, 2].map(|i| {
        let label = out
            .text_metrics_in(&PanelPath::from((0, 0)), TextTarget::guide_number(0, i))
            .unwrap();
        let ink = label.page_ink_bounds().unwrap();
        ink.left() + ink.width() / 2.
    });
    assert!((center - low - (high - low) * 0.25).abs() < 0.01);
    Ok(())
}

#[test]
fn legend_groups_isolate_same_domain_colorbars_and_orientations() -> Result<()> {
    use lichtung_plot::guides::Legend;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let format = lichtung_plot::NumericFormat::default().set_function(move |ctx| {
        let call = seen.fetch_add(1, Ordering::SeqCst);
        Ok(lichtung_plot::formatting::NumericLabels::new(
            (0..ctx.values().len())
                .map(|i| format!("s{call}-{i}"))
                .collect(),
        ))
    });
    let scale = ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0., 10.)?))?;
    let legend = Legend::groups([
        LegendGroup::colorbar(scale.clone())?
            .orientation(Orientation::Horizontal)
            .format(format.clone()),
        LegendGroup::colorbar(scale)?
            .orientation(Orientation::Vertical)
            .format(format),
    ])?;
    let out = Canvas::grid(1, 1)?.panel(0, 0, legend)?.render()?;
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let panel = PanelPath::from((0, 0));
    let pos = |section, index| {
        let bounds = out
            .text_metrics_in(&panel, TextTarget::guide_number(section, index))
            .unwrap()
            .page_logical_bounds()
            .unwrap();
        (bounds.left(), bounds.top())
    };
    let (h0, h1) = (pos(0, 0), pos(0, 1));
    let (v0, v1) = (pos(1, 0), pos(1, 1));
    assert!(h1.0 - h0.0 > (h1.1 - h0.1).abs());
    assert!(v0.1 - v1.1 > (v1.0 - v0.0).abs());
    assert!(h0.1 < v1.1);

    let display = svg(&out)?;
    assert!(display.contains(">s0-0</text>") && display.contains(">s1-0</text>"));
    Ok(())
}

fn continuous_map(extra_alpha: f64) -> lichtung_plot::scales::AlphaMapping {
    lichtung_plot::scales::AlphaMapping::Continuous {
        domain: [0., 1.],
        evaluated: vec![
            (0., 0.),
            (0.125, extra_alpha),
            (0.25, 0.25),
            (0.5, 0.5),
            (0.75, 0.75),
            (1., 1.),
        ],
    }
}

fn invalid_alpha_mappings() -> Result<Vec<lichtung_plot::scales::AlphaMapping>> {
    use lichtung_plot::{
        data::{RawKey, UnavailableKey},
        scales::AlphaMapping,
    };
    Ok(vec![
        AlphaMapping::Undeclared,
        AlphaMapping::Categorical(vec![]),
        AlphaMapping::Categorical(vec![(RawKey::from("a"), 0.2), (RawKey::from("a"), 0.8)]),
        AlphaMapping::Categorical(vec![(RawKey::Float(f64::NAN), 0.5)]),
        AlphaMapping::Categorical(vec![(
            RawKey::Unavailable(UnavailableKey::new("opaque")?),
            0.5,
        )]),
        AlphaMapping::Linear {
            domain: [1., 1.],
            range: [0., 1.],
        },
        AlphaMapping::Linear {
            domain: [0., 1.],
            range: [0., 1.1],
        },
        AlphaMapping::Log10 {
            domain: [0., 10.],
            range: [0., 1.],
        },
        AlphaMapping::Threshold {
            boundaries: vec![],
            alphas: vec![],
        },
        AlphaMapping::Threshold {
            boundaries: vec![2., 1.],
            alphas: vec![0.1, 0.5, 0.9],
        },
        AlphaMapping::Continuous {
            domain: [0., 1.],
            evaluated: vec![(0., 0.), (1., 1.)],
        },
        AlphaMapping::Continuous {
            domain: [0., 1.],
            evaluated: vec![
                (0., 0.),
                (0.25, 0.25),
                (0.5, 0.5),
                (0.75, 0.75),
                (1., 1.),
                (1.5, 1.),
            ],
        },
        continuous_map(1.5),
    ])
}

#[test]
fn alpha_group_validation_retains_full_mapping_and_defers_multipart_component() -> Result<()> {
    use lichtung_plot::{
        data::RawKey,
        guides::{Legend, LegendSource},
        scales::AlphaMapping,
    };

    let sym = LegendSymbol::point(Color::rgb(20, 40, 60));
    let combined = LegendSymbol::combine([LegendSymbol::line(None), sym.clone()])?;
    let linear = AlphaMapping::Linear {
        domain: [0., 1.],
        range: [0.2, 0.8],
    };
    for mapping in invalid_alpha_mappings()? {
        assert!(LegendGroup::alpha(mapping, sym.clone()).is_err());
    }

    let base = LegendGroup::alpha(continuous_map(0.2), sym.clone())?;
    for bad_examples in [vec![], vec![f64::NAN], vec![-0.1, 0.5], vec![0., 0.3, 1.]] {
        assert!(base.clone().examples(bad_examples).is_err());
    }
    assert!(base.examples([1., 0.125, 0.]).is_ok());

    let categorical = AlphaMapping::Categorical(vec![(RawKey::from("low"), 0.2)]);
    let singleton = AlphaMapping::Threshold {
        boundaries: vec![],
        alphas: vec![0.5],
    };
    assert!(LegendGroup::alpha(categorical.clone(), sym.clone())?
        .examples([0.])
        .is_err());
    assert!(LegendGroup::alpha(singleton.clone(), sym.clone())?
        .examples([0.])
        .is_err());

    let single = LegendGroup::alpha(linear.clone(), sym.clone())?;
    assert_eq!(single, single.clone().component(0)?);
    assert!(single.component(1).is_err());
    assert!(LegendGroup::entries([LegendEntry::new("x", sym.clone())])?
        .component(0)
        .is_err());

    let pending = LegendGroup::alpha(linear.clone(), combined)?;
    assert!(Legend::groups([pending.clone()]).is_err());
    assert!(Canvas::grid(1, 1)?.panel(0, 0, &pending).is_err());
    assert!(pending.clone().component(2).is_err());
    let resolved = pending.component(1)?;
    assert_eq!(
        Legend::groups([resolved.clone()])?.source(),
        LegendSource::Groups(std::slice::from_ref(&resolved))
    );

    let fmt = lichtung_plot::NumericFormat::default();
    assert!(
        Legend::groups([LegendGroup::alpha(categorical, sym.clone())?.format(fmt.clone())])
            .is_err()
    );
    assert!(Legend::groups([LegendGroup::alpha(singleton, sym.clone())?.format(fmt)]).is_err());
    assert!(Legend::groups([
        LegendGroup::alpha(linear, sym.clone())?.orientation(Orientation::Horizontal)
    ])
    .is_err());

    assert_ne!(
        LegendGroup::alpha(continuous_map(0.2), sym.clone())?.examples([0., 0.5, 1.])?,
        LegendGroup::alpha(continuous_map(0.9), sym.clone())?.examples([0., 0.5, 1.])?
    );
    assert_ne!(
        LegendGroup::alpha(
            AlphaMapping::Linear {
                domain: [0., 1.],
                range: [0.5, 0.5]
            },
            sym.clone()
        )?,
        LegendGroup::alpha(
            AlphaMapping::Linear {
                domain: [0., 2.],
                range: [0.5, 0.5]
            },
            sym
        )?
    );
    Ok(())
}

fn circle_geometry(node: roxmltree::Node<'_, '_>) -> (f64, f64, f64) {
    (
        node.attribute("cx").unwrap().parse().unwrap(),
        node.attribute("cy").unwrap().parse().unwrap(),
        node.attribute("r").unwrap().parse().unwrap(),
    )
}

fn guide_hits_at(
    frame: &lichtung_plot::elements::PickFrame,
    panel: &PanelPath,
    point: (f64, f64),
) -> Result<Vec<GuideHit>> {
    let hits = frame.hit_test(point)?;
    assert!(hits.iter().all(|h| {
        h.panel() == panel
            && h.element().is_none()
            && h.layer_slot().is_none()
            && h.source_rows().is_none()
            && h.data_position().is_none()
    }));
    Ok(hits
        .into_iter()
        .map(|h| h.guide().cloned().unwrap())
        .collect())
}

fn build_alpha_overlay_legend(
    base_line: Color,
    point_rgb: Color,
    outline_paint: Color,
    base_fill: Color,
    swatch_rgb: Color,
    unquantized: f64,
) -> Result<lichtung_plot::guides::Legend> {
    use lichtung_plot::{
        guides::Legend,
        layout::RelativeSpacing,
        scales::AlphaMapping,
        style::{LinePattern, PointShape, StyleOverride},
        theme::PointOutlineTheme,
    };

    let outline = PointOutlineTheme::new(outline_paint, RelativeSpacing::new(0.25)?)?;
    let combined = LegendSymbol::combine([
        LegendSymbol::line(base_line)
            .width(2.)?
            .pattern(LinePattern::Solid)?,
        LegendSymbol::point(point_rgb.alpha(0.25)?)
            .shape(PointShape::Circle)?
            .radius(5)?
            .point_outline(StyleOverride::Set(outline))?,
        LegendSymbol::fill(base_fill),
    ])?;
    let continuous = AlphaMapping::Continuous {
        domain: [0., 1.],
        evaluated: vec![
            (0., 0.1),
            (0.125, unquantized),
            (0.25, 0.25),
            (0.5, 0.5),
            (0.75, 0.75),
            (1., 0.0),
        ],
    };
    Legend::groups([
        LegendGroup::entries([LegendEntry::new(
            "reference",
            LegendSymbol::fill(Color::rgb(90, 90, 90)),
        )])?,
        LegendGroup::alpha(continuous, combined)?
            .component(1)?
            .examples([1.0, 0.5, 0.125])?
            .title("Reliability"),
        LegendGroup::alpha(
            AlphaMapping::Log10 {
                domain: [1., 100.],
                range: [0., 1.],
            },
            LegendSymbol::fill(swatch_rgb.alpha(0.3)?),
        )?
        .examples([1., 10., 100.])?,
    ])
}

#[test]
fn alpha_group_overlays_replace_selected_part_once_and_pick_in_multisection_legend() -> Result<()> {
    let base_line = Color::rgba(20, 40, 80, 0.6)?;
    let point_rgb = Color::rgb(180, 30, 50);
    let outline_paint = Color::rgba(15, 25, 35, 0.85)?;
    let base_fill = Color::rgba(40, 120, 90, 0.4)?;
    let swatch_rgb = Color::rgb(25, 75, 150);
    let unquantized = 128.0_f64 / 255.0;
    assert_ne!(unquantized.to_bits(), 0.5_f64.to_bits());
    let legend = build_alpha_overlay_legend(
        base_line,
        point_rgb,
        outline_paint,
        base_fill,
        swatch_rgb,
        unquantized,
    )?;

    let frame = Canvas::grid(1, 1)?
        .panel(0, 0, legend)?
        .render_for_picking()?;
    let out = frame.output();
    let panel = PanelPath::from((0, 0));
    assert!(frame.elements().is_empty());
    assert!(out
        .text_metrics_in(&panel, TextTarget::guide_title(1))?
        .visible_bounds()
        .is_some());
    let tops = [0, 1, 2].map(|i| {
        out.text_metrics_in(&panel, TextTarget::guide_entry(1, i))
            .unwrap()
            .page_logical_bounds()
            .unwrap()
            .top()
    });
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]));

    let display = svg(out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let circles: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("circle"))
        .collect();
    assert_eq!(circles.len(), 3);
    let sym = |index, part, color, outline| GuideHit::Symbol {
        section: 1,
        index,
        part,
        color,
        outline,
    };
    let (cx0, cy0, r0) = circle_geometry(circles[0]);
    assert_eq!(
        guide_hits_at(&frame, &panel, (cx0, cy0))?,
        [sym(0, 2, base_fill, None), sym(0, 0, base_line, None)]
    );
    assert!(
        guide_hits_at(&frame, &panel, (cx0, cy0 - r0))?.contains(&sym(
            0,
            1,
            point_rgb.alpha(0.)?,
            Some(outline_paint)
        ))
    );
    for (index, alpha) in [(1, 0.5), (2, unquantized)] {
        let (cx, cy, _) = circle_geometry(circles[index]);
        assert_eq!(
            guide_hits_at(&frame, &panel, (cx, cy))?,
            [
                sym(index, 2, base_fill, None),
                sym(index, 1, point_rgb.alpha(alpha)?, Some(outline_paint)),
                sym(index, 0, base_line, None),
            ]
        );
    }

    let polygons: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("polygon"))
        .collect();
    assert_eq!(polygons.len(), 7);
    for (index, alpha) in [(0, 0.0), (1, 0.5), (2, 1.0)] {
        let (x, y) = polygon_corner(polygons[4 + index]);
        let hits = frame.hit_test((x + 1., y - 1.))?;
        if alpha == 0.0 {
            assert!(hits.is_empty());
        } else {
            assert_eq!(
                hits[0].guide(),
                Some(&GuideHit::Swatch {
                    section: 2,
                    index,
                    color: swatch_rgb.alpha(alpha)?,
                })
            );
        }
    }
    Ok(())
}

type FormatRecord = (
    Option<lichtung_plot::plots::PlotKind>,
    Option<(usize, usize)>,
    bool,
    bool,
    LayerSlot,
    lichtung_plot::formatting::NumericRole,
    lichtung_plot::formatting::NumericRangeOrigin,
    Option<(f64, f64)>,
    (f64, f64),
);

fn recording_alpha_format(
    seen: std::sync::Arc<std::sync::Mutex<Vec<FormatRecord>>>,
) -> lichtung_plot::NumericFormat {
    lichtung_plot::NumericFormat::default().set_function(move |ctx| {
        let domain = ctx.domain().unwrap();
        let mut guard = seen.lock().unwrap();
        let ordinal = guard.len();
        guard.push((
            ctx.owner().plot_kind(),
            ctx.owner().canvas_cell(),
            ctx.owner().facet_cell().is_some(),
            ctx.owner().is_shared(),
            ctx.owner().layer_slot(),
            ctx.role(),
            domain.origin(),
            domain.data_limits(),
            domain.scale_limits(),
        ));
        Ok(lichtung_plot::formatting::NumericLabels::new(
            (0..ctx.values().len())
                .map(|i| format!("a{ordinal}-{i}"))
                .collect(),
        )
        .explanation(format!("note-{ordinal}")))
    })
}

#[test]
fn alpha_group_formats_sections_with_explanation_and_matches_native_defaults() -> Result<()> {
    use lichtung_plot::{
        formatting::{
            NumericNotation, NumericPrecision, NumericRangeOrigin, NumericRole, NumericUnit,
            NumericUnitPlacement,
        },
        guides::Legend,
        scales::{AlphaMapping, AlphaValues},
        NumericFormat,
    };
    use std::sync::{Arc, Mutex};

    let seen = Arc::new(Mutex::new(Vec::new()));
    let custom = recording_alpha_format(seen.clone());
    let linear = AlphaMapping::Linear {
        domain: [0., 10.],
        range: [0.1, 0.9],
    };
    let log_expected = AlphaValues::log10(
        NumericValues::new("q", [1., 10000.]),
        (1., 10000.),
        (0., 1.),
    )?;
    let threshold_fmt =
        NumericFormat::new(NumericNotation::Decimal, NumericPrecision::Fractional(0))?
            .unit(Some(NumericUnit::new("ms", NumericUnitPlacement::Shared)))?;
    let legend = Legend::groups([
        LegendGroup::alpha(linear.clone(), LegendSymbol::line(None))?
            .examples([2., 8.])?
            .format(custom.clone()),
        LegendGroup::alpha(linear, LegendSymbol::point(None))?
            .examples([2., 8.])?
            .format(custom),
        LegendGroup::alpha(
            AlphaMapping::Threshold {
                boundaries: vec![10., 20.],
                alphas: vec![0.0, 0.5, 0.5],
            },
            LegendSymbol::fill(Color::rgb(20, 60, 100)),
        )?
        .format(threshold_fmt),
        LegendGroup::alpha(
            log_expected.get_mapping().clone(),
            LegendSymbol::point(Color::rgb(40, 40, 40)),
        )?,
    ])?;

    let out = Canvas::grid(1, 1)?.panel(0, 0, legend)?.render()?;
    let panel = PanelPath::from((0, 0));
    let recorded = seen.lock().unwrap();
    let expected = (
        None,
        Some((0, 0)),
        false,
        false,
        LayerSlot::Primary,
        NumericRole::LineAlphaLabels,
        NumericRangeOrigin::Explicit,
        None,
        (0., 10.),
    );
    assert_eq!(
        (recorded.len(), recorded[0], recorded[1].5),
        (2, expected, NumericRole::PointAlphaLabels)
    );

    for section in [0, 1, 2] {
        assert!(out
            .text_metrics_in(&panel, TextTarget::guide_explanation(section))?
            .visible_bounds()
            .is_some());
        assert!(out
            .text_metrics_in(&panel, TextTarget::guide_number(section, 0))
            .is_err());
    }
    assert!((0..5).all(|i| out
        .text_metrics_in(&panel, TextTarget::guide_entry(3, i))
        .unwrap()
        .visible_bounds()
        .is_some()));
    assert!(out
        .text_metrics_in(&panel, TextTarget::guide_entry(3, 5))
        .is_err());

    let display = svg(&out)?;
    for needle in [
        ">a0-0<",
        ">a1-0<",
        ">note-0<",
        ">note-1<",
        ">&lt; 10<",
        ">[10, 20)<",
        ">&gt;= 20<",
        ">ms<",
        ">2501<",
        ">10k<",
    ] {
        assert!(display.contains(needle), "missing {needle}");
    }
    assert_colliding_numeric_alpha_rejected()
}

fn assert_colliding_numeric_alpha_rejected() -> Result<()> {
    use lichtung_plot::{
        formatting::{NumericNotation, NumericPrecision},
        scales::AlphaMapping,
        NumericFormat,
    };
    let colliding = LegendGroup::alpha(
        AlphaMapping::Linear {
            domain: [0., 1.],
            range: [0.2, 0.8],
        },
        LegendSymbol::point(None),
    )?
    .examples([0.11, 0.12])?
    .format(NumericFormat::new(
        NumericNotation::Decimal,
        NumericPrecision::Fractional(1),
    )?);
    assert!(Canvas::grid(1, 1)?
        .panel(0, 0, colliding)?
        .render()
        .is_err());
    Ok(())
}

#[test]
fn alpha_group_categorical_honors_canvas_labels_collisions_policy_isolation_and_recipes(
) -> Result<()> {
    use lichtung_plot::{
        data::RawKey,
        formatting::Labels,
        guides::Legend,
        recipe::CanvasRecipeScope,
        scales::{AlphaEncoding, AlphaMapping, AlphaValues},
    };

    let sym = LegendSymbol::fill(Color::rgb(35, 70, 110));
    let categories = AlphaMapping::Categorical(vec![
        (RawKey::Integer(1_i64.into()), 0.0),
        (RawKey::from("1"), 0.5),
        (RawKey::from("a_b"), 0.5),
        (RawKey::from("a b"), 1.0),
    ]);
    let legend = Legend::groups([
        LegendGroup::alpha(categories, sym.clone())?,
        LegendGroup::alpha(
            AlphaMapping::Threshold {
                boundaries: vec![],
                alphas: vec![0.4],
            },
            sym,
        )?,
    ])?;

    // Collides under default Labels::humanized() (both integer 1/"1" and "a_b"/"a b").
    assert!(Canvas::grid(1, 1)?.panel(0, 0, &legend)?.render().is_err());

    // Disambiguates when Canvas::labels is attached after panel placement, and stays
    // independent of CanvasLegendPolicy::Shared and Hidden.
    let scatter = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 3.]),
    )
    .point_alpha(AlphaEncoding::observations(AlphaValues::linear(
        NumericValues::new("score", [0., 1.]),
        (0., 1.),
        (0.2, 0.9),
    )?))?;

    let shared_page = Canvas::grid(1, 2)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, &scatter)?
        .panel(0, 1, &legend)?
        .labels(Labels::raw().alias("1", "one"));
    let shared_out = shared_page.render()?;
    let panel = PanelPath::from((0, 1));
    for i in 0..4 {
        assert!(shared_out
            .text_metrics_in(&panel, TextTarget::guide_entry(0, i))?
            .visible_bounds()
            .is_some());
    }
    assert!(shared_out
        .text_metrics_in(&panel, TextTarget::guide_entry(1, 0))?
        .visible_bounds()
        .is_some());
    // Scientific alpha stays in Shared guide (root), independent authored panel stays at (0, 1).
    assert!(shared_out
        .text_metrics(TextTarget::guide_entry(0, 0))?
        .visible_bounds()
        .is_some());
    let display = svg(&shared_out)?;
    assert!(display.contains(">1</text>"));
    assert!(display.contains(">one</text>"));
    assert!(display.contains(">a_b</text>"));
    assert!(display.contains(">a b</text>"));
    assert!(display.contains(">all values</text>"));

    let hidden_out = shared_page
        .clone()
        .legend_policy(CanvasLegendPolicy::Hidden)
        .render()?;
    assert!(hidden_out
        .text_metrics_in(&panel, TextTarget::guide_entry(0, 0))?
        .visible_bounds()
        .is_some());
    assert!(hidden_out
        .text_metrics(TextTarget::guide_entry(0, 0))
        .is_err());

    for scope in [
        CanvasRecipeScope::Full,
        CanvasRecipeScope::Style,
        CanvasRecipeScope::Layout,
    ] {
        assert!(shared_page
            .get_recipe_with_scope(scope)
            .unwrap_err()
            .to_string()
            .contains("LegendGroup"));
    }
    Ok(())
}
