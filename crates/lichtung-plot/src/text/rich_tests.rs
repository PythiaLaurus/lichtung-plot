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
    canvas.preflight()?;
    assert!(canvas.get_recipe().is_err());
    Ok(())
}

#[test]
fn owner_diagnostics_keep_the_slot_run_path_and_formula_span() -> Result<()> {
    fn check(error: &Error, role: &str) {
        let diagnostic = error.diagnostic().unwrap();
        let DiagnosticKind::Parse { span, .. } = diagnostic.kind() else {
            panic!("expected a formula parse error, got {error}");
        };
        assert_eq!(
            (span.start(), span.end(), span.line(), span.column()),
            (3, 7, 1, 3)
        );
        assert_eq!(diagnostic.context().span(), Some(*span));
        assert!(diagnostic.message().contains(role), "{error}");
        assert!(diagnostic.message().contains("text run [1, 1]"), "{error}");
        if matches!(role, "canvas title" | "canvas subtitle" | "canvas caption") {
            assert!(diagnostic.message().contains("canvas prose"), "{error}");
        }
    }

    let bad = Text::runs(vec![
        "a".into(),
        TextRun::span(vec!["b".into(), TextRun::Math(r"α+\bad".into())]).alt_text("description"),
    ]);
    let valid = Text::math("x_2");
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 0.]),
    );
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, plot.clone())?;
    check(
        &TextPanel::new(bad.clone(), "").unwrap_err(),
        "text panel title",
    );
    check(
        &TextPanel::new("", bad.clone()).unwrap_err(),
        "text panel body",
    );
    for (result, role) in [
        (
            canvas.clone().column_header(0, 1, bad.clone()),
            "canvas column header",
        ),
        (
            canvas.clone().row_header(0, 1, bad.clone()),
            "canvas row header",
        ),
        (canvas.clone().row_title(0, bad.clone()), "canvas row title"),
    ] {
        check(&result.err().expect("invalid nested formula"), role);
    }
    for (owner, role) in [
        (canvas.clone().title(bad.clone()), "canvas title"),
        (canvas.clone().subtitle(bad.clone()), "canvas subtitle"),
        (canvas.clone().caption(bad.clone()), "canvas caption"),
        (
            canvas
                .title(valid.clone())
                .subtitle(valid.clone())
                .caption(bad.clone()),
            "canvas caption",
        ),
    ] {
        check(&owner.preflight().unwrap_err(), role);
        check(&owner.get_recipe().unwrap_err(), role);
    }

    let panel = plot
        .clone()
        .title(valid.clone())
        .caption(valid.clone())
        .y_label(bad);
    check(&panel.preflight().unwrap_err(), "y-axis title");
    check(&panel.get_recipe().unwrap_err(), "y-axis title");
    let nested = Canvas::grid(1, 1)?
        .panel(0, 0, panel.clone())?
        .title(valid.clone());
    check(&nested.preflight().unwrap_err(), "y-axis title");
    check(&nested.get_recipe().unwrap_err(), "y-axis title");
    let siblings = Canvas::grid(1, 2)?
        .panel(0, 0, plot.title(valid))?
        .panel(0, 1, panel)?;
    check(&siblings.preflight().unwrap_err(), "y-axis title");
    Ok(())
}

#[test]
fn html_paragraphs_separate_neighbours_and_map_breaks_to_actual_tags() -> Result<()> {
    for syntax in [TextSyntax::Html, TextSyntax::Markdown] {
        for (source, expected) in [
            ("X<p>A</p>Y", "X\nA\nY"),
            ("<p>A</p><b>B</b>", "A\nB"),
            ("<p>A</p>", "A"),
            ("<b></b><p>A</p><i></i>", "A"),
            ("<p>A</p><b></b><p>B</p>", "A\nB"),
            ("<p>A</p><p>B</p>", "A\nB"),
            ("X<p></p>Y", "X\n\nY"),
            ("<p>A</p><p></p><p>B</p>", "A\n\nB"),
            ("<p>A</p>\r\n<p>B</p>", "A\r\nB"),
            ("<p>A</p><br><br/><p>B</p>", "A\n\nB"),
            ("X<br><p>A</p><br>Y", "X\nA\nY"),
            ("<b>X<br></b><p>A</p><i><br>Y</i>", "X\nA\nY"),
        ] {
            let text = Text::from_markup(source, syntax)?;
            assert_eq!(text.as_str(), source);
            let projected = Text::runs(text.parts().to_vec());
            assert_eq!(projected.as_str(), expected, "{syntax:?}: {source:?}");
        }
        let raw = "水<P >α</P >β<p>γ</p><p>δ</p><br>";
        let text = Text::from_markup(raw, syntax)?;
        for (index, tag) in [
            (1, "<P >"),
            (3, "</P >"),
            (5, "<p>"),
            (7, "<p>"),
            (9, "<br>"),
        ] {
            assert_eq!(text.parts()[index].get_source(), Some("\n"));
            let span = text.get_character_span([index], 0).unwrap();
            assert_eq!(Some(span), text.get_markup_span([index]));
            assert_eq!(&raw[span.start()..span.end()], tag);
        }
        let raw = "<p>A</p>\r\n<p>B</p>";
        let text = Text::from_markup(raw, syntax)?;
        for byte in [0, 1] {
            let span = text.get_character_span([1], byte).unwrap();
            assert_eq!(span.start(), raw.find('\r').unwrap() + byte);
            assert_eq!(span.end(), span.start() + 1);
        }
    }
    Ok(())
}

#[test]
fn quoted_css_separators_preserve_family_names_and_following_diagnostic_offsets() -> Result<()> {
    for syntax in [TextSyntax::Html, TextSyntax::Markdown] {
        for (attribute, name) in [
            (r#"'font-family: "A; B"; color: #123'"#, "A; B"),
            (
                r#""font-family: '甲; 乙, 丙', serif; color: #123""#,
                "甲; 乙, 丙",
            ),
            ("'font-family: &quot;A; B&quot;; color: #123'", "A; B"),
            ("'font-family: &quot;水&#59; δ&quot;; color: #123'", "水; δ"),
        ] {
            let raw = format!("<span style={attribute}>foo</span>");
            let text = Text::from_markup(raw, syntax)?;
            let style = text.parts()[0].get_style().unwrap();
            assert_eq!(style.get_family().unwrap().families()[0].name(), Some(name));
            assert_eq!(style.get_color(), Some(Color::rgb(17, 34, 51)));
        }
        let raw = "前<span style='font-family: &quot;水; δ&quot;; 未知:bad; color:red'>x</span>";
        let Error::Data(error) = Text::from_markup(raw, syntax).unwrap_err() else {
            panic!()
        };
        let DiagnosticKind::Parse { span, .. } = error.kind() else {
            panic!()
        };
        assert_eq!(&raw[span.start()..span.end()], "未知:bad");
        assert_eq!(span.column(), raw[..span.start()].chars().count() + 1);
        assert!(Text::from_markup(
            r#"<span style='font-family:"A;B; color:red'>x</span>"#,
            syntax
        )
        .is_err());
    }
    Ok(())
}

#[test]
fn deep_run_owners_read_edit_compare_and_release_on_a_small_stack() -> Result<()> {
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| -> Result<()> {
            let nest = |leaf| (0..8_000).fold(leaf, |child, _| TextRun::span(vec![child]));
            let one = || nest(TextRun::Math("1".into()));
            let original = Text::runs(vec![one()]);
            assert_eq!(original.semantic_text()?, "1");
            assert_eq!(original.parts()[0].semantic_text()?, "1");
            assert_eq!(original, Text::runs(vec![one()]));

            let described = original.clone().alt_text("one");
            let display = described.clone().math_style(MathStyle::Display);
            assert_ne!(display, described);
            assert_eq!(display.get_alt_text(), Some("one"));
            let painted = described
                .clone()
                .replace_run([0], one().math_style(MathStyle::Display))?;
            assert_eq!(painted, display);
            let changed = painted.replace_run([0], nest(TextRun::Math("2".into())))?;
            assert_eq!(changed.semantic_text()?, "2");
            assert_eq!(described.semantic_text()?, "one");

            let macro_run = nest(TextRun::Math(r"\one".into())).alt_text("old");
            let bound = Text::runs(vec![macro_run])
                .alt_text("block")
                .math_macros([(r"\one", "1")])?;
            assert_eq!(bound.semantic_text()?, "1");
            assert_eq!(bound.parts()[0].get_alt_text(), None);
            assert!(format!("{bound:?}").contains(r"\\one"));

            // A moved-out public payload can outlive its original Text.
            let last = original.parts()[0].clone();
            drop(original);
            drop(described);
            let TextRun::Span(payload) = last else {
                panic!()
            };
            drop(payload);
            Ok(())
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn deep_scripts_read_in_logical_order_after_validating_covered_children() -> Result<()> {
    let deep = |leaf| (0..8_000).fold(leaf, |child: TextRun, _| TextRun::Superscript(child.into()));
    let scripts = TextRun::scripts(TextRun::from("base").alt_text("B"))
        .left_subscript(TextRun::from("left").alt_text("L"))
        .left_superscript("u")
        .subscript(TextRun::span(vec!["x".into(), "y".into()]).alt_text("R"))
        .superscript("v");
    let nested = deep(scripts);
    let expected = format!(
        "{}left_sub(L)left_sup(u)B_(R)^(v){}",
        "^(".repeat(8_000),
        ")".repeat(8_000)
    );
    assert_eq!(nested.semantic_text()?, expected);
    assert_eq!(Text::runs(vec![nested]).semantic_text()?, expected);

    let covered = deep(TextRun::Math(r"α+\bad".into())).alt_text("");
    for error in [
        covered.semantic_text().unwrap_err(),
        Text::runs(vec![covered])
            .alt_text("block")
            .semantic_text()
            .unwrap_err(),
    ] {
        assert_eq!(
            error
                .diagnostic()
                .unwrap()
                .context()
                .span()
                .unwrap()
                .start(),
            3
        );
    }
    Ok(())
}

#[test]
fn macro_changes_only_clear_descriptions_on_the_affected_branch() -> Result<()> {
    let bound = TextRun::Math(r"\v".into()).math_macros([(r"\v", "x")])?;
    let original = TextRun::span(vec![
        TextRun::scripts("A")
            .subscript(TextRun::Math(r"\v".into()))
            .alt_text("old"),
        TextRun::span(vec![bound]).alt_text("unchanged"),
    ])
    .alt_text("both");
    let updated = original.clone().math_macros([(r"\v", "x")])?;
    assert_eq!(updated.semantic_text()?, "A_(x)unchanged");
    assert_eq!(original.get_alt_text(), Some("both"));
    let bad = original.math_macros([(r"\v", r"\v")]).unwrap_err();
    assert!(bad.to_string().contains("[0, 0, 1]"));
    Ok(())
}

#[test]
fn cancellation_during_run_operations_keeps_the_original_readable() -> Result<()> {
    use crate::operation::{self, CancelToken, OperationOptions};
    let token = CancelToken::new();
    let text = Text::runs(vec![TextRun::span(vec![TextRun::Math("1".into())])]);
    operation::run(
        &OperationOptions::default().cancellation(token.clone()),
        || {
            token.cancel();
            assert!(matches!(text.semantic_text(), Err(Error::Cancelled)));
            assert!(matches!(
                text.parts()[0].semantic_text(),
                Err(Error::Cancelled)
            ));
            assert!(matches!(
                text.clone().math_macros([(r"\one", "1")]),
                Err(Error::Cancelled)
            ));
            assert!(matches!(
                text.clone().replace_run([0], "x".into()),
                Err(Error::Cancelled)
            ));
            Ok(())
        },
    )?;
    assert_eq!(text.semantic_text()?, "1");
    Ok(())
}
