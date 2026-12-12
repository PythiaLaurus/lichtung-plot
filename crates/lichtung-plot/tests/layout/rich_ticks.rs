//! Exact positions and their native text are one axis declaration.
use lichtung_plot::{
    coordinates::{AxisOptions, AxisRef, AxisSide, AxisTick, AxisValue, TickGeneration, TimeTicks},
    data::{Date, DateValues, Duration, DurationUnit, DurationValues, TimeValues, Timestamp},
    elements::{Overlay, ViewTarget},
    kind,
    layout::{FacetSpec, PanelPath, RectRef},
    output::Format,
    plots::LabelEndpoints,
    recipe::{Bindings, Recipe, RecipeFigure},
    scales::RangeShare,
    text::{TextBounds, TextFit, TextLayout, TextRotation, TextVisibility, TextWrapping},
    Canvas, CategoryValues, Color, NumericFormat, NumericValues, Output, Plot, Result, Text,
    TextRun, TextTarget, Theme,
};

fn scatter() -> Plot<kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 1.]),
    )
    .x_limits(0., 3.)
    .y_limits(0., 3.)
}

fn svg(out: &Output) -> Result<String> {
    Ok(String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
}

fn ratio() -> Text {
    Text::math(r"\frac{1}{2}").alt_text("ratio")
}

fn check_ratio(svg: &str) {
    let doc = roxmltree::Document::parse(svg).unwrap();
    let group = doc
        .descendants()
        .find(|n| n.attribute("aria-label") == Some("ratio"))
        .unwrap();
    assert!(group.descendants().any(|n| n.has_tag_name("rect")));
    let tokens: String = group
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(tokens, "12");
}

#[test]
fn legacy_and_native_ticks_reach_the_frozen_scene_without_generation() -> Result<()> {
    let legacy = AxisTick {
        position: 1.,
        label: String::from("$x_2$"),
    };
    let layer = scatter()
        .x_ticks::<f64>(vec![legacy, AxisTick::new(2., "")])
        .y_ticks::<AxisValue>(vec![
            (AxisValue::Numeric(1.), ratio()),
            (AxisValue::Numeric(2.), Text::new(r"\frac{1}{2}")),
        ]);
    let bindings = Bindings::new()
        .bind("x", NumericValues::new("x", [1., 2.]))?
        .bind("y", NumericValues::new("y", [2., 1.]))?;
    let RecipeFigure::Scatter(layer) = layer.get_recipe()?.build_with(&bindings)? else {
        panic!("expected scatter")
    };
    let format =
        NumericFormat::default().set_function(|_| panic!("replaced numeric formatter or probe"));
    let locator = TickGeneration::function(|_| panic!("replaced locator"));
    let plot = layer
        .x_tick_format(format.clone())
        .y_tick_format(format)
        .x_tick_generation(locator.clone())
        .y_tick_generation(locator);
    assert!(plot
        .get_recipe()
        .unwrap_err()
        .to_string()
        .contains("callback"));
    let out = plot.render()?;
    let display = svg(&out)?;
    check_ratio(&display);
    assert!(display.contains(">$x_2$<") && display.contains(r">\frac{1}{2}<"));
    Ok(())
}

#[test]
fn layout_and_admission_follow_selected_occurrences() -> Result<()> {
    let style = Theme::publication()
        .typography()
        .get_axes()
        .get_tick_label()
        .clone()
        .font_size(30.)?
        .color(Color::rgb(17, 51, 85))?;
    let layout = TextLayout::default()
        .wrapping(TextWrapping::NoSoftWrap)
        .fit(TextFit::shrink_to(4.)?)
        .bounds(TextBounds::new(Some(60.), None, None)?)
        .rotation(TextRotation::degrees(35.)?);
    let text = Text::runs(vec![
        TextRun::from("MMMMMM"),
        TextRun::Subscript("2".into()),
    ])
    .style(style)
    .alt_text("fit");
    let hidden = TextLayout::default().visibility(TextVisibility::hidden());
    let plot = scatter()
        .x_ticks(vec![
            (0., Text::new("")),
            (1., text),
            (2., Text::new("\u{10ffff}")),
            (3., Text::new("")),
        ])
        .x_tick_text_layout(layout.visibility(TextVisibility::every(3, 0, LabelEndpoints::First)?))
        .y_ticks(vec![
            (1., Text::new("\u{10ffff}").layout(hidden)),
            (2., ratio()),
        ]);
    let out = plot.render()?;
    assert!(out
        .text_metrics(TextTarget::tick_label(AxisRef::X, 0))
        .is_err());
    assert!(out
        .text_metrics(TextTarget::tick_label(AxisRef::X, 2))?
        .is_hidden());
    assert!(out
        .text_metrics(TextTarget::tick_label(AxisRef::Y, 0))?
        .is_hidden());
    let display = svg(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let run = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("MMMMMM"))
        .unwrap();
    assert_eq!(run.attribute("fill"), Some("#113355"));
    assert!(run.attribute("font-size").unwrap().parse::<f64>().unwrap() < 30.);
    assert!(run
        .attribute("transform")
        .unwrap()
        .starts_with("rotate(35,"));
    Ok(())
}

#[test]
fn temporal_projection_retains_integer_differences_and_reversal() -> Result<()> {
    let t = 1_800_000_000_000_000_000_i128;
    let at = |delta| Timestamp::from_unix_ns(t + delta);
    let times = TimeValues::unix_ns("t", [Some(t), Some(t + 4)])?;
    let y = NumericValues::new("y", [1., 2.]);
    let plot = Plot::scatter(times.clone(), y.clone())
        .x_limits(at(0)?, at(4)?)
        .x_reversed(true)
        .x_ticks(vec![
            (at(0)?, Text::new("")),
            (at(1)?, Text::new("A").alt_text("one")),
            (at(2)?, Text::new("A").alt_text("two")),
            (at(4)?, ratio()),
        ])
        .size(800, 380);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("ticks.toml");
    plot.recipe(&path)?;
    let document = std::fs::read_to_string(&path)?
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let ticks = &document["plot"]["axes"]["x"]["ticks"];
    assert_eq!(ticks[0]["label"].as_str(), Some(""));
    assert_eq!(ticks.as_array().unwrap().len(), 4);
    let bindings = Bindings::new().bind("x", times)?.bind("y", y)?;
    let RecipeFigure::Scatter(plot) = Recipe::read(&path)?.build_with(&bindings)? else {
        panic!("expected scatter")
    };
    let out = plot
        .x_tick_generation(TimeTicks::function(|_| panic!("replaced time locator")))
        .render()?;
    let display = svg(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    check_ratio(&display);
    let [a, b] = ["one", "two"].map(|alt| {
        doc.descendants()
            .find(|n| n.attribute("aria-label") == Some(alt))
            .unwrap()
            .descendants()
            .find(|n| n.has_tag_name("text"))
            .unwrap()
            .attribute("x")
            .unwrap()
            .parse::<f64>()
            .unwrap()
    });
    // Reversal changes the projected positions, never the input slots.
    assert!(out
        .text_metrics(TextTarget::tick_label(AxisRef::X, 0))
        .is_err());
    for (index, published) in [(1, a), (2, b)] {
        let label = out.text_metrics(TextTarget::tick_label(AxisRef::X, index))?;
        assert_eq!(
            label.lines()[0].page_baseline().unwrap()[0].0.to_bits(),
            published.to_bits()
        );
    }
    let span = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?
        .width();
    assert!((a - b - span / 4.).abs() < 0.01);
    Ok(())
}

#[test]
fn temporal_facets_and_inherited_secondary_ticks_use_their_own_labels() -> Result<()> {
    let d = Date::new(2024, 1, 1)?;
    let dates = DateValues::ymd(
        "date",
        [(2024, 1, 1), (2024, 1, 2), (2024, 1, 1), (2024, 1, 2)],
    )?;
    let group = CategoryValues::new("group", ["a", "a", "b", "b"])?;
    let y = NumericValues::new("y", [1., 2., 3., 4.]);
    let facet = Plot::line(dates.clone(), y.clone())
        .x_ticks(vec![(d, ratio())])
        .facet(FacetSpec::column(group.clone()))
        .axis_in(
            ViewTarget::facet("b"),
            AxisRef::X,
            AxisOptions::new().axis_ticks(vec![AxisTick::new(AxisValue::Date(d), "local")])?,
        )?;
    let bindings = Bindings::new()
        .bind("x", dates)?
        .bind("y", y)?
        .bind("facet_column", group)?;
    let out = facet
        .size(960, 420)
        .get_recipe()?
        .build_with(&bindings)?
        .render()?;
    let target = TextTarget::tick_label(AxisRef::X, 0);
    let left = out.text_metrics_in(&PanelPath::root().facet("a"), target.clone())?;
    let right = out.text_metrics_in(&PanelPath::root().facet("b"), target.clone())?;
    assert!(out.text_metrics(target).is_err());
    assert!(
        left.page_logical_bounds().unwrap().left() < right.page_logical_bounds().unwrap().left()
    );
    let display = svg(&out)?;
    check_ratio(&display);
    assert_eq!(display.matches("aria-label=\"ratio\"").count(), 1);
    assert!(display.contains(">local<"));
    let durations = DurationValues::from_units("time", [Some(0), Some(2)], DurationUnit::Second)?;
    let x = NumericValues::new("x", [1., 2.]);
    let layer = Plot::scatter(x.clone(), durations.clone()).y_ticks(vec![
        (Duration::from_secs(0), Text::new("")),
        (Duration::from_secs(1), ratio()),
    ]);
    let bindings = Bindings::new().bind("x", x)?.bind("y", durations)?;
    let RecipeFigure::Scatter(layer) = layer.get_recipe()?.build_with(&bindings)? else {
        panic!("expected scatter")
    };
    let overlay = scatter().overlay_with(layer, Overlay::default().y_axis(AxisSide::Right))?;
    let out = overlay.render()?;
    let axis = AxisRef::secondary(AxisSide::Right, 0);
    assert!(out
        .text_metrics(TextTarget::tick_label(axis.clone(), 0))
        .is_err());
    assert!(out
        .text_metrics(TextTarget::tick_label(axis, 1))?
        .visible_bounds()
        .is_some());
    check_ratio(&svg(&out)?);
    let layer = scatter().y_ticks(vec![(1., ratio())]);
    let overlay = scatter().overlay_with(layer, Overlay::default().y_axis(AxisSide::Right))?;
    check_ratio(&svg(&overlay.render()?)?);
    Ok(())
}

#[test]
fn same_string_is_not_shared_identity_and_invalid_math_keeps_its_index() -> Result<()> {
    let shared = || {
        Plot::scatter(
            NumericValues::new("x", [0., 2.]),
            NumericValues::new("y", [1., 2.]),
        )
    };
    let canvas = Canvas::grid(1, 2)?
        .panel(0, 0, shared().x_ticks(vec![(1., ratio())]))?
        .panel(
            0,
            1,
            shared().x_ticks(vec![(1., Text::new(r"\frac{1}{2}"))]),
        )?;
    let error = canvas
        .range_group_with(AxisRef::X, RangeShare::Ticks, [(0, 0), (0, 1)])
        .and_then(|c| c.render())
        .unwrap_err();
    assert!(error.to_string().contains("exact tick sources"), "{error}");
    let bad =
        Text::math(r"α+\bad").layout(TextLayout::default().visibility(TextVisibility::hidden()));
    let error = scatter()
        .y_ticks(vec![(0., Text::new("")), (1., bad)])
        .preflight()
        .unwrap_err();
    assert!(error.to_string().contains("y-axis tick label 1"), "{error}");
    let lichtung_plot::Error::Data(data) = error else {
        panic!("{error}")
    };
    let span = data.context().span().unwrap();
    assert_eq!((span.start(), span.end()), (3, 7));
    Ok(())
}

#[test]
fn local_edits_replace_the_complete_tick_source_before_font_admission() -> Result<()> {
    use lichtung_plot::{
        text::{FontFamily, FontStack},
        TextRunStyle,
    };
    let missing = FontStack::new([FontFamily::named("Unused tick face")?])?;
    let unavailable = Text::runs(vec![
        TextRun::from("missing").style(TextRunStyle::default().family(missing))
    ]);
    let plot = scatter().x_ticks(vec![(1., unavailable)]);
    assert!(plot.clone().render().is_err());
    for edit in [
        AxisOptions::new().ticks(vec![AxisTick::new(1., "replacement")]),
        AxisOptions::new().clear_ticks(),
        AxisOptions::new().visible(false),
    ] {
        let replaced = edit.exact_ticks.is_some();
        let local = plot.clone().axis_in(ViewTarget::each(), AxisRef::X, edit)?;
        let display = svg(&local.render()?)?;
        assert!(!display.contains("missing"));
        assert_eq!(display.contains(">replacement<"), replaced);
    }
    Ok(())
}

#[test]
fn wide_exact_tick_reserves_the_automatic_y_band_before_width_selection() -> Result<()> {
    use lichtung_plot::TextRunStyle;
    let content = "W".repeat(34);
    let wide = Text::runs(vec![
        TextRun::from(content.clone()).style(TextRunStyle::default().font_size(26.)?)
    ])
    .alt_text("wide tick");
    let required = wide.measure()?.width();
    let plot = scatter().x_ticks(vec![(1., wide)]);
    let out = plot.render()?;
    let display = svg(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let label = doc
        .descendants()
        .find(|node| node.attribute("aria-label") == Some("wide tick"))
        .unwrap();
    let run = label
        .descendants()
        .find(|n| n.has_tag_name("text"))
        .unwrap();
    assert_eq!(run.text(), Some(content.as_str()));
    let size = run.attribute("font-size").unwrap().parse::<f64>().unwrap();
    assert_eq!(size.to_bits(), 26_f64.to_bits());
    // The automatic quarter steps require wider labels than 0, 1.5, 3.
    // Coarsening the locator would hide the original failure.
    assert!(doc
        .descendants()
        .any(|n| n.has_tag_name("text") && n.text() == Some("0.25")));
    let panel = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    assert!(panel.width() >= required);
    for bounded in [plot.clone().max_width(900), plot.width(320)] {
        let error = bounded.render().unwrap_err();
        assert!(error.to_string().contains("layout fit"), "{error}");
    }
    Ok(())
}

#[test]
fn short_exact_tick_keeps_the_ordinary_natural_width() -> Result<()> {
    let ordinary = scatter().render()?;
    let exact = scatter().x_ticks(vec![(1., ratio())]).render()?;
    assert_eq!(exact.width().to_bits(), ordinary.width().to_bits());
    Ok(())
}

#[test]
fn auto_rotation_uses_the_authored_tick_metrics() -> Result<()> {
    use lichtung_plot::{text::TextOrientation, TextSyntax};
    let layout = TextLayout::default()
        .wrapping(TextWrapping::NoSoftWrap)
        .orientation(TextOrientation::automatic_ticks(vec![
            TextRotation::degrees(0.)?,
            TextRotation::degrees(90.)?,
        ]));
    let rotated = Text::from_markup("MMMMMMMMMM $x_2$", TextSyntax::Mathtext)?.layout(layout);
    let output = scatter()
        .x_ticks(vec![(0.6, Text::new("L")), (1., rotated), (1.4, ratio())])
        .size(600, 510)
        .render()?;
    let display = svg(&output)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let label = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text().is_some_and(|s| s.starts_with("MMMM")))
        .unwrap();
    assert!(label
        .attribute("transform")
        .unwrap()
        .starts_with("rotate(90,"));
    Ok(())
}

#[test]
fn ticks_share_only_with_the_same_tree_and_keep_independent_axis_limits() -> Result<()> {
    let shared = || {
        Plot::scatter(
            NumericValues::new("x", [0., 2.]),
            NumericValues::new("y", [1., 2.]),
        )
        .x_ticks(vec![(1., ratio())])
    };
    let canvas = Canvas::grid(1, 2)?
        .panel(0, 0, shared())?
        .panel(0, 1, shared())?
        .range_group_with(AxisRef::X, RangeShare::Ticks, [(0, 0), (0, 1)])?;
    assert_eq!(
        svg(&canvas.render()?)?
            .matches("aria-label=\"ratio\"")
            .count(),
        2
    );
    let plain = scatter().x_ticks(vec![(1., Text::new("one"))]);
    assert!(plain.get_recipe().is_ok());
    let edited = scatter().x_ticks(vec![(
        1.,
        Text::new("one").layout(TextLayout::default().rotation(TextRotation::degrees(45.)?)),
    )]);
    let bindings = Bindings::new()
        .bind("x", NumericValues::new("x", [1., 2.]))?
        .bind("y", NumericValues::new("y", [2., 1.]))?;
    let display = svg(&edited.get_recipe()?.build_with(&bindings)?.render()?)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    assert!(doc.descendants().any(|n| n.has_tag_name("text")
        && n.text() == Some("one")
        && n.attribute("transform")
            .is_some_and(|t| t.starts_with("rotate(45,"))));
    let extra = scatter().overlay_with(
        scatter().y_ticks(vec![(1., ratio())]),
        Overlay::default().y_axis(AxisSide::Right),
    )?;
    assert!(extra
        .get_recipe()
        .unwrap_err()
        .to_string()
        .contains("secondary_axes"));
    Ok(())
}

#[test]
fn uniform_fit_rebinds_each_rich_label_at_the_size_allowed_by_its_cell() -> Result<()> {
    use lichtung_plot::{text::TextFitGrouping, TextSyntax};
    let layout = TextLayout::default()
        .wrapping(TextWrapping::NoSoftWrap)
        .fit(TextFit::shrink_to(3.)?.grouping(TextFitGrouping::Uniform));
    let label = Text::from_markup("MMMMMMMM $i_2$", TextSyntax::Mathtext)?.alt_text("index");
    let output = scatter()
        .x_ticks(vec![(0.7, Text::new("A")), (1., label), (1.3, ratio())])
        .x_tick_text_layout(layout)
        .size(560, 420)
        .render()?;
    let display = svg(&output)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let size = |prefix: &str| {
        doc.descendants()
            .find(|n| n.has_tag_name("text") && n.text().is_some_and(|s| s.starts_with(prefix)))
            .unwrap()
            .attribute("font-size")
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert!(
        size("A")
            < Theme::publication()
                .typography()
                .get_axes()
                .get_tick_label()
                .get_font_size()
    );
    assert_eq!(size("A").to_bits(), size("MMMM").to_bits());
    Ok(())
}

#[test]
fn native_ticks_validate_positions_before_reducing_labels() -> Result<()> {
    let hidden = TextLayout::default().visibility(TextVisibility::hidden());
    for (ticks, expected) in [
        (vec![], "empty"),
        (vec![(1., ratio()), (1., Text::new(""))], "ascending"),
        (vec![(f64::NAN, ratio())], "finite"),
        (vec![(4., ratio())], "outside"),
    ] {
        let err = scatter()
            .x_ticks::<f64>(ticks)
            .x_tick_text_layout(hidden.clone())
            .preflight()
            .unwrap_err();
        assert!(err.to_string().contains(expected), "{err}");
    }
    let d = Date::new(2024, 1, 1)?;
    let wrong = Plot::line(
        DateValues::ymd("d", [(2024, 1, 1), (2024, 1, 2)])?,
        NumericValues::new("y", [1., 2.]),
    )
    .x_ticks(vec![
        (AxisValue::Date(d), ratio()),
        (AxisValue::Numeric(2.), Text::new("")),
    ]);
    assert!(wrong
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("tick 1"));
    Ok(())
}

#[test]
fn dense_local_visibility_reduces_text_before_requiring_cell_clearance() -> Result<()> {
    let visibility = TextVisibility::greedy(LabelEndpoints::None);
    let layout = TextLayout::default().visibility(visibility);
    let ticks = (0..3)
        .map(|i| (1. + f64::from(i) / 1000., ratio().layout(layout.clone())))
        .collect();
    let display = svg(&scatter().x_ticks(ticks).size(540, 360).render()?)?;
    assert_eq!(display.matches("aria-label=\"ratio\"").count(), 1);
    Ok(())
}
