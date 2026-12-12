//! Root titles use the selected display, never the declaration's string view.
use lichtung_plot::{
    kind,
    layout::FacetSpec,
    output::Format,
    text::{
        FontFamily, FontStack, TextBounds, TextElision, TextEllipsis, TextFailure, TextFit,
        TextLayout, TextOverflow, TextRotation, TextVisibility, TextWeight,
    },
    theme::TextTheme,
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result, Text, TextRun,
    TextRunStyle, TextSyntax, Theme,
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
fn fractions_and_scripts_reach_each_root_and_replay_in_logical_order() -> Result<()> {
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
    let matrix = Plot::matrix(vec![
        NumericValues::new("a", [1., 2., 3., 4.]),
        NumericValues::new("b", [2., 4., 1., 3.]),
    ]);
    for plot in [scatter().erase(), facet.erase(), matrix.erase()] {
        let plot = plot
            .title(title.clone())
            .subtitle(subtitle.clone())
            .caption(caption.clone());
        assert!(plot.get_recipe().is_err());
        plot.preflight()?;
        let output = plot.render()?;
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
    let canvas = Canvas::grid(1, 2)?
        .panel(0, 0, scatter().title(left))?
        .panel(0, 1, scatter().title(right))?
        .title(heading()?)
        .subtitle(Text::new("TEST").alt_text("third"))
        .caption(Text::from_markup("<span>Source</span>", TextSyntax::Html)?);
    assert!(canvas.get_recipe().is_err());
    canvas.preflight()?;
    let out = canvas.render()?;
    let svg = selectable(&out)?;
    assert!(!svg.contains("&lt;span"));
    for alt in ["first", "second", "third", "yield ratio", "Source"] {
        assert_eq!(svg.matches(&format!("aria-label=\"{alt}\"")).count(), 1);
    }
    let doc = roxmltree::Document::parse(&svg).unwrap();
    for (color, size) in [("#077B14", "28"), ("#C90E41", "16")] {
        let run = doc
            .descendants()
            .find(|n| n.has_tag_name("text") && n.attribute("fill") == Some(color))
            .unwrap();
        assert_eq!(run.text(), Some("TEST"));
        assert_eq!(run.attribute("font-size"), Some(size));
    }
    let pixels = out.pixels()?;
    for color in [[7, 123, 20], [201, 14, 65]] {
        assert!(pixels
            .as_bytes()
            .chunks_exact(4)
            .any(|rgba| rgba[..3] == color));
    }
    let mut stream = Vec::new();
    out.write_to(&mut stream, Format::svg().preserve_text(true))?;
    assert_eq!(stream, svg.as_bytes());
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
    assert_eq!(
        runs.iter()
            .filter(|n| n.text() == Some("A") && n.attribute("font-size") == Some("12"))
            .count(),
        2
    );
    assert!(runs.iter().any(|n| n.text() == Some("MMMMMMMMMMMMMM")
        && n.attribute("font-size").unwrap().parse::<f64>().unwrap() < 12.));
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
fn only_visible_real_sources_require_fonts_and_unwired_slots_still_refuse() -> Result<()> {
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
    assert!(plot
        .x_label(heading()?)
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("x-axis title"));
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
    let panel = TextPanel::new(formula.alt_text("panel title"), body.clone())?;
    assert_eq!(panel.get_body(), &body);
    let canvas = Canvas::grid(2, 2)?
        .panel_span(0, 0, 2, 2, panel)?
        .column_header(0, 2, column.clone())?
        .row_header(0, 2, row.clone())?
        .row_title(0, row_title.clone())?;
    assert_eq!(canvas.get_column_header(0), Some(&column));
    assert_eq!(canvas.get_row_header(0), Some(&row));
    assert_eq!(canvas.get_row_title(0), Some(&row_title));
    assert!(canvas.get_recipe().is_err());
    let wide = canvas.render()?;
    let narrow = canvas.width(240);
    narrow.preflight()?;
    let out = narrow.render()?;
    assert!(out.height() > wide.height());
    let svg = selectable(&out)?;
    assert!(!svg.contains(r"\frac") && !svg.contains('\u{fffc}'));
    let doc = roxmltree::Document::parse(&svg).unwrap();
    for (alt, expected) in [
        ("columns", "Yield 1234"),
        ("rows", "Yield 1234"),
        ("row title", "Index"),
        ("panel title", "Yield 1234"),
        ("panel body", "Start X2"),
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
        if alt == "rows" {
            assert!(group.descendants().any(|n| n.has_tag_name("rect")
                && n.attribute("transform")
                    .is_some_and(|t| t.starts_with("rotate(-90,"))));
        }
    }
    let outline = out.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&outline).unwrap()).unwrap();
    assert!(!doc.descendants().any(|n| n.has_tag_name("text")));
    assert_eq!(
        doc.descendants()
            .filter(|n| n.has_tag_name("rect") && n.attribute("fill") == Some("#034CCE"))
            .count(),
        3
    );
    assert!(!out.pixels()?.as_bytes().is_empty());
    Ok(())
}

#[test]
fn panel_rows_refit_at_assigned_height_and_clip_the_rotated_display() -> Result<()> {
    use lichtung_plot::{layout::TextPanel, text::TextAlignment};

    let clipped = heading()?.layout(
        TextLayout::default()
            .alignment(TextAlignment::End)
            .rotation(TextRotation::degrees(30.)?)
            .bounds(TextBounds::new(Some(24.), None, None)?)
            .overflow(TextOverflow::clip()),
    );
    let body = Text::runs(vec![
        "Value ".into(),
        TextRun::Math(r"\frac{12}{34}".into()),
        "\nNext\nLast".into(),
    ])
    .alt_text("readings")
    .style(
        Theme::publication()
            .typography()
            .get_composition()
            .get_body()
            .clone()
            .font_size(32.)?,
    )
    .layout(TextLayout::default().fit(TextFit::shrink_to(6.)?));
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, TextPanel::new(clipped, body)?)?;
    let out = canvas.size(360, 170).render()?;
    let svg = selectable(&out)?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let value = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("Value "))
        .unwrap();
    assert!(
        value
            .attribute("font-size")
            .unwrap()
            .parse::<f64>()
            .unwrap()
            < 32.
    );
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
    assert!(svg.contains("aria-label=\"readings\"") && !svg.contains(r"\frac"));
    Ok(())
}

#[test]
fn composition_reuses_canvas_text_and_refuses_lossy_nested_recipes() -> Result<()> {
    use lichtung_plot::{
        composition::{CompositionPlan, Placement},
        layout::TextPanel,
    };

    let panel = TextPanel::new("$x_2$", heading()?)?;
    let nested = Canvas::grid(1, 1)?
        .reserve(0, 0, (300., 200.))?
        .panel_placement(Placement::in_slot(&panel, 0, 0)?)?;
    assert!(nested.get_recipe().is_err());
    let plan = CompositionPlan::new(&nested, [])?;
    assert!(plan.get_recipe().is_err());
    let composed = plan.compose()?;
    let svg = selectable(composed.output())?;
    assert!(svg.contains("$x_2$") && svg.contains("aria-label=\"yield ratio\""));
    let header = Canvas::grid(1, 1)?
        .reserve(0, 0, (140., 90.))?
        .row_header(0, 1, heading()?)?;
    let plan = CompositionPlan::new(
        TextPanel::new("A", "B")?,
        [Placement::at(header, (0., 0.))?],
    )?;
    assert!(plan.get_recipe().is_err());
    let composed = plan.compose()?;
    assert!(selectable(composed.output())?.contains("aria-label=\"yield ratio\""));
    Ok(())
}

#[test]
fn panel_font_admission_follows_visible_runs_and_real_metric_probes() -> Result<()> {
    use lichtung_plot::layout::TextPanel;

    let missing = FontStack::new([FontFamily::named("Missing panel span")?])?;
    let native = Theme::publication()
        .typography()
        .get_composition()
        .get_body()
        .get_stack()
        .clone();
    let missing_style = TextTheme::new(
        missing.clone(),
        Color::rgb(1, 2, 3),
        18.,
        TextWeight::Normal,
        1.2,
    )?;
    let unused = Text::runs(vec![
        TextRun::from("Unread").style(TextRunStyle::default().family(missing))
    ])
    .style(missing_style.clone());
    let visible = Text::runs(vec![
        TextRun::from("Readable").style(TextRunStyle::default().family(native))
    ])
    .style(missing_style);
    let hidden = unused
        .clone()
        .layout(TextLayout::default().visibility(TextVisibility::hidden()));
    let base = Canvas::grid(1, 1)?.column_header(0, 1, hidden.clone())?;
    let good = base
        .clone()
        .panel(0, 0, TextPanel::new(hidden, visible.clone())?)?;
    let svg = selectable(&good.render()?)?;
    assert!(svg.contains("Readable") && !svg.contains("Unread"));
    let bad = base.panel(0, 0, TextPanel::new(visible, unused)?)?;
    assert!(bad
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("Missing panel span"));
    Ok(())
}

#[test]
fn row_title_fit_and_column_elision_use_the_authored_header_runs() -> Result<()> {
    let header = Text::runs(vec![
        TextRun::from("A").style(
            TextRunStyle::default()
                .font_size(10.)?
                .color(Color::rgb(1, 23, 45)),
        ),
        "MMMMMMMMMMMMMMMM".into(),
    ]);
    let fit = header
        .clone()
        .alt_text("fitted")
        .layout(TextLayout::default().fit(TextFit::shrink_to(4.)?));
    let ellipsis = header
        .alt_text("abbreviated")
        .layout(TextLayout::default().overflow(TextOverflow::ellipsis(
            TextEllipsis::new(TextElision::End).marker("!"),
            TextFailure::Error,
        )));
    let canvas = Canvas::grid(1, 1)?
        .reserve(0, 0, (40., 80.))?
        .column_header(0, 1, ellipsis)?
        .row_title(0, fit)?
        .width(166);
    let svg = selectable(&canvas.render()?)?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    for (name, marked) in [("fitted", false), ("abbreviated", true)] {
        let group = doc
            .descendants()
            .find(|n| n.attribute("aria-label") == Some(name))
            .unwrap();
        let mut runs = group.descendants().filter(|n| n.has_tag_name("text"));
        let fixed = runs.next().unwrap();
        assert_eq!(fixed.attribute("fill"), Some("#01172D"));
        assert_eq!(fixed.attribute("font-size"), Some("10"));
        let tail: String = runs.filter_map(|n| n.text()).collect();
        if marked {
            assert!(tail.ends_with('!'));
        } else {
            assert_eq!(tail, "MMMMMMMMMMMMMMMM");
        }
    }
    Ok(())
}
