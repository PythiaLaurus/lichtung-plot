//! Exact positions and their native text are one axis declaration.
use lichtung_plot::{
    coordinates::{AxisRef, TimeTicks},
    data::{TimeValues, Timestamp},
    kind,
    layout::{PanelPath, RectRef},
    output::Format,
    recipe::{Bindings, Recipe, RecipeFigure},
    NumericValues, Output, Plot, Result, Text, TextRun, TextTarget,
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
    let bindings = Bindings::new().bind("x", times)?.bind("y", y)?;
    let RecipeFigure::Scatter(plot) = Recipe::read(&path)?.build_with(&bindings)? else {
        panic!("expected scatter")
    };
    let out = plot
        .x_tick_generation(TimeTicks::function(|_| panic!("replaced time locator")))
        .render()?;
    let display = svg(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    assert!(doc
        .descendants()
        .any(|node| node.attribute("aria-label") == Some("ratio")));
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
fn exact_facet_ticks_use_the_shared_window_but_cannot_escape_a_free_axis() -> Result<()> {
    use lichtung_plot::{
        layout::{FacetScales, FacetSpec},
        CategoryValues,
    };

    let split = FacetSpec::column(CategoryValues::new("site", ["B", "B", "A", "A"])?);
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2., 101., 102.]),
        NumericValues::new("y", [1., 2., 1., 2.]),
    )
    .size(1200, 500)
    .x_ticks(vec![(1.5, Text::new("near")), (101.5, Text::new("far"))]);
    // Neither local seed contains both positions. Both panels must publish them.
    let frame = plot.clone().facet(split.clone()).render_for_picking()?;
    let out = frame.output();
    let display = svg(out)?;
    for label in ["near", "far"] {
        assert_eq!(display.matches(&format!(">{label}</text>")).count(), 2);
    }
    for key in ["A", "B"] {
        let panel = PanelPath::root().facet(key);
        for (index, x) in [(0, 1.5), (1, 101.5)] {
            let label = out.text_metrics_in(&panel, TextTarget::tick_label(AxisRef::X, index))?;
            let ink = label.page_ink_bounds().unwrap();
            let at = frame.project_in(&panel, (x, 1.5))?.unwrap().0;
            assert!(
                (ink.left() + ink.width() * 0.5 - at).abs() < 0.01,
                "{key} {index}: {ink:?} {at}"
            );
        }
    }
    let err = plot
        .facet(split.scales(FacetScales::FreeX))
        .preflight()
        .unwrap_err();
    assert!(err.to_string().contains("outside resolved range"));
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
    for quarter in ["0.25", "1.25", "1.75"] {
        assert!(doc
            .descendants()
            .any(|n| n.has_tag_name("text") && n.text() == Some(quarter)));
    }
    let panel = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    assert!(panel.width() >= required);
    let error = plot.max_width(900).render().unwrap_err();
    assert!(error.to_string().contains("layout fit"), "{error}");
    Ok(())
}

#[test]
fn natural_columns_reserve_the_wrapped_vertical_title_before_width_selection() -> Result<()> {
    use lichtung_plot::{plots::BarInput, CategoryValues};
    let plot = Plot::bar(
        CategoryValues::new("group", ["a", "a"])?,
        BarInput::samples(NumericValues::new("reading", [0., 20.])),
    );
    for (chart, name) in [
        (plot.clone().y_label("reading (mW)"), "reading"),
        (plot.clone().y_unit("mW")?, "Reading"),
        (plot.y_unit("dBm")?.y_target_unit("mW")?, "Reading"),
    ] {
        let out = chart.render()?;
        let label = svg(&out)?;
        let doc = roxmltree::Document::parse(&label).unwrap();
        let text = doc
            .descendants()
            .filter(|node| node.has_tag_name("text"))
            .filter_map(|node| node.text())
            .collect::<String>();
        assert!(text.contains(name) && text.contains("mW"), "{text}");
        let title = out.text_metrics(TextTarget::axis_title(AxisRef::Y))?;
        let bounds = title.page_ink_bounds().unwrap();
        let panel = out
            .layout_report()?
            .rect(&RectRef::plot_area(PanelPath::root()))?;
        assert_eq!(title.visible_bounds(), Some(bounds));
        assert!(bounds.left() >= 0. && bounds.left() + bounds.width() < panel.left());
        assert!(
            bounds.top() >= panel.top()
                && bounds.top() + bounds.height() <= panel.top() + panel.height()
        );
        let err = chart.width(15).render().unwrap_err();
        assert!(err.to_string().contains("plot content width"), "{err}");
    }
    Ok(())
}
