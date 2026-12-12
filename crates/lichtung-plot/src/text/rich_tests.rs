use crate::{
    errors::DiagnosticKind,
    layout::TextPanel,
    text::{FontStyle, TextAlignment, TextLayout, TextWeight},
    Canvas, Color, Error, MathStyle, NumericValues, Plot, Result, Text, TextRun, TextRunKind,
    TextRunSize, TextRunStyle, TextSyntax, Theme,
};

#[test]
fn literal_formula_and_absence_have_distinct_declarations() {
    let literal = Text::new("$x_2$");
    let math = Text::math("$x_2$").math_style(MathStyle::Display);
    assert_ne!(literal, math);
    assert_eq!(literal.parts()[0].kind(), TextRunKind::Plain);
    assert_eq!(literal.parts()[0].get_syntax(), None);
    assert_eq!(math.as_str(), literal.as_str());
    assert_eq!(math.get_markup_source(), None);
    assert_eq!(math.parts()[0].get_syntax(), Some(TextSyntax::Math));
    assert_eq!(math.get_math_style(), Some(MathStyle::Display));
    assert_eq!(math.parts()[0].get_source(), Some("$x_2$"));
    let empty = Text::runs(vec![]);
    assert!(empty.is_provided());
    assert_ne!(empty, Text::UNSET);
    assert_ne!(empty, Text::new(""));
    assert_eq!(empty.as_str(), "");
    assert_eq!(Text::new("").alt_text("").get_alt_text(), Some(""));
}

#[test]
fn mathtext_segments_and_locations_survive_only_faithful_edits() -> Result<()> {
    let raw = "速率 $a$ \\$5\r\n$α+\\$x$";
    let original = Text::from_markup(raw, TextSyntax::Mathtext)?.alt_text("rate");
    let parts = original.parts();
    assert_eq!(parts.len(), 4);
    assert_eq!(parts[0].get_source(), Some("速率 "));
    assert_eq!(parts[1].get_syntax(), Some(TextSyntax::Math));
    assert_eq!(parts[2].get_source(), Some(" $5\r\n"));
    assert_eq!(parts[3].get_source(), Some("α+\\$x"));
    let dollar = original.get_character_span([2], 1).unwrap();
    assert_eq!(&raw[dollar.start()..dollar.end()], "\\$");
    let alpha = original.get_character_span([3], 0).unwrap();
    assert_eq!((alpha.line(), alpha.column()), (2, 2));
    assert_eq!(&raw[alpha.start()..alpha.end()], "α");
    assert!(original.get_character_span([3], 1).is_none());
    let block = original
        .clone()
        .layout(TextLayout::default())
        .replace_run([1], TextRun::Math("a".into()))?;
    assert_eq!(block.get_markup_source(), Some((TextSyntax::Mathtext, raw)));
    let painted = block.clone().replace_run(
        [1],
        parts[1]
            .clone()
            .style(TextRunStyle::default().color(Color::rgb(1, 2, 3))),
    )?;
    assert_eq!(painted.get_alt_text(), Some("rate"));
    assert_eq!(painted.get_markup_source(), None);
    assert!(painted.get_character_span([3], 0).is_none());
    assert_eq!(painted.parts()[3].get_source(), Some("α+\\$x"));
    let changed = block.replace_run([1], TextRun::Math("b".into()).alt_text("new"))?;
    assert_eq!(changed.as_str(), "速率 b $5\r\nα+\\$x");
    assert_eq!(changed.get_alt_text(), None);
    assert_eq!(changed.get_layout(), Some(&TextLayout::default()));
    assert_eq!(changed.parts()[1].get_alt_text(), Some("new"));
    assert_eq!(original.get_alt_text(), Some("rate"));
    assert_eq!(original.as_str(), raw);
    assert_eq!(original.get_character_span([3], 0), Some(alpha));
    Ok(())
}

#[test]
fn scripts_keep_real_slots_and_invalidate_only_dependent_descriptions() -> Result<()> {
    let ion = TextRun::scripts("U")
        .superscript("3+")
        .left_superscript("238")
        .left_subscript(TextRun::from("92").alt_text("protons"))
        .alt_text("uranium ion");
    let sample = Text::runs(vec![TextRun::span(vec![
        ion,
        TextRun::Subscript("n".into()),
    ])
    .alt_text("sample")])
    .alt_text("study");
    let root = &sample.parts()[0];
    assert_eq!(root.children()[0].children().len(), 4);
    assert!(root.children()[0].get_subscript().is_none());
    assert_eq!(sample.as_str(), "U922383+n");
    let replaced = sample
        .clone()
        .replace_run([0, 0, 3], TextRun::Math("q".into()).alt_text("charge"))?;
    let ion = &replaced.parts()[0].children()[0];
    assert_eq!(ion.get_superscript().unwrap().get_source(), Some("q"));
    assert_eq!(
        ion.get_superscript().unwrap().get_alt_text(),
        Some("charge")
    );
    assert_eq!(
        ion.get_left_subscript().unwrap().get_alt_text(),
        Some("protons")
    );
    assert!(ion.get_alt_text().is_none());
    assert!(replaced.parts()[0].get_alt_text().is_none());
    assert!(replaced.get_alt_text().is_none());
    let described = sample
        .clone()
        .replace_run([0, 0, 1], TextRun::from("92").clear_alt_text())?;
    assert!(described.get_alt_text().is_none());
    let restyled = sample.clone().replace_run(
        [0, 0, 1],
        root.children()[0].children()[1]
            .clone()
            .style(TextRunStyle::default().weight(TextWeight::Bold)),
    )?;
    assert_eq!(restyled.get_alt_text(), Some("study"));
    assert_eq!(
        restyled.parts()[0].children()[0].get_alt_text(),
        Some("uranium ion")
    );
    for path in [vec![], vec![0, 0, 4], vec![0, 1, 0, 0], vec![1]] {
        let error = sample
            .clone()
            .replace_run(&path, TextRun::from("x"))
            .unwrap_err();
        assert!(error.to_string().contains(&format!("{path:?}")));
    }
    let invalid = TextRun::span(vec!["valid".into(), "bad\tcontrol".into()]);
    let error = sample.clone().replace_run([0, 1], invalid).unwrap_err();
    assert!(error.to_string().contains("[0, 1, 1]"));
    assert_eq!(sample.as_str(), "U922383+n");
    Ok(())
}

#[test]
fn html_maps_entities_and_nested_scripts_to_original_bytes() -> Result<()> {
    let raw = concat!(
        "<p><span style=\"font-size: 120%; color:#12345680; ",
        "font-family: &quot;A, B&quot;, serif\" lang='zh-Hans'>",
        "水&amp;α<sub><i>2</i></sub></span><br/>x</p><p>z</p>"
    );
    let text = Text::from_markup(raw, TextSyntax::Html)?;
    let span = &text.parts()[0].children()[0];
    let style = span.get_style().unwrap();
    assert_eq!(style.get_language(), Some("zh-Hans"));
    assert_eq!(style.get_font_size(), Some(TextRunSize::Em(1.2)));
    assert_eq!(style.get_color(), Some(Color::hex("#12345680")?));
    assert_eq!(style.get_family().unwrap().families().len(), 2);
    assert_eq!(span.children()[0].get_source(), Some("水&α"));
    assert_eq!(span.children()[1].kind(), TextRunKind::Subscript);
    assert_eq!(
        span.children()[1].children()[0]
            .get_style()
            .unwrap()
            .get_font_style(),
        Some(FontStyle::Italic)
    );
    for (at, expected) in [(0, "水"), (3, "&amp;"), (4, "α")] {
        let source = text.get_character_span([0, 0, 0], at).unwrap();
        assert_eq!(&raw[source.start()..source.end()], expected);
    }
    let old = text.get_markup_span([0, 0, 1]).unwrap();
    assert_eq!(&raw[old.start()..old.end()], "<sub><i>2</i></sub>");
    let edited = text.replace_run([0, 0, 1, 0, 0], "3".into())?;
    assert_eq!(edited.as_str(), "水&α3\nx\nz");
    assert_eq!(edited.get_markup_span([0, 0, 0]), None);
    Ok(())
}

#[test]
fn markdown_strong_emphasis_code_and_exact_breaks() -> Result<()> {
    let raw = "**α *β*** &amp; `x\r\ny`  \r\nH~2~O x^3^\r\n\r\n<span style='color: red'>z</span>";
    let t = Text::from_markup(raw, TextSyntax::Markdown)?;
    let strong = &t.parts()[0];
    assert_eq!(
        strong.get_style().unwrap().get_weight(),
        Some(TextWeight::Bold)
    );
    assert_eq!(
        strong.children()[1].get_style().unwrap().get_font_style(),
        Some(FontStyle::Italic)
    );
    let code = t
        .parts()
        .iter()
        .find(|r| r.get_source() == Some("x\r\ny"))
        .unwrap();
    assert!(code.get_style().unwrap().get_family().is_some());
    assert!(t.parts().iter().any(|r| matches!(r, TextRun::Subscript(_))));
    assert!(t
        .parts()
        .iter()
        .any(|r| matches!(r, TextRun::Superscript(_))));
    assert_eq!(
        t.parts().last().unwrap().get_style().unwrap().get_color(),
        Some(Color::rgb(255, 0, 0))
    );
    let entity = t
        .parts()
        .iter()
        .position(|r| r.get_source() == Some("&"))
        .unwrap();
    let range = t.get_character_span([entity], 0).unwrap();
    assert_eq!(&raw[range.start()..range.end()], "&amp;");
    assert_eq!(
        t.replace_run([0], "ok".into())?.as_str(),
        "ok & x\r\ny\r\nH2O x3\r\n\r\nz"
    );
    Ok(())
}

#[test]
fn escaped_markdown_punctuation_and_multi_scalar_entities_keep_source_ranges() -> Result<()> {
    let raw = r"α\*x &NotEqualTilde;";
    let t = Text::from_markup(raw, TextSyntax::Markdown)?;
    let star = t.get_character_span([1], 0).unwrap();
    assert_eq!(&raw[star.start()..star.end()], r"\*");
    let last = t.parts().len() - 1;
    let entity = t.get_character_span([last], 0).unwrap();
    assert_eq!(&raw[entity.start()..entity.end()], "&NotEqualTilde;");
    assert_eq!(t.get_character_span([last], "≂".len()), Some(entity));
    Ok(())
}

#[test]
fn unsupported_markup_reports_actual_utf8_ranges() {
    for (syntax, source, expected) in [
        (TextSyntax::Mathtext, "α\r\n水 $x", "$"),
        (TextSyntax::Html, "α<b>z</i>", "</i>"),
        (TextSyntax::Html, "α<b>z", "<b>"),
        (TextSyntax::Html, "α<script>alert()</script>", "<script>"),
        (
            TextSyntax::Html,
            "α<span style='color:red; background:url(x)'>z</span>",
            "background:url(x)",
        ),
        (
            TextSyntax::Html,
            "α<span onclick='run()'>z</span>",
            "onclick",
        ),
        (TextSyntax::Html, "α&bogus;", "&bogus;"),
        (
            TextSyntax::Html,
            "α<span style='font-family:&quot;水&quot;;font-size:0em'>x</span>",
            "font-size:0em",
        ),
        (
            TextSyntax::Markdown,
            "α [link](javascript:run)",
            "[link](javascript:run)",
        ),
        (TextSyntax::Markdown, "α <iframe>x</iframe>", "<iframe>"),
    ] {
        let Error::Data(d) = Text::from_markup(source, syntax).unwrap_err() else {
            panic!()
        };
        let DiagnosticKind::Parse { syntax: name, span } = d.kind() else {
            panic!()
        };
        assert_eq!(name, syntax.as_str());
        assert_eq!(&source[span.start()..span.end()], expected);
        if syntax == TextSyntax::Mathtext {
            assert_eq!((span.line(), span.column()), (2, 3));
        }
    }
}

#[test]
fn run_style_validates_and_distinguishes_absent_and_explicit_values() -> Result<()> {
    let style = TextRunStyle::default()
        .font_size(12.0)?
        .offset(2.0, -0.5)?
        .features([("liga", 0), ("kern", 1)])?
        .underline(false)
        .strikethrough(true);
    assert_eq!(style.get_font_size(), Some(TextRunSize::Px(12.0)));
    assert_eq!(style.get_offset(), Some((2.0, -0.5)));
    assert_eq!(style.get_underline(), Some(false));
    assert_eq!(style.get_features().unwrap()[1], ("kern".into(), 1));
    assert!(style.clone().relative_size(f64::NAN).is_err());
    assert!(style.clone().offset(0.0, f64::INFINITY).is_err());
    assert!(style.clone().language("x y").is_err());
    assert!(style.features([("bad", 0)]).is_err());
    Ok(())
}

#[test]
fn annotation_and_numeric_owners_do_not_serialize_the_source_view() -> Result<()> {
    use crate::{
        coordinates::DataAreaCorner, elements::PlotTextAnnotation, formatting::NumericExplanation,
        NumericFormat,
    };
    let text = Text::math("x_2");
    let note = PlotTextAnnotation::new(DataAreaCorner::TopLeft, text.clone())?;
    assert_eq!(note.text(), "x_2");
    assert_eq!(note.get_text(), &text);
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 0.]),
    );
    let annotated = plot.clone().text_annotation(note);
    assert!(annotated.preflight().is_err());
    assert!(annotated.get_recipe().is_err());
    let explanation = NumericExplanation::text(text.clone());
    assert_eq!(explanation.get_text(), Some(&text));
    let plot = plot.x_tick_format(NumericFormat::default().explanation(explanation));
    assert!(plot.get_recipe().is_err());
    Ok(())
}

#[test]
fn real_owner_slots_retain_trees_and_refuse_lossy_string_consumers() -> Result<()> {
    let title = Text::runs(vec![
        TextRun::Plain("H".into()),
        TextRun::Subscript("2".into()),
        TextRun::Plain("O".into()),
    ])
    .alt_text("water");
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 0.]),
    );
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    assert_eq!(plot.get_title(), None);
    let plot = plot
        .title_alignment(TextAlignment::End)
        .title(Text::new("old").style(style.clone()))
        .title(title.clone())
        .x_label(Text::math("x"))
        .caption(Text::runs(vec![]));
    let stored = title
        .clone()
        .style(style.clone())
        .alignment(TextAlignment::End);
    assert_eq!(plot.get_title(), Some(&stored));
    assert_eq!(plot.get_x_label(), Some(&Text::math("x")));
    assert_eq!(plot.get_caption(), Some(&Text::runs(vec![])));
    assert_eq!(plot.get_title().unwrap().try_copy()?, stored);
    assert!(plot.preflight().is_err());
    assert!(plot.get_recipe().is_err());
    let updated = plot.title(Text::new("").layout(TextLayout::default()));
    assert_eq!(
        updated.get_title(),
        Some(&Text::new("").style(style).layout(TextLayout::default()))
    );
    let panel = TextPanel::new(title.clone(), "body")?;
    assert_eq!(panel.title(), "H2O");
    assert_eq!(panel.get_title(), &title);
    let placement = crate::composition::Placement::at(&panel, (0.0, 0.0))?;
    assert!(placement.get_recipe().is_err());
    let canvas = Canvas::grid(1, 1)?
        .panel(0, 0, panel)?
        .column_header(0, 1, title.clone())?
        .title(title.clone());
    assert_eq!(canvas.get_column_header(0), Some(&title));
    assert_eq!(canvas.get_title(), Some(&title));
    assert!(canvas.preflight().is_err());
    assert!(canvas.get_recipe().is_err());
    Ok(())
}
