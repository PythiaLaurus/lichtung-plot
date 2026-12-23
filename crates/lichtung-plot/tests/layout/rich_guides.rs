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
    let rotated = heat
        .clone()
        .size(600, 480)
        .color_label(Text::new("Measurement time (ms)").layout(vertical.clone()))
        .render()?;
    let bounds = rotated
        .text_metrics(TextTarget::guide_title(0))?
        .page_logical_bounds()
        .unwrap();
    assert!(bounds.height() > bounds.width());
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

    // Automatic titles retain meaningful names and units; authored strings
    // remain compatible, while hidden empty Text omits the title and its row.
    let auto = Plot::heatmap(
        CategoryValues::new("a", ["A", "B"])?,
        CategoryValues::new("b", ["C", "C"])?,
        NumericValues::nullable("Dose", [Some(1.), Some(2.)]).unit("Gy")?,
    )
    .continuous_color_scale(ContinuousColorScale::sequential(None, None)?.tick_count(2)?)
    .size(640, 420);
    let auto_out = auto.clone().render()?;
    assert!(svg(&auto_out)?.contains(">Dose (Gy)</text>"));
    let custom_out = auto.clone().color_label("Custom title").render()?;
    assert!(svg(&custom_out)?.contains(">Custom title</text>"));
    let hidden_layout = TextLayout::default().visibility(TextVisibility::hidden());
    let omitted = auto
        .clone()
        .color_label(Text::new("").layout(hidden_layout.clone()))
        .render()?;
    let hidden_title = omitted.text_metrics(TextTarget::guide_title(0))?;
    assert!(hidden_title.is_hidden() && hidden_title.visible_bounds().is_none());
    let blank = auto.color_label("").render()?;
    let blank_title = blank.text_metrics(TextTarget::guide_title(0))?;
    assert!(!blank_title.is_hidden() && blank_title.line_count() == 1);
    // The low tick stays anchored at the bottom as the matrix grows upward.
    let span = |out: &Output| -> Result<f64> {
        let position = |i| -> Result<f64> {
            Ok(out
                .text_metrics(TextTarget::guide_number(0, i))?
                .page_logical_bounds()
                .unwrap()
                .top())
        };
        Ok(position(0)? - position(1)?)
    };
    assert!(span(&omitted)? > span(&blank)?);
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

fn check_channel_spacing() -> Result<()> {
    use lichtung_plot::{
        layout::RelativeSpacing,
        scales::{ColorChannel, SizeScale},
        theme::ReadingContext,
        Theme,
    };
    let plot = scatter()
        .point_size(channel(), SizeScale::area(2., 5.)?)
        .point_color(ColorChannel::numeric(NumericValues::new(
            "Power",
            [1., 2., 3., 4.],
        )))
        .size(1800, 1400);
    let mut paper_margin = None;
    for context in [
        ReadingContext::Paper,
        ReadingContext::Screen,
        ReadingContext::Presentation,
        ReadingContext::Poster,
    ] {
        let theme = Theme::publication().for_reading(context)?;
        let em = theme
            .typography()
            .get_guides()
            .get_legend_label()
            .get_font_size();
        let positions = |theme: Theme| -> Result<_> {
            let out = plot.clone().theme(theme).render()?;
            let title = |channel| -> Result<_> {
                let scale = ScaleRef::at(PanelPath::root(), LayerSlot::Primary, channel);
                Ok(out
                    .text_metrics(TextTarget::scale_title(scale))?
                    .page_logical_bounds()
                    .unwrap())
            };
            let body = out
                .layout_report()?
                .rect(&lichtung_plot::layout::RectRef::plot_area(PanelPath::root()))?;
            let right = body.left() + body.width();
            let size = title(ScaleChannel::PointSize)?;
            let color = title(ScaleChannel::PointColor)?;
            assert!(size.left() > right && color.left() > right);
            Ok((size, color, 1800. - right))
        };
        let (a, b, margin) = positions(theme.clone())?;
        if context == ReadingContext::Paper {
            paper_margin = Some(margin);
        } else {
            assert!(margin > paper_margin.unwrap());
        }
        let spacing = theme
            .legend()
            .get_spacing()
            .clone()
            .section_gap(RelativeSpacing::new(0.)?)?;
        let zero = theme
            .customize()
            .legend(theme.legend().clone().spacing(spacing)?)
            .build()?;
        let (c, d, _) = positions(zero)?;
        assert!(((a.top() - b.top()).abs() - (c.top() - d.top()).abs() - 1.5 * em).abs() < 0.003);
    }
    Ok(())
}

fn check_generated_color_headings() -> Result<()> {
    use lichtung_plot::{
        guides::GuideTextRole,
        scales::{ColorChannel, ColorCombination, ComponentColorScale},
        text::TextAlignment,
    };
    let color = ScaleRef::at(
        PanelPath::root(),
        LayerSlot::Primary,
        ScaleChannel::PointColor,
    );
    // Each component has its own heading above or below the shared key,
    // or above its individual ramp when more than two scales are combined.
    for count in [1, 2, 3] {
        let (channel, targets) = if count == 1 {
            (
                ColorChannel::categorical(CategoryValues::new(
                    "K",
                    ["West", "West", "East", "West"],
                )?),
                vec![color.clone()],
            )
        } else {
            let scale = ComponentColorScale::combine(
                vec![ContinuousColorScale::sequential(None, None)?; count],
                ColorCombination::SrgbAdd,
            )?;
            let values = ["X", "Y", "Z"]
                .into_iter()
                .take(count)
                .map(|name| NumericValues::new(name, [1., 3., 2., 4.]));
            (
                ColorChannel::components(values, scale)?,
                (0..count).map(|i| color.clone().component(i)).collect(),
            )
        };
        let plot = scatter().point_color(channel).size(1000, 750);
        let render = |layout| {
            plot.clone()
                .guide_text_layout(GuideTextRole::Title, layout)
                .render()
        };
        let aligned = |value| render(TextLayout::default().alignment(value));
        let left = aligned(TextAlignment::Start)?;
        let right = aligned(TextAlignment::End)?;
        let default = plot.render()?;
        let hidden = render(TextLayout::default().visibility(TextVisibility::hidden()))?;
        for target in targets {
            let title = TextTarget::scale_title(target);
            let x = |out: &Output| -> Result<_> {
                let b = out.text_metrics(title.clone())?.visible_bounds().unwrap();
                Ok(b.left() + b.width() / 2.)
            };
            let (start, middle, end) = (x(&left)?, x(&default)?, x(&right)?);
            assert!(start < middle && middle < end);
            assert!((f64::midpoint(start, end) - middle).abs() < 0.003);
            assert!(hidden.text_metrics(title)?.visible_bounds().is_none());
        }
    }
    let scale = ComponentColorScale::combine(
        vec![ContinuousColorScale::sequential(None, None)?; 2],
        ColorCombination::SrgbAdd,
    )?;
    let values = vec![
        NumericValues::new("Temperature", [1., 3., 2., 4.]).unit("°C")?,
        NumericValues::new("Mass", [2., 1., 4., 3.]).unit("g")?,
    ];
    let plot = scatter()
        .point_color(ColorChannel::components(values, scale)?)
        .size(1000, 750);
    let auto = plot.clone().render()?;
    let display = svg(&auto)?;
    assert!(
        display.contains(">Temperature (°C)</text>") && display.contains(">Mass (g)</text>"),
        "{display}"
    );
    let custom = plot.clone().color_label("Configured").render()?;
    assert_eq!(svg(&custom)?.matches(">Configured</text>").count(), 2);
    let hidden_layout = TextLayout::default().visibility(TextVisibility::hidden());
    let hidden = plot
        .color_label(Text::new("").layout(hidden_layout))
        .render()?;
    for index in 0..2 {
        let metrics =
            hidden.text_metrics(TextTarget::scale_title(color.clone().component(index)))?;
        assert!(metrics.is_hidden() && metrics.visible_bounds().is_none());
    }
    Ok(())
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
    // A literal automatic name must reserve its full width just like the
    // math title above, rather than being shifted back over the data.
    let literal = scatter()
        .point_size(
            NumericValues::new("Received power (dBm)", [1., 2., 3., 4.]),
            SizeScale::area(2., 5.)?,
        )
        .size(520, 360)
        .render()?;
    let data = literal
        .layout_report()?
        .rect(&lichtung_plot::layout::RectRef::plot_area(PanelPath::root()))?;
    let label = literal
        .text_metrics(title(PanelPath::root()))?
        .page_logical_bounds()
        .unwrap();
    assert!(label.left() > data.left() + data.width());
    assert!(label.left() + label.width() <= 520.0);
    // Reading distance changes the text extent independently of the
    // mapped radii. A small dot must still leave a full row for its number.
    let poster = points
        .clone()
        .theme(
            lichtung_plot::Theme::publication()
                .for_reading(lichtung_plot::theme::ReadingContext::Poster)?,
        )
        .size(1400, 900)
        .render()?;
    let scale = ScaleRef::at(
        PanelPath::root(),
        LayerSlot::Primary,
        ScaleChannel::PointSize,
    );
    let mut previous = poster
        .text_metrics(title(PanelPath::root()))?
        .page_logical_bounds()
        .unwrap();
    for index in 0..4 {
        let row = poster
            .text_metrics(TextTarget::scale_number(scale.clone(), index))?
            .page_logical_bounds()
            .unwrap();
        assert!(previous.top() + previous.height() < row.top());
        previous = row;
    }
    check_channel_spacing()?;
    // A subnormal bin cannot accommodate its labels on a finite page.
    // Fail the fit before any non-finite geometry reaches a backend.
    let impossible = scatter()
        .point_color(lichtung_plot::scales::ColorChannel::numeric(channel()))
        .continuous_color_scale(ContinuousColorScale::binned(
            [0., f64::from_bits(1), 4.],
            false,
            None,
        )?)
        .size(630, 400)
        .render();
    let Err(error) = impossible else {
        panic!("indistinguishable bins fit")
    };
    assert!(error.to_string().contains("LegendOrGuide"), "{error}");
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
    check_generated_color_headings()?;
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
    assert!(display.contains(">site</text>"));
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
    let no_title = || {
        scatter()
            .point_color(ColorChannel::numeric(channel()))
            .color_label(
                Text::new("").layout(TextLayout::default().visibility(TextVisibility::hidden())),
            )
    };
    let combined = no_title()
        .size(900, 600)
        .overlay(no_title())?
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
    assert!(title(LayerSlot::Primary)?.is_hidden());
    assert!(title(LayerSlot::Added(0)).is_err());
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

    let rebuilt = page.get_recipe()?.build()?.render()?;
    assert_eq!(svg(&rebuilt)?, display);
    let style = page.get_recipe_with_scope(CanvasRecipeScope::Style)?;
    assert_eq!(svg(&page.clone().apply_style(&style)?.render()?)?, display);
    let lichtung_plot::recipe::RecipeFigure::Canvas(layout) = page
        .get_recipe_with_scope(CanvasRecipeScope::Layout)?
        .build()?
    else {
        panic!("expected grid")
    };
    assert!(layout.slots().iter().all(|slot| !slot.is_filled()));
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
    let group = LegendGroup::entries([LegendEntry::new("overlay\nsecond line", key)])?;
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

    // Both strokes extend beyond the square swatch. The shared center stays
    // on the first line even when the label wraps.
    let label = frame
        .output()
        .text_metrics_in(&PanelPath::from((0, 0)), TextTarget::guide_entry(0, 0))?;
    assert_eq!(label.lines().len(), 2);
    let first = label.lines()[0].logical_bounds();
    let center = label.page_logical_bounds().unwrap().top() + first.top() + first.height() / 2.;
    assert!((coord("cy") - center).abs() < 0.002);
    for sign in [-1., 1.] {
        assert_eq!(
            parts(sign * 0.85 * label.font_size())?,
            [(3, wash), (0, wash)]
        );
        assert!(parts(sign * 1.2 * label.font_size())?.is_empty());
    }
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

    // section_gap is independent of title_gap and row_gap: increasing it by one
    // label em grows a two-section guide by exactly one em.
    let two = |spacing_gap: &str| -> Result<Canvas> {
        let base = lichtung_plot::Theme::publication();
        let current = base.legend().get_spacing().clone();
        let spacing = match spacing_gap {
            "default" => current,
            "wide" => current.section_gap(lichtung_plot::layout::RelativeSpacing::new(2.5)?)?,
            _ => unreachable!(),
        };
        let theme = base
            .customize()
            .legend(base.legend().clone().spacing(spacing)?)
            .build()?;
        let group = |label: &str| -> Result<LegendGroup> {
            LegendGroup::entries([LegendEntry::new(
                label,
                LegendSymbol::point(Color::rgb(20, 40, 60)),
            )])
        };
        Canvas::grid(1, 1)?.theme(theme).panel(
            0,
            0,
            Legend::groups([group("first")?, group("second")?])?,
        )
    };
    let default = two("default")?.render()?;
    let wide = two("wide")?.render()?;
    let em = lichtung_plot::Theme::publication()
        .typography()
        .get_guides()
        .get_legend_label()
        .get_font_size();
    assert!(
        (wide.height() - default.height() - em).abs() < 1e-9,
        "default {} wide {} em {em}",
        default.height(),
        wide.height()
    );
    Ok(())
}

#[test]
fn alpha_group_replaces_selected_part_once_and_formats_per_section() -> Result<()> {
    use lichtung_plot::formatting::{NumericLabels, NumericOperand, NumericRole};
    use lichtung_plot::{guides::Legend, layout::RelativeSpacing, scales::AlphaMapping};
    use lichtung_plot::{style::StyleOverride, theme::PointOutlineTheme, NumericFormat};
    use std::sync::{Arc, Mutex};

    let line = Color::rgba(20, 40, 80, 0.6)?;
    let rgb = Color::rgb(180, 30, 50);
    let edge = Color::rgba(15, 25, 35, 0.85)?;
    let outline = PointOutlineTheme::new(edge, RelativeSpacing::new(0.25)?)?;
    let combined = LegendSymbol::combine([
        LegendSymbol::line(line),
        LegendSymbol::point(rgb.alpha(0.5)?).point_outline(StyleOverride::Set(outline))?,
    ])?;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let fmt = NumericFormat::default().set_function(move |ctx| {
        let domain = ctx.domain().unwrap();
        let vals: Vec<_> = ctx
            .values()
            .iter()
            .filter_map(|v| match v.operand() {
                NumericOperand::Binary64(x) => Some(x),
                _ => None,
            })
            .collect();
        assert!(ctx.owner().plot_kind().is_none() && !ctx.owner().is_shared());
        assert_eq!(
            (
                ctx.owner().canvas_cell(),
                domain.data_limits(),
                domain.scale_limits()
            ),
            (Some((0, 0)), None, (0., 8.))
        );
        assert_eq!(vals, [2., 6.]);
        let mut g = log.lock().unwrap();
        let id = g.len();
        g.push(ctx.role());
        Ok(
            NumericLabels::new(vec![format!("s{id}-0"), format!("s{id}-1")])
                .explanation(format!("u{id}")),
        )
    });
    let linear = AlphaMapping::Linear {
        domain: [0., 8.],
        range: [0., 1.],
    };
    let legend = Legend::groups([
        LegendGroup::alpha(linear.clone(), combined)?
            .component(1)?
            .examples([2., 6.])?
            .format(fmt.clone()),
        LegendGroup::alpha(linear, LegendSymbol::line(line))?
            .examples([2., 6.])?
            .format(fmt),
    ])?;

    let frame = Canvas::grid(1, 1)?
        .panel(0, 0, legend)?
        .render_for_picking()?;
    assert_eq!(
        *seen.lock().unwrap(),
        [NumericRole::PointAlphaLabels, NumericRole::LineAlphaLabels]
    );
    let panel = PanelPath::from((0, 0));
    let out = frame.output();
    for section in [0, 1] {
        assert!(out
            .text_metrics_in(&panel, TextTarget::guide_explanation(section))?
            .visible_bounds()
            .is_some());
    }
    let display = svg(out)?;
    assert!(display.contains(">s0-0<") && display.contains(">s1-0<") && display.contains(">u1<"));

    let doc = roxmltree::Document::parse(&display).unwrap();
    let circle = doc
        .descendants()
        .find(|n| n.has_tag_name("circle"))
        .unwrap();
    let coord = |attr| circle.attribute(attr).unwrap().parse::<f64>().unwrap();
    let hits = frame.hit_test((coord("cx"), coord("cy")))?;
    let got: Vec<_> = hits.iter().map(|h| h.guide().unwrap()).collect();
    let sym = |part, color, outline| GuideHit::Symbol {
        section: 0,
        index: 0,
        part,
        color,
        outline,
    };
    assert_eq!(
        got,
        [&sym(1, rgb.alpha(0.25)?, Some(edge)), &sym(0, line, None)]
    );
    Ok(())
}

#[test]
fn alpha_group_rejects_invalid_declaration_and_defers_multipart_component() -> Result<()> {
    use lichtung_plot::{data::RawKey, guides::Legend, scales::AlphaMapping};

    let sym = LegendSymbol::point(Color::rgb(20, 40, 60));
    let full = |extra| AlphaMapping::Continuous {
        domain: [0., 1.],
        evaluated: [0., 0.125, 0.25, 0.5, 0.75, 1.]
            .into_iter()
            .enumerate()
            .map(|(i, x)| (x, if i == 1 { extra } else { x }))
            .collect(),
    };
    assert!(LegendGroup::alpha(full(1.5), sym.clone()).is_err());
    assert!(LegendGroup::alpha(full(0.2), sym.clone())?
        .examples([0., 0.3, 1.])
        .is_err());

    let combined = LegendSymbol::combine([LegendSymbol::line(None), sym.clone()])?;
    let pending = LegendGroup::alpha(full(0.2), combined)?;
    assert!(Legend::groups([pending.clone()]).is_err());
    assert!(Legend::groups([pending.component(1)?]).is_ok());

    let cat = AlphaMapping::Categorical(vec![(RawKey::from("low"), 0.2)]);
    assert!(Legend::groups([
        LegendGroup::alpha(cat, sym)?.format(lichtung_plot::NumericFormat::default())
    ])
    .is_err());
    Ok(())
}

#[test]
fn bare_symbol_skips_font_census_and_frame_while_keeping_transparent_extent() -> Result<()> {
    use lichtung_plot::layout::{Insets, Length, PaintRole, RectRef, RelativeSpacing};
    use lichtung_plot::style::StyleOverride;
    use lichtung_plot::{theme::LegendFrameTheme, Theme};

    let base = Theme::publication();
    let frame = LegendFrameTheme::new(Color::rgb(255, 255, 255), None, RelativeSpacing::new(0.5)?)?;
    let spacing = base
        .legend()
        .get_spacing()
        .clone()
        .padding(Insets::all(Length::px(20.)?))?
        .key_label_gap(RelativeSpacing::new(3.)?)?;
    let theme = base
        .customize()
        .font_stack(FontStack::new([FontFamily::named("Missing Symbol Font")?])?)?
        .legend(base.legend().clone().spacing(spacing)?.frame(Some(frame))?)
        .build()?;

    let symbol = LegendSymbol::point(Color::rgba(10, 20, 30, 0.)?)
        .radius(10)?
        .point_outline(StyleOverride::Disabled)?;
    let out = Canvas::grid(1, 1)?
        .theme(theme)
        .panel(0, 0, &symbol)?
        .render()?;
    let panel = PanelPath::from((0, 0));
    for target in [TextTarget::guide_title(0), TextTarget::guide_entry(0, 0)] {
        assert!(out.text_metrics_in(&panel, target).is_err());
    }
    let report = out.layout_report()?;
    let cell = report.rect(&RectRef::panel(panel))?;
    assert_eq!(
        (cell.width().to_bits(), cell.height().to_bits()),
        (20_f64.to_bits(), 20_f64.to_bits())
    );
    assert!(report
        .paint_order()
        .iter()
        .all(|b| b.role() != PaintRole::Legend));
    Ok(())
}

fn trapped_colorbar(
    font_name: &str,
    calls: &std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> Result<LegendGroup> {
    let seen = calls.clone();
    let fmt = lichtung_plot::NumericFormat::default().set_function(move |ctx| {
        seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(lichtung_plot::formatting::NumericLabels::new(vec![
            "x".into();
            ctx.values().len()
        ]))
    });
    let title = Text::runs(vec![TextRun::from("never").style(
        TextRunStyle::default().family(FontStack::new([FontFamily::named(font_name)?])?),
    )]);
    let scale = ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0., 10.)?))?;
    Ok(LegendGroup::colorbar(scale)?.title(title).format(fmt))
}

#[test]
fn legend_content_shared_order_keeps_child_groups_and_duplicates() -> Result<()> {
    use lichtung_plot::guides::LegendContent;
    let note = |label: &str| -> Result<LegendGroup> {
        LegendGroup::entries([LegendEntry::new(label, LegendSymbol::point(None))])
    };
    let child = |prefix: &str| -> Result<_> {
        Ok(scatter()
            .hue(CategoryValues::new("group", ["A", "A", "B", "B"])?)
            .legend_content(LegendContent::extend(
                [note(&format!("{prefix}-pre"))?],
                [note("note")?],
            )?))
    };
    let out = Canvas::grid(1, 2)?
        .size(1100, 520)
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_content(LegendContent::extend(
            [note("canvas-pre")?],
            [note("canvas-post")?],
        )?)
        .panel(0, 1, child("p1")?)?
        .panel(0, 0, child("p0")?)?
        .render()?;
    let display = svg(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let order: Vec<&str> = doc
        .descendants()
        .filter(|node| node.has_tag_name("text"))
        .filter_map(|node| node.text())
        .filter(|text| {
            matches!(
                *text,
                "canvas-pre" | "p0-pre" | "p1-pre" | "A" | "B" | "note" | "canvas-post"
            )
        })
        .collect();
    assert_eq!(
        order,
        [
            "canvas-pre",
            "p0-pre",
            "p1-pre",
            "A",
            "B",
            "note",
            "note",
            "canvas-post"
        ]
    );
    Ok(())
}

#[test]
fn legend_content_shared_replace_suppresses_children_and_auto() -> Result<()> {
    use lichtung_plot::guides::LegendContent;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let trap = trapped_colorbar("Missing Replaced Child Font", &calls)?;
    let child = || -> Result<_> {
        Ok(scatter()
            .hue(CategoryValues::new("group", ["A", "A", "B", "B"])?)
            .legend_content(LegendContent::append(trap.clone())?))
    };
    let replacement = LegendGroup::entries([LegendEntry::new(
        "replacement",
        LegendSymbol::fill(Color::rgb(9, 8, 7)),
    )])?;
    let out = Canvas::grid(1, 2)?
        .size(1000, 440)
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_content(LegendContent::replace([replacement.clone()])?)
        .panel(0, 0, child()?)?
        .panel(0, 1, child()?)?
        .render()?;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let display = svg(&out)?;
    assert_eq!(display.matches(">replacement</text>").count(), 1);
    assert!(out.text_metrics(TextTarget::guide_entry(1, 0)).is_err());
    let child_replace = scatter().legend_content(LegendContent::replace([replacement])?);
    assert!(Canvas::grid(1, 1)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, child_replace)?
        .preflight()
        .is_err());
    Ok(())
}

#[test]
fn legend_content_hidden_skips_formatters_and_font_census() -> Result<()> {
    use lichtung_plot::guides::{LegendContent, LegendPolicy};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let trap = trapped_colorbar("Missing Hidden Font", &calls)?;
    let out = scatter()
        .legend(LegendPolicy::Hidden)
        .legend_content(LegendContent::append(trap)?)
        .render()?;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(out.text_metrics(TextTarget::guide_title(0)).is_err());
    Ok(())
}

#[test]
fn image_key_clips_and_picks_only_visible_parts() -> Result<()> {
    use lichtung_plot::composition::{ImageAsset, ObjectFit, ObjectPosition};
    let asset = ImageAsset::from_svg_bytes(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect x="0" width="20" height="20" fill="#102030"/><rect x="20" width="20" height="20" fill="#afafaf" fill-opacity="0"/></svg>"##,
    )?;
    let key = LegendSymbol::image(asset)
        .fit(ObjectFit::None)?
        .position(ObjectPosition::top_left())?
        .key_size((32., 12.))?;
    let symbol = LegendSymbol::combine([LegendSymbol::fill(Color::rgba(1, 2, 3, 0.)?), key])?;
    let frame = Canvas::grid(1, 1)?
        .panel(0, 0, symbol)?
        .render_for_picking()?;
    let display = svg(frame.output())?;
    assert!(display.contains("data:image/svg+xml"));
    let doc = roxmltree::Document::parse(&display).unwrap();
    let fixed = doc
        .descendants()
        .find(|n| n.has_tag_name("svg") && n.attribute("x").is_some())
        .unwrap();
    let coord = |node: roxmltree::Node<'_, '_>, name: &str| {
        node.attribute(name).unwrap().parse::<f64>().unwrap()
    };
    let (x, y) = (coord(fixed, "x"), coord(fixed, "y"));
    assert_eq!((coord(fixed, "width"), coord(fixed, "height")), (32., 12.));
    let hit = frame.hit_test((x + 4., y + 6.))?;
    assert_eq!(
        hit.iter()
            .map(lichtung_plot::elements::Hit::guide)
            .collect::<Vec<_>>(),
        [Some(&GuideHit::Image {
            section: 0,
            index: 0,
            part: 1
        })]
    );
    assert!(frame.hit_test((x + 24., y + 6.))?.is_empty());
    assert!(frame.hit_test((x + 36., y + 6.))?.is_empty());
    Ok(())
}

#[test]
fn image_key_reserves_explicit_and_intrinsic_dimensions() -> Result<()> {
    use lichtung_plot::composition::ImageAsset;
    use lichtung_plot::guides::KeySize;
    use lichtung_plot::layout::RectRef;
    let asset = ImageAsset::from_svg_bytes(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="24"><rect width="48" height="24" fill="#123456"/></svg>"##,
    )?;
    let panel = |symbol: LegendSymbol| -> Result<(f64, f64)> {
        let out = Canvas::grid(1, 1)?.panel(0, 0, symbol)?.render()?;
        let rect = out
            .layout_report()?
            .rect(&RectRef::panel(PanelPath::from((0, 0))))?;
        Ok((rect.width(), rect.height()))
    };
    let native = panel(LegendSymbol::image(&asset))?;
    let intrinsic = panel(LegendSymbol::image(&asset).key_size(KeySize::Intrinsic)?)?;
    let explicit = panel(LegendSymbol::image(&asset).key_size(KeySize::explicit(30., 24.)?)?)?;
    assert!(native.0 < intrinsic.0 && native.1 < intrinsic.1);
    assert_eq!(intrinsic, (48., 24.));
    assert_eq!(explicit, (30., 24.));
    let ratio_only = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 24"/>"#,
    )?;
    assert!(LegendSymbol::image(ratio_only)
        .key_size(KeySize::Intrinsic)
        .is_err());
    Ok(())
}

#[test]
fn build_symbol_runs_once_before_measurement_and_freezes() -> Result<()> {
    use lichtung_plot::style::Paint;
    use lichtung_plot::Element;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let symbol = LegendSymbol::build(move || {
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(Element::rect(-4., -3., 8., 6.)?.fill(Paint::solid(Color::rgb(20, 40, 60))))
    })
    .key_size((24., 16.))?;
    let clone = symbol.clone();
    assert!(symbol == clone && calls.load(Ordering::SeqCst) == 0);
    let group =
        LegendGroup::entries([LegendEntry::new("a", symbol), LegendEntry::new("b", clone)])?;
    let frame = Canvas::grid(1, 1)?
        .panel(0, 0, group)?
        .render_for_picking()?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let out = frame.output();
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let png = out.encode(Format::png())?;
    assert!(!svg.is_empty() && !png.is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn build_symbol_clips_visible_ink_and_passes_through_transparency() -> Result<()> {
    use lichtung_plot::layout::RectRef;
    use lichtung_plot::style::Paint;
    use lichtung_plot::Element;
    let opaque = Element::rect(-10., -5., 10., 10.)?.fill(Paint::solid(Color::rgb(32, 96, 160)));
    let clear = Element::rect(0., -5., 10., 10.)?.fill(Paint::solid(Color::rgba(0, 0, 0, 0.)?));
    let element = Element::group([opaque, clear])
        .viewport(lichtung_plot::layout::Rect::new(-10., -5., 20., 10.)?);
    let key = LegendSymbol::build(move || Ok(element.clone())).key_size((40., 20.))?;
    let symbol = LegendSymbol::combine([LegendSymbol::fill(Color::rgb(200, 40, 20)), key])?;
    let frame = Canvas::grid(1, 1)?
        .panel(0, 0, symbol)?
        .render_for_picking()?;
    let report = frame.output().layout_report()?;
    let panel = report.rect(&RectRef::panel(PanelPath::from((0, 0))))?;
    assert_eq!((panel.width(), panel.height()), (40., 20.));
    let (left, top) = (panel.left(), panel.top());
    let front = frame.hit_test((left + 10., top + 10.))?;
    assert!(front.iter().any(|hit| matches!(
        hit.guide(),
        Some(GuideHit::Custom {
            section: 0,
            index: 0,
            part: 1
        })
    )));
    let through = frame.hit_test((left + 22., top + 10.))?;
    assert!(through.iter().any(|hit| matches!(
        hit.guide(),
        Some(GuideHit::Symbol {
            section: 0,
            index: 0,
            part: 0,
            ..
        })
    )));
    Ok(())
}

#[test]
fn build_symbol_frames_nonuniform_screen_stroke_and_picking() -> Result<()> {
    use lichtung_plot::composition::ObjectFit;
    use lichtung_plot::layout::{Rect, RectRef};
    use lichtung_plot::output::PixelOptions;
    use lichtung_plot::style::{LineCap, Stroke};
    use lichtung_plot::Element;
    let element = Element::group([Element::segment(-10., 0., 10., 0.)?
        .stroke(Stroke::new(Color::rgb(255, 0, 0), 2.)?.cap(LineCap::Butt))])
    .viewport(Rect::new(-10., -10., 20., 20.)?);
    let key = LegendSymbol::build(move || Ok(element.clone()))
        .key_size((60., 20.))?
        .fit(ObjectFit::Fill)?;
    let frame = Canvas::grid(1, 1)?.panel(0, 0, key)?.render_for_picking()?;
    let panel = frame
        .output()
        .layout_report()?
        .rect(&RectRef::panel(PanelPath::from((0, 0))))?;
    let pixels = frame
        .output()
        .pixels_with_options(PixelOptions::default().transparent(true))?;
    assert_eq!(
        pixels
            .as_bytes()
            .chunks_exact(4)
            .filter(|p| p[3] > 0)
            .count(),
        120
    );
    let (left, top) = (panel.left(), panel.top());
    assert!(frame.hit_test((left + 30., top + 10.))?.iter().any(|hit| {
        matches!(
            hit.guide(),
            Some(GuideHit::Custom {
                section: 0,
                index: 0,
                part: 0
            })
        )
    }));
    assert!(frame.hit_test((left + 30., top + 12.2))?.is_empty());
    Ok(())
}

#[test]
fn publish_mixed_heatmap_and_beeswarm_from_a_saved_theme() -> Result<()> {
    use lichtung_plot::{recipe::Recipe, Theme};
    let dir = tempfile::tempdir()?;
    let area = Plot::heatmap(
        CategoryValues::new("x", ["a", "b"])?,
        CategoryValues::new("y", ["r", "r"])?,
        NumericValues::new("signal", [0., 1.]),
    );
    let points = Plot::beeswarm_colored(
        CategoryValues::new("group", ["a", "a", "b", "b"])?,
        NumericValues::new("y", [0., 1., 0., 1.]),
        NumericValues::new("signal", [0., 1., 0., 1.]),
    );
    let base = Theme::publication();
    let marks = base.marks();
    let point_roles = marks.get_points();
    let primary = point_roles.get_primary();
    let authored_alpha = primary.get_fill_alpha();
    let authored_points = point_roles
        .clone()
        .primary(primary.clone().fill_alpha(authored_alpha)?)?;
    let explicit = base
        .clone()
        .customize()
        .marks(marks.clone().points(authored_points)?)
        .color_scales(
            base.color_scales()
                .clone()
                .sequential(base.color_scales().get_sequential().clone())?,
        )
        .build()?;
    let authored_outline_points = point_roles
        .clone()
        .primary(primary.clone().outline(primary.get_outline().cloned())?)?;
    let authored_outline = base
        .clone()
        .customize()
        .marks(marks.clone().points(authored_outline_points)?)
        .build()?;
    for (name, theme, low, high, alpha, expected_stroke) in [
        ("inherited", &base, "#1D9DAF", "#2A3268", 1.0, None),
        (
            "explicit",
            &explicit,
            "#F7FBFF",
            "#08306B",
            authored_alpha,
            None,
        ),
        (
            "authored_outline",
            &authored_outline,
            "#1D9DAF",
            "#2A3268",
            1.0,
            Some("#FFFFFF"),
        ),
    ] {
        let path = dir.path().join(format!("{name}.toml"));
        theme.recipe(&path)?;
        let restored = Recipe::read(path)?.theme()?;
        let chart = Canvas::grid(1, 2)?
            .size(1100, 520)
            .legend_policy(CanvasLegendPolicy::Shared)
            .panel(0, 0, area.clone().theme(restored.clone()))?
            .panel(0, 1, points.clone().theme(restored))?;
        let path = dir.path().join(format!("{name}.svg"));
        let out = chart.svg_preserve_text(&path)?;
        out.png_preview(dir.path().join(format!("{name}.png")))?;
        let data = std::fs::read_to_string(path)?;
        let doc = roxmltree::Document::parse(&data).unwrap();
        assert_eq!(
            doc.descendants()
                .filter(|n| n.has_tag_name("linearGradient"))
                .count(),
            1
        );
        for color in [low, high] {
            for (tag, attr) in [
                ("polygon", "fill"),
                ("circle", "fill"),
                ("stop", "stop-color"),
            ] {
                let node = doc
                    .descendants()
                    .find(|n| n.has_tag_name(tag) && n.attribute(attr) == Some(color))
                    .unwrap_or_else(|| panic!("{name}: {tag} {color}"));
                if tag == "circle" {
                    let fill_alpha = node
                        .attribute("fill-opacity")
                        .unwrap_or("1")
                        .parse::<f64>()
                        .unwrap();
                    assert_eq!(fill_alpha.to_bits(), alpha.to_bits(), "{name}: {color}");
                    assert_eq!(node.attribute("stroke"), expected_stroke, "{name}: {color}");
                }
            }
        }
    }
    Ok(())
}
