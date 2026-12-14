use lichtung_plot::{
    elements::{LayerKey, LayerSlot, PointLayer},
    guides::{CanvasLegendPolicy, LegendComposition, LegendEntry, LegendGroup, LegendSymbol},
    kind,
    layout::PanelPath,
    output::Format,
    scales::{ScaleChannel, ScaleRef},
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

#[test]
fn authored_keys_keep_ordinal_paint_and_text_at_their_own_anchor() -> Result<()> {
    use lichtung_plot::{
        layout::{InkExtent, PaintRole, RectRef},
        recipe::CanvasRecipeScope,
    };
    let blue = LegendSymbol::fill(Color::rgba(16, 32, 48, 0.375)?);
    let keys = LegendGroup::entries([
        LegendEntry::new("same", blue),
        LegendEntry::new("same", LegendSymbol::fill(Color::rgb(171, 205, 239))),
        LegendEntry::new(fraction("ratio"), blue),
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
    let tops = [0, 1, 2].map(|i| entry(i).unwrap().page_logical_bounds().unwrap().top());
    assert!(tops[0] < tops[1] && tops[1] < tops[2]);
    let display = svg(out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let paints: Vec<_> = doc
        .descendants()
        .filter_map(|node| {
            let fill = node.attribute("fill")?;
            matches!(fill, "#102030" | "#ABCDEF").then_some((fill, node.attribute("fill-opacity")))
        })
        .collect();
    assert_eq!(
        paints,
        [
            ("#102030", Some("0.375")),
            ("#ABCDEF", None),
            ("#102030", Some("0.375"))
        ]
    );
    assert_eq!(display.matches(">same</text>").count(), 2);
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
fn independent_colorbars_freeze_one_numeric_set_per_anchor_in_scale_space() -> Result<()> {
    use lichtung_plot::{
        coordinates::Orientation,
        formatting::{
            NumericIdentity, NumericOperand, NumericPurpose, NumericRangeOrigin, NumericRole,
        },
        scales::{ColorDomain, ContinuousColorScale},
        NumericFormat,
    };
    use std::sync::{Arc, Mutex};

    let calls = Arc::new(Mutex::new(Vec::new()));
    let observed = calls.clone();
    let format = NumericFormat::default().set_function(move |ctx| {
        assert_eq!(ctx.role(), NumericRole::ContinuousColor);
        assert_eq!(ctx.purpose(), NumericPurpose::ActualSet);
        assert!(!ctx.owner().is_shared() && ctx.owner().plot_kind().is_none());
        let domain = ctx.domain().unwrap();
        assert_eq!(domain.origin(), NumericRangeOrigin::Explicit);
        assert_eq!(domain.data_limits(), None);
        assert_eq!(domain.scale_limits(), (-2., 6.));
        assert_eq!(ctx.values().len(), 3);
        for (i, n) in [-2.0_f64, 0., 6.].into_iter().enumerate() {
            let value = &ctx.values()[i];
            assert!(matches!(value.identity(), NumericIdentity::GuideTick { source_index } if source_index == i));
            assert!(matches!(value.operand(), NumericOperand::Binary64(x) if x.to_bits() == n.to_bits()));
        }
        observed
            .lock()
            .unwrap()
            .push(ctx.owner().canvas_cell().unwrap());
        Ok(ctx.format_builtin()?.explanation(fraction("unit")))
    });
    let auto = ContinuousColorScale::diverging(0., None, None)?;
    assert!(LegendGroup::colorbar(auto.clone()).is_err());
    let vertical =
        LegendGroup::colorbar(auto.domain(Some(ColorDomain::exact(-2., 6.)?))?)?.format(format);
    let horizontal = vertical
        .clone()
        .title(Text::math(r"\Delta T"))
        .orientation(Orientation::Horizontal);
    let out = Canvas::grid(1, 2)?
        .legend_policy(CanvasLegendPolicy::Hidden)
        .panel(0, 0, &vertical)?
        .panel(0, 1, horizontal)?
        .name_panel(0, 1, "bar")?
        .render()?;
    for (path, horizontal) in [
        (PanelPath::from((0, 0)), false),
        (PanelPath::from("bar"), true),
    ] {
        let metrics = |target| out.text_metrics_in(&path, target);
        assert_eq!(metrics(TextTarget::guide_title(0)).is_ok(), horizontal);
        assert!(metrics(TextTarget::guide_explanation(0))?
            .visible_bounds()
            .is_some());
        let [low, center, high] = [0, 1, 2].map(|i| {
            let tick = metrics(TextTarget::guide_number(0, i)).unwrap();
            if horizontal {
                let ink = tick.page_ink_bounds().unwrap();
                ink.left() + ink.width() / 2.
            } else {
                let line = tick.page_logical_bounds().unwrap();
                -(line.top() + line.height() / 2.)
            }
        });
        assert!(high > low && ((center - low) / (high - low) - 0.25).abs() < 0.001);
    }
    assert_eq!(svg(&out)?.matches("aria-label=\"unit\"").count(), 2);
    assert_eq!(*calls.lock().unwrap(), [(0, 0), (0, 1)]);
    Ok(())
}

#[test]
fn binned_and_constant_colorbars_keep_their_own_ticks_beside_shared_heat() -> Result<()> {
    use lichtung_plot::{
        coordinates::Orientation,
        scales::{ColorDomain, ContinuousColorScale},
    };
    let bins = LegendGroup::colorbar(ContinuousColorScale::binned(
        [-f64::MAX, 0., f64::MAX],
        false,
        None,
    )?)?
    .orientation(Orientation::Horizontal);
    let constant = LegendGroup::colorbar(ContinuousColorScale::sequential(
        None,
        Some(ColorDomain::exact(23., 23.)?),
    )?)?;
    let heat = Plot::heatmap(
        CategoryValues::new("x", ["A", "B"])?,
        CategoryValues::new("y", ["run", "run"])?,
        NumericValues::new("temperature", [20., 30.]),
    );
    let out = Canvas::grid(2, 2)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, heat)?
        .panel(0, 1, constant)?
        .panel_span(1, 0, 1, 2, bins)?
        .render()?;
    for (path, count) in [
        (PanelPath::root(), 2),
        (PanelPath::from((0, 1)), 1),
        (PanelPath::from((1, 0)), 3),
    ] {
        let number = |i| out.text_metrics_in(&path, TextTarget::guide_number(0, i));
        assert!(number(count - 1)?.visible_bounds().is_some());
        assert!(number(count).is_err());
    }
    let display = svg(&out)?;
    assert_eq!(display.matches("<linearGradient ").count(), 2);
    assert!(display.contains(">20</text>") && display.contains(">30</text>"));
    Ok(())
}

#[test]
fn control_point_colorbars_project_only_the_reached_gradient_interval() -> Result<()> {
    use lichtung_plot::{
        coordinates::Orientation,
        scales::{ColorDomain, ColorStop, ContinuousColorScale, DivergingGradient, Normalization},
        style::OpaqueColor,
    };
    let ramp = DivergingGradient::new([
        ColorStop::new(0., OpaqueColor::rgb(0, 0, 0))?,
        ColorStop::new(0.5, OpaqueColor::rgb(255, 255, 255))?,
        ColorStop::new(1., OpaqueColor::rgb(0, 0, 255))?,
    ])?;
    for limit in [f64::MAX, f64::from_bits(1)] {
        let norm = Normalization::control_points([(-limit, 0.), (limit, 1.)])?;
        assert_eq!(norm.forward_scalar(0.)?.to_bits(), 0.5_f64.to_bits());
        assert_eq!(norm.inverse((-limit, limit), 0.5)?.to_bits(), 0);
        let scale = ContinuousColorScale::diverging(
            0.,
            Some(ramp.clone()),
            Some(ColorDomain::exact(-limit, limit)?),
        )?
        .normalization(norm)?;
        assert_eq!(scale.map_value(Some(0.))?, Color::rgb(255, 255, 255));
    }

    let domain = ColorDomain::exact(-4., 4.)?;
    let norm = Normalization::control_points([(-4., 0.25), (0., 0.375), (4., 0.75)])?;
    for center in [-4., 0., 4.] {
        let scale =
            ContinuousColorScale::diverging(center, Some(ramp.clone()), Some(domain.clone()))?
                .normalization(norm.clone())?;
        let [lo, hi] = [-4., 4.].map(|v| {
            let c = scale.map_value(Some(v)).unwrap();
            format!("#{:02X}{:02X}{:02X}", c.red(), c.green(), c.blue())
        });
        let bar = LegendGroup::colorbar(scale)?.orientation(Orientation::Horizontal);
        let out = Canvas::grid(1, 1)?.panel(0, 0, bar)?.render()?;
        let display = svg(&out)?;
        let doc = roxmltree::Document::parse(&display).unwrap();
        let stops: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("stop"))
            .collect();
        assert_eq!(stops[0].attribute("stop-color"), Some(lo.as_str()));
        assert_eq!(
            stops.last().unwrap().attribute("stop-color"),
            Some(hi.as_str())
        );
        if center == 0. {
            assert!(stops
                .iter()
                .any(|n| n.attribute("offset") == Some("0.250000")
                    && n.attribute("stop-color") == Some("#FFFFFF")));
            let [a, b, c] = [0, 1, 2].map(|i| {
                let ink = out
                    .text_metrics_in(&PanelPath::from((0, 0)), TextTarget::guide_number(0, i))
                    .unwrap()
                    .page_ink_bounds()
                    .unwrap();
                ink.left() + ink.width() / 2.
            });
            assert!((b - a - (c - a) * 0.25).abs() < 0.01);
        }
    }
    Ok(())
}

#[test]
fn colorbar_alpha_follows_scale_samples_not_display_offsets() -> Result<()> {
    use lichtung_plot::scales::{ColorDomain, ContinuousColorScale as Scale, Normalization};
    let render = |scale: Scale| -> Result<String> {
        let bar = LegendGroup::colorbar(scale.alpha_range(Some((0.125, 0.875)))?)?;
        svg(&Canvas::grid(1, 1)?.panel(0, 0, bar)?.render()?)
    };
    let sequential = |hi| Scale::sequential(None, Some(ColorDomain::exact(0., hi)?));
    let cropped =
        sequential(4.)?.normalization(Normalization::control_points([(0., 0.25), (4., 0.75)])?)?;
    for (scale, first, last) in [
        (cropped, "0.3125", "0.6875"),
        (sequential(0.)?, "0.5", "0.5"),
    ] {
        let display = render(scale)?;
        let doc = roxmltree::Document::parse(&display).unwrap();
        let stops: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("stop"))
            .collect();
        assert_eq!(stops[0].attribute("stop-opacity"), Some(first));
        assert_eq!(stops.last().unwrap().attribute("stop-opacity"), Some(last));
    }
    for (scale, expected) in [
        (Scale::binned([0., 1.], true, None)?, vec!["0.5"]),
        (
            Scale::binned([0., 1., 3., 10.], false, None)?,
            vec!["0.125", "0.5", "0.875"],
        ),
    ] {
        let display = render(scale)?;
        let doc = roxmltree::Document::parse(&display).unwrap();
        let paints: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("polygon"))
            .filter_map(|n| n.attribute("fill-opacity"))
            .collect();
        assert_eq!(paints, expected);
    }
    Ok(())
}
