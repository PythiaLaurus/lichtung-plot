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
