//! Root titles use the selected display, never the declaration's string view.
use lichtung_plot::{
    guides::{LegendPolicy, LegendPosition},
    kind,
    layout::{FacetSpec, Insets, PanelPath, RectRef},
    output::Format,
    text::{
        FontFamily, FontStack, TextAlignment, TextBounds, TextElision, TextEllipsis, TextFailure,
        TextFit, TextLayout, TextOverflow, TextRotation, TextVisibility, TextWeight,
    },
    Canvas, CategoryValues, Color, NumericFormat, NumericValues, Output, Plot, Result, Text,
    TextRun, TextRunStyle, TextTarget, Theme,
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
    let output = facet.title(title).caption(caption).render()?;
    output.text_metrics(TextTarget::title())?;
    // Facet strips belong to their cells, not to the Plot title slot.
    assert!(output
        .text_metrics_in(&PanelPath::root().facet("A"), TextTarget::title())
        .is_err());
    let svg = selectable(&output)?;
    assert!(!svg.contains('\u{fffc}') && !svg.contains("\\frac"));
    let doc = roxmltree::Document::parse(&svg).unwrap();
    for (alt, expected) in [("yield ratio", "Yield 1234"), ("isotope", "Mass 612X+")] {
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
#[expect(
    clippy::too_many_lines,
    reason = "extends the frozen root-text replay with frame-centered single and Canvas headings"
)]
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

    let compact = Theme::publication()
        .customize()
        .composition(
            Theme::publication()
                .composition()
                .clone()
                .root_padding(Insets::zero())?,
        )
        .build()?;
    let wide = NumericFormat::default().prefix("measured level ")?;
    let single = scatter()
        .size(654, 420)
        .theme(compact.clone())
        .y_tick_format(wide.clone())
        .title("RMS sound pressure")
        .subtitle("Centered over the actual frame")
        .render()?;
    let report = single.layout_report()?;
    let area = report.rect(&RectRef::plot_area(PanelPath::root()))?;
    let area_center = area.left() + area.width() * 0.5;
    assert!((area_center - single.width() * 0.5).abs() > 10.0);
    for target in [TextTarget::title(), TextTarget::subtitle()] {
        let bounds = single.text_metrics(target)?.page_ink_bounds().unwrap();
        let center = bounds.left() + bounds.width() * 0.5;
        assert!(
            (center - area_center).abs() < 0.05,
            "heading center {center} vs {area_center}"
        );
    }
    let start = scatter()
        .size(654, 420)
        .theme(compact.clone())
        .y_tick_format(wide.clone())
        .title("RMS sound pressure")
        .subtitle("Centered over the actual frame")
        .title_alignment(TextAlignment::Start)
        .render()?;
    let start_bounds = start
        .text_metrics(TextTarget::title())?
        .page_ink_bounds()
        .unwrap();
    assert!(start_bounds.left() < area.left() - 1.0);
    assert!(start_bounds.left() < 5.0);
    let end = scatter()
        .size(654, 420)
        .theme(compact.clone())
        .y_tick_format(wide.clone())
        .title("RMS sound pressure")
        .subtitle("Centered over the actual frame")
        .title_alignment(TextAlignment::End)
        .render()?;
    let end_bounds = end
        .text_metrics(TextTarget::title())?
        .page_ink_bounds()
        .unwrap();
    assert!(end_bounds.left() + end_bounds.width() > end.width() - 5.0);
    assert!(end_bounds.left() + end_bounds.width() > area.left() + area.width() + 1.0);
    let long_source = "A deliberately long measured heading keeps every word and wraps across several lines without touching the plotting frame or leaving the available content span";
    let long = scatter()
        .size(654, 520)
        .theme(compact.clone())
        .y_tick_format(wide.clone())
        .title(long_source)
        .render()?;
    let long_metrics = long.text_metrics(TextTarget::title())?;
    assert!(long_metrics.line_count() > 1);
    let long_bounds = long_metrics.page_logical_bounds().unwrap();
    let long_ink = long_metrics.page_ink_bounds().unwrap();
    let long_report = long.layout_report()?;
    let long_area = long_report.rect(&RectRef::plot_area(PanelPath::root()))?;
    assert!(long_ink.left() >= -0.01 && long_ink.left() + long_ink.width() <= 654.01);
    assert!(long_bounds.top() + long_bounds.height() <= long_area.top() + 0.01);
    let svg = selectable(&long)?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let painted: String = doc
        .descendants()
        .filter_map(|node| node.is_text().then_some(node.text()).flatten())
        .collect::<Vec<_>>()
        .join("");
    for word in long_source.split_whitespace() {
        assert!(painted.contains(word), "missing long-title word {word}");
    }

    let subplot = scatter()
        .theme(compact.clone())
        .hue(CategoryValues::new("group", ["A", "B", "A", "B"])?)
        .legend(LegendPolicy::Visible(LegendPosition::OutsideRight))
        .title("RMS sound pressure");
    let page = Canvas::grid(1, 1)?
        .theme(compact)
        .size(654, 520)
        .title("Whole figure title")
        .panel(0, 0, subplot)?;
    let page_out = page.render()?;
    let page_report = page_out.layout_report()?;
    let root_title = page_out
        .text_metrics(TextTarget::title())?
        .page_ink_bounds()
        .unwrap();
    let root_center = root_title.left() + root_title.width() * 0.5;
    assert!((root_center - page_out.width() * 0.5).abs() < 0.05);
    let left = PanelPath::from((0, 0));
    let left_area = page_report.rect(&RectRef::plot_area(&left))?;
    let left_center = left_area.left() + left_area.width() * 0.5;
    let left_cell = page_report.rect(&RectRef::panel(&left))?;
    let left_cell_center = left_cell.left() + left_cell.width() * 0.5;
    let left_title = page_out
        .text_metrics_in(&left, TextTarget::title())?
        .page_ink_bounds()
        .unwrap();
    let actual_left_center = left_title.left() + left_title.width() * 0.5;
    assert!(
        (actual_left_center - left_center).abs() < 0.05,
        "subplot heading center {actual_left_center} vs {left_center}"
    );
    assert!((actual_left_center - left_cell_center).abs() > 1.0);
    Ok(())
}

#[test]
fn direct_text_starts_at_the_body_inset_and_has_no_title_slot() -> Result<()> {
    use lichtung_plot::layout::{Insets, RectRef, TextPanel};

    let base = Theme::publication();
    let spacing = base
        .composition()
        .get_text_panel()
        .clone()
        .padding(Insets::zero())?;
    let roles = base.typography().get_composition();
    let title = roles.get_text_panel_title().clone();
    let missing = FontStack::new([FontFamily::named("Missing panel title family")?])?;
    let unused = title.clone().stack(missing)?.font_size(400.)?;
    let typography = base
        .typography()
        .clone()
        .composition(roles.clone().text_panel_title(unused)?)?;
    let theme = base
        .customize()
        .typography(typography)
        .composition(base.composition().clone().text_panel(spacing)?)
        .build()?;
    let text =
        Text::new("The calibration applies only to observations within the selected interval.");
    let mut canvas = Canvas::grid(2, 2)?
        .theme(theme)
        .width(190)
        .panel_span(0, 1, 2, 1, &text)?
        .name_panel(0, 1, "note")?;
    assert!(canvas
        .place_panel_named("note", Text::new("bad\tbody"), true)
        .is_err());
    let out = canvas.render()?;
    let note = PanelPath::root().panel_named("note");
    let report = out.layout_report()?;
    assert_eq!(report.grid_cells()[3].anchor(), Some((0, 1)));
    let panel = RectRef::panel(note.clone());
    let cell = report.rect(&panel)?;
    let body = out.text_metrics_in(&note, TextTarget::text_panel_body())?;
    assert!(body.line_count() > 1);
    let first = &body.lines()[0];
    assert!((first.page_baseline().unwrap()[0].1 - cell.top() - first.baseline()).abs() < 0.001);
    let two_rows = TextPanel::new(Text::new("").style(title), text)?;
    canvas.place_panel_named("note", two_rows, true)?;
    let replaced = canvas.render()?;
    assert!(replaced
        .text_metrics_in(&note, TextTarget::text_panel_title())
        .is_ok());
    assert!(out
        .text_metrics_in(&note, TextTarget::text_panel_title())
        .is_err());
    assert!(replaced.layout_report()?.rect(&panel)?.height() > cell.height());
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
    let body = Text::runs(vec![
        "Start ".into(),
        TextRun::scripts("X").subscript("2"),
        " and enough words to wrap into several lines in a narrow panel ".into(),
        TextRun::Math(r"\frac{12}{34}".into()),
    ])
    .alt_text("panel body");
    let panel = TextPanel::new(formula.alt_text("panel title"), body)?;
    let canvas = Canvas::grid(3, 2)?
        .panel_span(1, 0, 2, 2, panel)?
        .name_panel(1, 0, "notes")?
        .column_header(0, 2, column)?
        .row_header(1, 2, row)?
        // A nonzero track distinguishes the public anchor from insertion order.
        .row_title(1, Text::new("Index").alt_text("row title"))?;
    let out = canvas.width(240).render()?;
    let svg = selectable(&out)?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let root = PanelPath::root();
    let notes = PanelPath::root().panel_named("notes");
    assert!(out.text_metrics(TextTarget::row_title(0)).is_err());
    assert!(out.text_metrics(TextTarget::column_header(1)).is_err());
    assert!(out.text_metrics(TextTarget::row_header(2)).is_err());
    assert!(out
        .text_metrics_in(&notes, TextTarget::row_header(1))
        .is_err());
    assert!(out
        .text_metrics_in(&root.clone().panel(1, 1), TextTarget::text_panel_body())
        .unwrap_err()
        .to_string()
        .contains("anchor (1, 0)"));
    for (alt, owner, target) in [
        ("columns", &root, TextTarget::column_header(0)),
        ("rows", &root, TextTarget::row_header(1)),
        ("row title", &root, TextTarget::row_title(1)),
        ("panel title", &notes, TextTarget::text_panel_title()),
        ("panel body", &notes, TextTarget::text_panel_body()),
    ] {
        let mut groups = doc
            .descendants()
            .filter(|n| n.attribute("aria-label") == Some(alt));
        let group = groups.next().unwrap();
        assert!(groups.next().is_none());
        let metrics = out.text_metrics_in(owner, target)?;
        let [start, end] = metrics.lines()[0].page_baseline().unwrap();
        if alt == "rows" {
            assert!((end.0 - start.0).abs() < 1e-9 && end.1 < start.1);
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
fn shared_and_local_axis_titles_belong_to_different_facet_scopes() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisOptions, AxisRef},
        elements::ViewTarget,
    };

    let x = heading()?.alt_text("measured ratio");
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
        .x_label(x);
    let out = plot.render()?;
    let title = TextTarget::axis_title(AxisRef::X);
    let shared = out.text_metrics(title.clone())?;
    let cell = out.text_metrics_in(&PanelPath::root().facet("A"), title.clone())?;
    assert_ne!(
        cell.lines()[0].page_baseline(),
        shared.lines()[0].page_baseline()
    );
    assert!(out
        .text_metrics_in(&PanelPath::root().facet("B"), title)
        .is_err());
    let svg = selectable(&out)?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    for (alt, title) in [("measured ratio", shared), ("cell A", cell)] {
        let run = doc
            .descendants()
            .find(|n| n.attribute("aria-label") == Some(alt))
            .unwrap()
            .descendants()
            .find(|n| n.has_tag_name("text"))
            .unwrap();
        let coord = |attr| run.attribute(attr).unwrap().parse::<f64>().unwrap();
        assert_eq!(
            title.lines()[0].page_baseline().unwrap()[0],
            (coord("x"), coord("y"))
        );
    }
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
