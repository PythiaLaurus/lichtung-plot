use crate::{
    errors::DiagnosticKind,
    text::{FontStyle, TextWeight},
    Canvas, Error, NumericValues, Plot, Result, Text, TextRun, TextRunStyle, TextSyntax,
};

#[test]
fn literal_formula_and_absence_have_distinct_declarations() {
    let literal = Text::new("$x_2$");
    let math = Text::math("$x_2$");
    assert_eq!(math.as_str(), literal.as_str());
    assert_ne!(literal, math);
    assert_eq!(literal.semantic_text().unwrap(), "$x_2$");
    assert!(math.semantic_text().is_err());
    let empty = Text::runs(vec![]);
    assert!(empty.is_provided());
    assert_ne!(empty, Text::UNSET);
    assert_ne!(empty, Text::new(""));
    assert_eq!(empty.as_str(), "");
}

#[test]
fn changing_mathtext_detaches_original_offsets_only_on_the_edited_copy() -> Result<()> {
    let raw = "速率 \\$5\r\n$α$";
    let original = Text::from_markup(raw, TextSyntax::Mathtext)?.alt_text("rate");
    let span = original.get_character_span([1], 0).unwrap();
    assert_eq!(&raw[span.start()..span.end()], "α");
    assert_eq!((span.line(), span.column()), (2, 2));
    let edited = original
        .clone()
        .replace_run([1], TextRun::Math("b".into()))?;
    assert_eq!(edited.as_str(), "速率 $5\r\nb");
    assert!(edited.get_character_span([1], 0).is_none());
    assert!(edited.get_markup_source().is_none());
    assert!(edited.get_alt_text().is_none());
    assert_eq!(original.get_character_span([1], 0), Some(span));
    Ok(())
}

#[test]
fn scripts_keep_real_slots_and_invalidate_only_dependent_descriptions() -> Result<()> {
    let ion = TextRun::scripts("U")
        .left_subscript(TextRun::from("92").alt_text("protons"))
        .superscript("3+")
        .alt_text("ion");
    let updated = Text::runs(vec![ion])
        .alt_text("study")
        .replace_run([0, 2], TextRun::from("4+"))?;
    let ion = &updated.parts()[0];
    assert_eq!(ion.get_superscript().unwrap().get_source(), Some("4+"));
    assert!(ion.get_subscript().is_none());
    assert_eq!(
        ion.get_left_subscript().unwrap().get_alt_text(),
        Some("protons")
    );
    assert!(ion.get_alt_text().is_none());
    assert!(updated.get_alt_text().is_none());
    Ok(())
}

#[test]
fn html_maps_entities_and_nested_scripts_to_original_bytes() -> Result<()> {
    let raw = "<p>水&amp;α<sub><i>2</i></sub></p>";
    let text = Text::from_markup(raw, TextSyntax::Html)?;
    let amp = text.get_character_span([0, 0], "水".len()).unwrap();
    assert_eq!(&raw[amp.start()..amp.end()], "&amp;");
    let sub = text.get_markup_span([0, 1]).unwrap();
    assert_eq!(&raw[sub.start()..sub.end()], "<sub><i>2</i></sub>");
    Ok(())
}

#[test]
fn adjacent_markdown_delimiters_close_the_inner_style_first() -> Result<()> {
    let text = Text::from_markup("**α *β*** γ", TextSyntax::Markdown)?;
    let strong = &text.parts()[0];
    assert_eq!(
        strong.get_style().unwrap().get_weight(),
        Some(TextWeight::Bold)
    );
    let inner = &strong.children()[1];
    assert_eq!(
        inner.get_style().unwrap().get_font_style(),
        Some(FontStyle::Italic)
    );
    assert_eq!(text.parts()[1].get_source(), Some(" γ"));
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
        (TextSyntax::Html, "α<script>alert()</script>", "<script>"),
        (
            TextSyntax::Markdown,
            "α [link](javascript:run)",
            "[link](javascript:run)",
        ),
    ] {
        let error = Text::from_markup(source, syntax).unwrap_err();
        let DiagnosticKind::Parse { syntax: name, span } = error.diagnostic().unwrap().kind()
        else {
            panic!("expected a markup error: {error}");
        };
        assert_eq!(name, syntax.as_str());
        assert_eq!(&source[span.start()..span.end()], expected);
    }
}

#[test]
fn invalid_run_metrics_and_shaping_requests_are_rejected() {
    let style = TextRunStyle::default();
    assert!(style.clone().relative_size(f64::NAN).is_err());
    assert!(style.clone().offset(0.0, f64::INFINITY).is_err());
    assert!(style.clone().language("x y").is_err());
    assert!(style.features([("bad", 0)]).is_err());
}

#[test]
fn static_numeric_explanation_retains_its_formula_after_rebinding() -> Result<()> {
    use crate::{
        formatting::{NumericExplanation, NumericTarget},
        recipe::{Bindings, RecipeFigure},
        NumericFormat,
    };
    let format = NumericFormat::default().explanation(NumericExplanation::text(Text::math("x_2")));
    let x = NumericValues::new("x", [0., 1.]);
    let y = NumericValues::new("y", [1., 0.]);
    let plot = Plot::scatter(x.clone(), y.clone()).x_tick_format(format.clone());
    let bindings = Bindings::new().bind("x", x)?.bind("y", y)?;
    let RecipeFigure::Scatter(rebuilt) = plot.get_recipe()?.build_with(&bindings)? else {
        panic!("expected scatter")
    };
    assert_eq!(
        rebuilt.get_numeric_format(NumericTarget::X_TICK)?,
        Some(&format)
    );
    Ok(())
}

#[test]
fn a_valid_title_cannot_mask_a_nested_formula_error_in_the_caption() -> Result<()> {
    let bad = Text::runs(vec![
        "a".into(),
        TextRun::span(vec!["b".into(), TextRun::Math(r"α+\bad".into())]).alt_text("description"),
    ]);
    let owner = Canvas::grid(1, 1)?.title(Text::math("x_2")).caption(bad);
    let error = owner.get_recipe().unwrap_err();
    let diagnostic = error.diagnostic().unwrap();
    let DiagnosticKind::Parse { span, .. } = diagnostic.kind() else {
        panic!("expected a formula error: {error}");
    };
    assert_eq!((span.start(), span.end()), (3, 7));
    assert_eq!(diagnostic.context().span(), Some(*span));
    assert!(diagnostic.message().contains("canvas caption"));
    assert!(diagnostic.message().contains("text run [1, 1]"));
    Ok(())
}

#[test]
fn an_explicit_break_between_html_paragraphs_is_not_doubled() -> Result<()> {
    let raw = "<p>A</p>\r\n<p>B</p>";
    let text = Text::from_markup(raw, TextSyntax::Html)?;
    assert_eq!(Text::runs(text.parts().to_vec()).as_str(), "A\r\nB");
    let lf = text.get_character_span([1], 1).unwrap();
    assert_eq!(&raw[lf.start()..lf.end()], "\n");
    Ok(())
}

#[test]
fn quoted_css_separators_cannot_shift_the_next_property_error() {
    let raw = "前<span style='font-family: &quot;水; δ&quot;; 未知:bad; color:red'>x</span>";
    let error = Text::from_markup(raw, TextSyntax::Markdown).unwrap_err();
    let DiagnosticKind::Parse { span, .. } = error.diagnostic().unwrap().kind() else {
        panic!("expected a style error: {error}");
    };
    assert_eq!(&raw[span.start()..span.end()], "未知:bad");
    assert_eq!(span.column(), raw[..span.start()].chars().count() + 1);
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
fn cancelling_a_nested_run_replacement_keeps_the_original_readable() -> Result<()> {
    use crate::operation::{self, CancelToken, OperationOptions};
    let token = CancelToken::new();
    let text = Text::runs(vec![TextRun::span(vec![TextRun::Math("1".into())])]);
    operation::run(
        &OperationOptions::default().cancellation(token.clone()),
        || {
            token.cancel();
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
