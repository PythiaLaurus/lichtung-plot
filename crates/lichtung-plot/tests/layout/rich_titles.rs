//! Root titles use the selected display, never the declaration's string view.
use lichtung_plot::{
    kind,
    layout::{FacetSpec, PanelPath},
    output::Format,
    text::{
        FontFamily, FontStack, TextBounds, TextElision, TextEllipsis, TextFailure, TextFit,
        TextLayout, TextOverflow, TextRotation, TextVisibility, TextWeight,
    },
    theme::TextTheme,
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result, Text, TextRun,
    TextRunStyle, TextSyntax, TextTarget, Theme,
};

fn scatter() -> Plot<kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [1., 2., 3., 4.]),
        NumericValues::new("y", [3., 1., 4., 2.]),
    )
}

fn selectable(output: &Output) -> Result<String> {
    let svg = output.encode(Format::svg().preserve_text(true))?;
    Ok(std::str::from_utf8(&svg).unwrap().to_owned())
}

fn heading() -> Result<Text> {
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .weight(TextWeight::Normal)?;
    Ok(Text::runs(vec![
        "Yield ".into(),
        TextRun::Math(r"\frac{12}{34}".into())
            .style(TextRunStyle::default().color(Color::rgba(3, 76, 206, 0.625)?)),
    ])
    .style(style)
    .alt_text("yield ratio"))
}

#[test]
fn faceted_root_replays_fractions_and_scripts_in_logical_order() -> Result<()> {
    let title = heading()?;
    let subtitle =
        Text::from_markup("Sample $1_2$", TextSyntax::Mathtext)?.alt_text("sample index");
    let caption = Text::runs(vec![
        "Mass ".into(),
        TextRun::scripts("X")
            .left_subscript("6")
            .left_superscript("12")
            .superscript("+"),
    ])
    .alt_text("isotope");
    let facet = scatter().facet(FacetSpec::column(CategoryValues::new(
        "level",
        ["A", "A", "B", "B"],
    )?));
    let plot = facet.title(title).subtitle(subtitle).caption(caption);
    let output = plot.render()?;
    let strip = TextTarget::facet_strip(0);
    assert!(output.text_metrics(strip.clone()).is_err());
    let a = output.text_metrics_in(&PanelPath::root().facet("A"), strip.clone())?;
    let b = output.text_metrics_in(&PanelPath::root().facet("B"), strip)?;
    assert!(a.page_logical_bounds().unwrap().left() < b.page_logical_bounds().unwrap().left());
    let title = output.text_metrics(TextTarget::title())?;
    let subtitle = output.text_metrics(TextTarget::subtitle())?;
    let caption = output.text_metrics(TextTarget::caption())?;
    assert_eq!(
        output.text_metrics_in(&PanelPath::root(), TextTarget::title())?,
        title
    );
    // Facet strips belong to their cells, not to the Plot title slot.
    assert!(output
        .text_metrics_in(&PanelPath::root().facet("A"), TextTarget::title())
        .is_err());
    assert!(
        title.page_logical_bounds().unwrap().top() < subtitle.page_logical_bounds().unwrap().top()
    );
    assert!(
        subtitle.page_logical_bounds().unwrap().top()
            < caption.page_logical_bounds().unwrap().top()
    );
    let svg = selectable(&output)?;
    assert!(!svg.contains('\u{fffc}') && !svg.contains("\\frac") && !svg.contains("$1_2$"));
    let doc = roxmltree::Document::parse(&svg).unwrap();
    for (alt, expected) in [
        ("yield ratio", "Yield 1234"),
        ("sample index", "Sample 12"),
        ("isotope", "Mass 612X+"),
    ] {
        let mut groups = doc
            .descendants()
            .filter(|n| n.attribute("aria-label") == Some(alt));
        let group = groups.next().unwrap();
        assert!(groups.next().is_none());
        let actual: String = group
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text())
            .collect();
        assert_eq!(actual, expected);
    }
    let outline = output.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&outline).unwrap()).unwrap();
    assert!(!doc.descendants().any(|n| n.has_tag_name("text")));
    for tag in ["path", "rect"] {
        assert!(doc.descendants().any(|n| n.has_tag_name(tag)
            && n.attribute("fill") == Some("#034CCE")
            && n.attribute("fill-opacity") == Some("0.625")));
    }
    Ok(())
}

#[test]
fn crossed_strip_slots_follow_real_blocks_before_visibility() -> Result<()> {
    use lichtung_plot::layout::FacetCell;
    let plot = scatter().size(900, 640).facet(FacetSpec::grid(
        CategoryValues::new("row", ["A", "A", "B", "B"])?,
        CategoryValues::new("column", ["A", "B", "A", "B"])?,
    )?);
    let cell = |row| PanelPath::root().facet(FacetCell::grid(row, "B"));
    let combined = plot.render()?;
    assert!(combined
        .text_metrics_in(&cell("A"), TextTarget::facet_strip(0))?
        .visible_bounds()
        .is_some());
    assert!(combined
        .text_metrics_in(&cell("A"), TextTarget::facet_strip(1))
        .is_err());
    let split = plot
        .facet_row_text_layout(TextLayout::default().visibility(TextVisibility::hidden()))
        .render()?;
    let display = selectable(&split)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let mut ys = doc
        .descendants()
        .filter(|n| n.has_tag_name("text") && n.text() == Some("Column = B"))
        .map(|n| n.attribute("y").unwrap().parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    ys.sort_by(f64::total_cmp);
    assert_eq!(ys.len(), 2);
    for (row, y) in ["A", "B"].into_iter().zip(ys) {
        assert!(split
            .text_metrics_in(&cell(row), TextTarget::facet_strip(0))?
            .is_hidden());
        let column = split.text_metrics_in(&cell(row), TextTarget::facet_strip(1))?;
        assert_eq!(
            column.lines()[0].page_baseline().unwrap()[0].1.to_bits(),
            y.to_bits()
        );
    }
    Ok(())
}

#[test]
fn sibling_titles_share_a_projection_but_not_style_or_alt() -> Result<()> {
    let styled = |size, color, alt| -> Result<Text> {
        Ok(Text::runs(vec![
            TextRun::from("TEST").style(TextRunStyle::default().font_size(size)?.color(color))
        ])
        .alt_text(alt))
    };
    let left = styled(28., Color::rgb(7, 123, 20), "first")?;
    let right = styled(16., Color::rgb(201, 14, 65), "second")?;
    let x = NumericValues::new("x", [1., 2., 3., 4.]);
    let y = NumericValues::new("y", [3., 1., 4., 2.]);
    let panel = Plot::scatter(x.clone(), y.clone());
    let canvas = Canvas::grid(1, 2)?
        .panel(0, 0, panel.clone().title(left))?
        .name_panel(0, 0, "first")?
        .panel(0, 1, panel.title(right))?
        .title(heading()?)
        .subtitle(Text::new("TEST").alt_text("third"))
        .caption(Text::from_markup("<span>Source</span>", TextSyntax::Html)?);
    let out = canvas.render()?;
    let svg = selectable(&out)?;
    assert!(!svg.contains("&lt;span"));
    for alt in ["first", "second", "third", "yield ratio", "Source"] {
        assert_eq!(svg.matches(&format!("aria-label=\"{alt}\"")).count(), 1);
    }
    let doc = roxmltree::Document::parse(&svg).unwrap();
    for (column, color, size) in [(0, "#077B14", "28"), (1, "#C90E41", "16")] {
        let run = doc
            .descendants()
            .find(|n| n.has_tag_name("text") && n.attribute("fill") == Some(color))
            .unwrap();
        assert_eq!(run.text(), Some("TEST"));
        assert_eq!(run.attribute("font-size"), Some(size));
        let metrics =
            out.text_metrics_in(&PanelPath::root().panel(0, column), TextTarget::title())?;
        let coord = |attr| run.attribute(attr).unwrap().parse::<f64>().unwrap();
        assert_eq!(
            metrics.lines()[0].page_baseline().unwrap()[0],
            (coord("x"), coord("y"))
        );
    }
    let named = PanelPath::root().panel_named("first");
    assert_eq!(
        out.text_metrics_in(&named, TextTarget::title())?,
        out.text_metrics_in(&PanelPath::root().panel(0, 0), TextTarget::title())?
    );
    assert!(out.text_metrics_in(&named, TextTarget::subtitle()).is_err());
    assert!(out
        .text_metrics_in(
            &PanelPath::root().panel_named("second"),
            TextTarget::title()
        )
        .is_err());
    let pixels = out.pixels()?;
    for color in [[7, 123, 20], [201, 14, 65]] {
        assert!(pixels
            .as_bytes()
            .chunks_exact(4)
            .any(|rgba| rgba[..3] == color));
    }
    Ok(())
}

#[test]
fn root_metrics_distinguish_missing_hidden_and_clipped_roles_from_child_text() -> Result<()> {
    let child = scatter().title("Same").subtitle("Same").caption("Same");
    let hidden = TextLayout::default().visibility(TextVisibility::hidden());
    let clipped = TextLayout::default()
        .bounds(TextBounds::new(Some(0.), None, None)?)
        .overflow(TextOverflow::clip());
    let out = Canvas::grid(1, 1)?
        .panel(0, 0, child)?
        .subtitle(Text::new("Same").layout(hidden))
        .caption(Text::new("Same").layout(clipped))
        .render()?;
    let panel = PanelPath::root().panel(0, 0);
    for target in [
        TextTarget::title(),
        TextTarget::subtitle(),
        TextTarget::caption(),
    ] {
        assert!(out
            .text_metrics_in(&panel, target)?
            .visible_bounds()
            .is_some());
    }
    let missing = out.text_metrics(TextTarget::title()).unwrap_err();
    assert!(missing.to_string().contains("Title"), "{missing}");
    let hidden = out.text_metrics(TextTarget::subtitle())?;
    assert!(hidden.is_hidden() && hidden.page_logical_bounds().is_none());
    let clipped = out.text_metrics(TextTarget::caption())?;
    assert_eq!(clipped.line_count(), 1);
    assert!(clipped.lines()[0].page_baseline().is_some());
    assert!(clipped.page_ink_bounds().is_some() && clipped.visible_bounds().is_none());
    Ok(())
}

#[test]
fn root_trials_freeze_the_selected_style_marker_transform_and_clip() -> Result<()> {
    let layout = TextLayout::default().bounds(TextBounds::new(Some(80.), None, None)?);
    let text = Text::runs(vec![
        TextRun::from("A").style(TextRunStyle::default().font_size(12.)?.underline(true)),
        "MMMMMMMMMMMMMM".into(),
    ])
    .alt_text("complete heading");
    let fitted = text
        .clone()
        .layout(layout.clone().fit(TextFit::shrink_to(3.)?));
    let abbreviated = text.layout(layout.overflow(TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End).marker("!"),
        TextFailure::Error,
    )));
    let caption = heading()?.layout(
        TextLayout::default()
            .rotation(TextRotation::degrees(30.)?)
            .bounds(TextBounds::new(Some(24.), None, None)?)
            .overflow(TextOverflow::clip()),
    );
    let standalone = caption.measure()?;
    assert!(standalone.lines()[0].page_baseline().is_none());
    let output = scatter()
        .title(fitted)
        .subtitle(abbreviated)
        .caption(caption)
        .render()?;
    let svg = selectable(&output)?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let runs: Vec<_> = doc
        .descendants()
        .filter(|n| {
            n.has_tag_name("text")
                && n.ancestors()
                    .any(|a| a.attribute("aria-label") == Some("complete heading"))
        })
        .collect();
    let title = output.text_metrics(TextTarget::title())?;
    let subtitle = output.text_metrics(TextTarget::subtitle())?;
    // Both declarations begin with the same fixed-size run. The frozen
    // origins must match their own published lines, even after elision.
    let mut starts = runs.iter().filter(|n| n.text() == Some("A"));
    for metrics in [&title, &subtitle] {
        let start = starts.next().unwrap();
        assert_eq!(start.attribute("font-size"), Some("12"));
        let coord = |key: &str| start.attribute(key).unwrap().parse::<f64>().unwrap();
        assert_eq!(
            metrics.lines()[0].page_baseline().unwrap()[0],
            (coord("x"), coord("y"))
        );
    }
    assert!(starts.next().is_none());
    let fitted = runs
        .iter()
        .find(|n| n.text() == Some("MMMMMMMMMMMMMM"))
        .unwrap();
    let size = fitted
        .attribute("font-size")
        .unwrap()
        .parse::<f64>()
        .unwrap();
    assert!(size < 12.);
    assert_eq!(title.font_size().to_bits(), size.to_bits());
    let caption = output.text_metrics(TextTarget::caption())?;
    assert_eq!(caption.logical_bounds(), standalone.logical_bounds());
    assert_eq!(caption.ink_bounds(), standalone.ink_bounds());
    let line = &caption.lines()[0];
    let [(x, y), (end_x, end_y)] = line.page_baseline().unwrap();
    assert!((end_y - y - line.advance() * 0.5).abs() < 1e-9);
    assert!((end_x - x - line.advance() * 30_f64.to_radians().cos()).abs() < 1e-9);
    assert!(caption.visible_bounds().unwrap().width() < caption.page_ink_bounds().unwrap().width());
    assert!(runs
        .iter()
        .any(|n| n.text().is_some_and(|s| s.ends_with('!'))));
    for tag in ["rect", "text"] {
        let part = doc
            .descendants()
            .find(|n| n.has_tag_name(tag) && n.attribute("fill") == Some("#034CCE"))
            .unwrap();
        assert!(part
            .attribute("transform")
            .unwrap()
            .starts_with("rotate(30,"));
        assert!(part.ancestors().any(|n| n.has_attribute("clip-path")));
    }
    Ok(())
}

#[test]
fn only_visible_real_sources_require_fonts() -> Result<()> {
    let missing = FontStack::new([FontFamily::named("Missing title span")?])?;
    let hidden = Text::runs(vec![
        TextRun::from("Invisible").style(TextRunStyle::default().family(missing.clone()))
    ]);
    let visible = scatter().title(hidden.clone());
    assert!(visible
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("Missing title span"));
    let real = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .get_stack()
        .clone();
    let theme = TextTheme::new(missing, Color::rgb(1, 2, 3), 20., TextWeight::Normal, 1.2)?;
    let text = Text::runs(vec![
        TextRun::from("Visible").style(TextRunStyle::default().family(real))
    ])
    .style(theme);
    let plot = scatter()
        .size(640, 440)
        .title(text)
        .caption(hidden.layout(TextLayout::default().visibility(TextVisibility::hidden())));
    let svg = selectable(&plot.render()?)?;
    assert!(svg.contains("Visible") && !svg.contains("Invisible"));
    Ok(())
}

#[test]
fn spanning_panel_and_header_bands_publish_each_declaration_once() -> Result<()> {
    use lichtung_plot::{layout::TextPanel, text::TextAlignment};

    let formula = heading()?;
    let column = formula
        .clone()
        .alt_text("columns")
        .alignment(TextAlignment::End);
    let row = formula
        .clone()
        .alt_text("rows")
        .layout(TextLayout::default().rotation(TextRotation::degrees(-90.)?));
    let row_title = Text::from_markup("<b>Index</b>", TextSyntax::Html)?.alt_text("row title");
    let body = Text::runs(vec![
        "Start ".into(),
        TextRun::scripts("X").subscript("2"),
        " and enough words to wrap into several lines in a narrow panel ".into(),
        TextRun::Math(r"\frac{12}{34}".into()),
    ])
    .alt_text("panel body");
    let panel = TextPanel::new(formula.alt_text("panel title"), body)?;
    let canvas = Canvas::grid(2, 2)?
        .panel_span(0, 0, 2, 2, panel)?
        .name_panel(0, 0, "notes")?
        .column_header(0, 2, column)?
        .row_header(0, 2, row)?
        .row_title(0, row_title)?;
    let wide = canvas.render()?;
    let out = canvas.width(240).render()?;
    assert!(out.height() > wide.height());
    let svg = selectable(&out)?;
    assert!(!svg.contains(r"\frac") && !svg.contains('\u{fffc}'));
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let root = PanelPath::root();
    let notes = PanelPath::root().panel_named("notes");
    let title = TextTarget::text_panel_title();
    let body = TextTarget::text_panel_body();
    assert!(out.text_metrics(TextTarget::column_header(1)).is_err());
    assert!(out.text_metrics(TextTarget::row_header(1)).is_err());
    assert!(out
        .text_metrics_in(&notes, TextTarget::row_header(0))
        .is_err());
    assert!(out
        .text_metrics_in(&root.clone().panel(1, 1), TextTarget::text_panel_body())
        .unwrap_err()
        .to_string()
        .contains("anchor (0, 0)"));
    for (alt, expected, owner, target) in [
        ("columns", "Yield 1234", &root, TextTarget::column_header(0)),
        ("rows", "Yield 1234", &root, TextTarget::row_header(0)),
        ("row title", "Index", &root, TextTarget::row_title(0)),
        ("panel title", "Yield 1234", &notes, title),
        ("panel body", "Start X2", &notes, body),
    ] {
        let mut groups = doc
            .descendants()
            .filter(|n| n.attribute("aria-label") == Some(alt));
        let group = groups.next().unwrap();
        assert!(groups.next().is_none());
        let display: String = group
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text())
            .collect();
        assert!(display.starts_with(expected), "{display}");
        let metrics = out.text_metrics_in(owner, target)?;
        let [start, end] = metrics.lines()[0].page_baseline().unwrap();
        if alt == "rows" {
            assert!((end.0 - start.0).abs() < 1e-9 && end.1 < start.1);
            assert!(group.descendants().any(|n| n.has_tag_name("rect")
                && n.attribute("transform")
                    .is_some_and(|t| t.starts_with("rotate(-90,"))));
        } else {
            let first = group
                .descendants()
                .find(|n| n.has_tag_name("text"))
                .unwrap();
            let coord = |attr| first.attribute(attr).unwrap().parse::<f64>().unwrap();
            assert_eq!(start, (coord("x"), coord("y")), "{alt}");
        }
    }
    Ok(())
}

#[test]
fn axis_titles_keep_their_tree_across_native_and_shared_owners() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisOptions, AxisRef},
        elements::ViewTarget,
    };

    let x = heading()?.alt_text("measured ratio");
    let y = Text::from_markup("Yield $1_2$", TextSyntax::Mathtext)?.alt_text("measured index");
    let plot = scatter()
        .facet(FacetSpec::column(CategoryValues::new(
            "cell",
            ["A", "A", "B", "B"],
        )?))
        .axis_in(
            ViewTarget::facet("A"),
            AxisRef::X,
            AxisOptions::new().label(x.clone().alt_text("cell A")),
        )?
        .size(860, 560)
        .x_label(x)
        .y_label(y);
    let out = plot.render()?;
    let title = TextTarget::axis_title(AxisRef::X);
    let shared = out.text_metrics(title.clone())?;
    let vertical = out.text_metrics(TextTarget::axis_title(AxisRef::Y))?;
    let [start, end] = vertical.lines()[0].page_baseline().unwrap();
    assert!((end.0 - start.0).abs() < 1e-9);
    let cell = out.text_metrics_in(&PanelPath::root().facet("A"), title.clone())?;
    assert_ne!(
        cell.lines()[0].page_baseline(),
        shared.lines()[0].page_baseline()
    );
    assert!(out
        .text_metrics_in(&PanelPath::root().facet("B"), title)
        .is_err());
    let svg = selectable(&out)?;
    assert!(!svg.contains("\\frac") && !svg.contains("$1_2$"));
    let doc = roxmltree::Document::parse(&svg).unwrap();
    for (alt, body) in [
        ("measured ratio", "Yield 1234"),
        ("measured index", "Yield 12"),
    ] {
        let mut groups = doc
            .descendants()
            .filter(|n| n.attribute("aria-label") == Some(alt));
        let group = groups.next().unwrap();
        assert!(groups.next().is_none());
        let text: String = group
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text())
            .collect();
        assert_eq!(text, body);
        if alt == "measured ratio" {
            let run = group
                .descendants()
                .find(|node| node.has_tag_name("text"))
                .unwrap();
            let coord = |attr| run.attribute(attr).unwrap().parse::<f64>().unwrap();
            assert_eq!(
                shared.lines()[0].page_baseline().unwrap()[0],
                (coord("x"), coord("y"))
            );
        }
    }
    assert_eq!(svg.matches("aria-label=\"cell A\"").count(), 1);
    Ok(())
}

#[test]
fn axis_extra_titles_keep_explanations_outside_scripts_and_alt() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisOptions, AxisRef, AxisSide, FloatingAxis, SecondaryAxis},
        elements::ViewTarget,
        formatting::NumericExplanation,
        NumericFormat,
    };
    let title = Text::runs(vec![TextRun::scripts("X").superscript("2")]).alt_text("squared");
    let format = |note| NumericFormat::default().explanation(NumericExplanation::text(note));
    let plot = scatter()
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 10.)?
                .label("replaced")
                .format(Some(format("secondary units"))),
        )?
        .axis_in(
            ViewTarget::each(),
            AxisRef::secondary(AxisSide::Top, 0),
            AxisOptions::new().label(title.clone()),
        )?
        .floating_axis(
            FloatingAxis::at(AxisRef::Y, 2.)?
                .name("mid")
                .format(Some(format("floating units")))
                .label(title.alt_text("floating squared")),
        )?
        .size(840, 580);
    let out = plot.render()?;
    let svg = selectable(&out)?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    assert!(out
        .text_metrics(TextTarget::axis_title(AxisRef::floating("unknown")))
        .is_err());
    for (alt, note, axis) in [
        (
            "squared",
            "secondary units",
            AxisRef::secondary(AxisSide::Top, 0),
        ),
        (
            "floating squared",
            "floating units",
            AxisRef::floating("mid"),
        ),
    ] {
        let group = doc
            .descendants()
            .find(|n| n.attribute("aria-label") == Some(alt))
            .unwrap();
        let text: String = group
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text())
            .collect();
        assert_eq!(text, "X2");
        let metrics = out.text_metrics(TextTarget::axis_title(axis))?;
        let run = group
            .descendants()
            .find(|node| node.has_tag_name("text"))
            .unwrap();
        let coord = |attr| run.attribute(attr).unwrap().parse::<f64>().unwrap();
        assert_eq!(
            metrics.lines()[0].page_baseline().unwrap()[0],
            (coord("x"), coord("y"))
        );
        let units = doc
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(note))
            .unwrap();
        assert!(!units.ancestors().any(|n| n == group));
        assert_ne!(
            units.attribute("y"),
            group
                .descendants()
                .find(|n| n.has_tag_name("text"))
                .unwrap()
                .attribute("y")
        );
    }
    assert!(!svg.contains("replaced"));
    Ok(())
}

#[test]
fn axis_local_title_keeps_projected_exact_log_ticks() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisOptions, AxisRef, AxisScale, AxisTick},
        data::Bounds,
        elements::ViewTarget,
    };
    let plot = Plot::forest(
        CategoryValues::new("term", ["ratio"])?,
        NumericValues::new("estimate", [1.]),
        Bounds::new(
            NumericValues::new("lower", [0.2]),
            NumericValues::new("upper", [5.]),
        ),
        1.,
    )
    .x_scale(AxisScale::Log10)
    .x_limits(0.1, 10.)
    .x_ticks(vec![
        AxisTick::new(0.1, "LOW"),
        AxisTick::new(1., "MID"),
        AxisTick::new(10., "HIGH"),
    ])
    .size(720, 420);
    let reference = selectable(&plot.clone().x_label(heading()?).render()?)?;
    let edited = plot.axis_in(
        ViewTarget::each(),
        AxisRef::X,
        AxisOptions::new().label(heading()?),
    )?;
    let svg = selectable(&edited.render()?)?;
    let tick_origins = |source: &str| {
        let doc = roxmltree::Document::parse(source).unwrap();
        ["LOW", "MID", "HIGH"].map(|s| {
            doc.descendants()
                .find(|n| n.has_tag_name("text") && n.text() == Some(s))
                .unwrap()
                .attribute("x")
                .unwrap()
                .to_owned()
        })
    };
    assert_eq!(tick_origins(&svg), tick_origins(&reference));
    assert!(svg.contains("aria-label=\"yield ratio\""));
    Ok(())
}

#[test]
fn axis_floating_title_clears_the_nearby_ticks_on_a_curved_spine() -> Result<()> {
    use lichtung_plot::coordinates::{
        AxisInterval, AxisOptions, AxisRef, AxisTick, Coordinates, Domain2D, FloatingAxis,
    };
    let coords =
        Coordinates::curvilinear_forward_only(Domain2D::rect((-1., 1.), (0., 2.))?, |[u, v]| {
            Ok([u, v - u * u])
        })?;
    let plot = Plot::scatter(
        NumericValues::new("u", [-1., 0., 1.]),
        NumericValues::new("v", [0., 1., 2.]),
    )
    .coordinates(coords)
    .x_limits(-1., 1.)
    .y_limits(0., 2.)
    .floating_axis(
        FloatingAxis::at(AxisRef::Y, 1.)?.name("arc").options(
            AxisOptions::new()
                .breaks([AxisInterval::open(-0.75, -0.25)?])?
                .ticks(vec![
                    AxisTick::new(-1., "LEFT"),
                    AxisTick::new(-0.5, "OMITTED"),
                    AxisTick::new(0., "CENTER"),
                    AxisTick::new(1., "RIGHT"),
                ])
                .label(Text::math("T").alt_text("local normal")),
        ),
    )?
    .size(720, 560);
    let out = plot.render()?;
    let svg = selectable(&out)?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let y = |s: &str| {
        doc.descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(s))
            .unwrap()
            .attribute("y")
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    let tick = |index| out.text_metrics(TextTarget::tick_label(AxisRef::floating("arc"), index));
    assert!(tick(1).is_err() && !svg.contains("OMITTED"));
    assert_eq!(
        tick(2)?.lines()[0].page_baseline().unwrap()[0].1.to_bits(),
        y("CENTER").to_bits()
    );
    assert!(y("CENTER") < y("T") && y("T") < y("LEFT").min(y("RIGHT")));
    Ok(())
}

#[test]
fn axis_rich_secondary_preserves_exact_endpoint_clamping() -> Result<()> {
    use lichtung_plot::coordinates::{AxisSide, AxisTick, SecondaryAxis};
    let positions = |label: Text| -> Result<_> {
        let plot = scatter()
            .secondary_axis(
                SecondaryAxis::independent(AxisSide::Right)
                    .limits(0., 10.)?
                    .ticks(vec![
                        AxisTick::new(0., "MIN"),
                        AxisTick::new(5., "CENTER"),
                        AxisTick::new(10., "MAX"),
                    ])
                    .label(label),
            )?
            .size(760, 480);
        let svg = selectable(&plot.render()?)?;
        let doc = roxmltree::Document::parse(&svg).unwrap();
        Ok(["MIN", "CENTER", "MAX"].map(|s| {
            doc.descendants()
                .find(|n| n.has_tag_name("text") && n.text() == Some(s))
                .unwrap()
                .attribute("y")
                .unwrap()
                .to_owned()
        }))
    };
    assert_eq!(
        positions(Text::new("Value"))?,
        positions(Text::new("Value").alt_text("value axis"))?
    );
    Ok(())
}
