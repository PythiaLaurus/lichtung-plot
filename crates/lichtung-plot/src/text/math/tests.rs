use super::{parse, parse_mathml, Class, Formula, Kind, Length, Level, Limits};
use crate::errors::{DiagnosticKind, TextSpan};
use crate::operation::{self, CancelToken, OperationOptions};
use crate::Error;

fn math(source: &str) -> Formula {
    parse(source, &[]).unwrap_or_else(|e| panic!("{source}: {e}"))
}

fn location(error: &Error, grammar: &str) -> TextSpan {
    let DiagnosticKind::Parse { syntax, span } = error.diagnostic().unwrap().kind() else {
        panic!("{error:?}");
    };
    assert_eq!(syntax, grammar);
    *span
}

fn atoms(tree: &Formula) -> Vec<(&str, Class)> {
    tree.nodes
        .iter()
        .filter_map(|node| match &node.kind {
            Kind::Atom { text, class } => Some((text.as_str(), *class)),
            _ => None,
        })
        .collect()
}

#[test]
fn command_errors_use_original_utf8_and_scalar_columns() {
    let source = "α +\n𝑥 🐝\\bad";
    let span = location(&parse(source, &[]).unwrap_err(), "math");
    assert_eq!(&source[span.start()..span.end()], r"\bad");
    assert_eq!((span.line(), span.column()), (2, 4));
}

#[test]
fn subtraction_does_not_turn_its_negative_operand_into_a_second_binary_operator() {
    let tree = math("x--2");
    assert_eq!(
        atoms(&tree),
        [
            ("x", Class::Variable),
            ("−", Class::Binary),
            ("−", Class::Unary),
            ("2", Class::Number),
        ]
    );
}

#[test]
fn explicit_limits_override_only_the_attached_operator() {
    let tree = math(r"\sum\nolimits\sum\int\limits");
    assert_eq!(
        atoms(&tree),
        [
            ("∑", Class::Operator(Limits::Side)),
            ("∑", Class::Operator(Limits::Display)),
            ("∫", Class::Operator(Limits::Always)),
        ]
    );
}

#[test]
fn combining_marks_belong_to_the_actual_script_base() {
    let source = "\\alpha\u{301}_i";
    let tree = math(source);
    let Kind::Row(row) = &tree.nodes[tree.root].kind else {
        panic!()
    };
    assert_eq!(row.len(), 1);
    let Kind::Scripts { base, .. } = tree.nodes[row[0]].kind else {
        panic!()
    };
    assert_eq!(&source[tree.nodes[base].span.clone()], "\\alpha\u{301}");
    assert_eq!(tree.linear().unwrap(), "α\u{301}_(i)");
}

#[test]
fn left_scripts_attach_to_the_following_base_even_after_another_term() {
    let tree = math(r"x+{}^2_1U^4_3");
    let scripts: Vec<_> = tree
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, Kind::Scripts { .. }))
        .map(|n| &tree.source[n.span.clone()])
        .collect();
    assert_eq!(scripts, [r"{}^2_1U^4_3"]);
    assert_eq!(tree.linear().unwrap(), "x+left_sub(1)left_sup(2)U_(3)^(4)");
}

#[test]
fn explicit_fraction_style_and_rule_survive_parsing() {
    let tree = math(r"\genfrac{[}{]}{.4pt}{2}{a}{b}");
    let options = tree
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            Kind::Fraction { options, .. } => Some(options),
            _ => None,
        })
        .unwrap();
    assert_eq!(options.level, Some(Level::Script));
    assert_eq!(options.rule, Some(Length::Pt(0.4)));
    assert_eq!(tree.linear().unwrap(), "[(a)/(b)]");
}

#[test]
fn column_limits_identify_the_actual_extra_separator() {
    let source = r"\begin{array}{lc}α&b\\d&e&f\end{array}";
    let span = location(&parse(source, &[]).unwrap_err(), "math");
    assert_eq!(span.start(), source.rfind('&').unwrap());
    assert_eq!(span.end(), span.start() + 1);
}

#[test]
fn macro_parameters_substitute_tokens_without_merging_control_words() {
    let macros = [(r"\f".into(), r"\alpha#2#1".into())];
    let source = r"\f xy";
    let tree = parse(source, &macros).unwrap();
    assert_eq!(tree.linear().unwrap(), "αyx");
    let arg = tree
        .tokens
        .iter()
        .find(|t| tree.spelling(t) == "y")
        .unwrap();
    assert_eq!(&source[arg.span.clone()], "y");
    let alpha = tree
        .tokens
        .iter()
        .find(|t| tree.spelling(t) == r"\alpha")
        .unwrap();
    assert_eq!(
        &source[tree.expansions[alpha.expansion.unwrap()].call.span.clone()],
        r"\f"
    );
}

#[test]
fn unused_indirect_macro_cycles_are_rejected_at_declaration() {
    let macros = [(r"\a".into(), r"\b".into()), (r"\b".into(), r"\a".into())];
    assert!(parse("x", &macros).is_err());
}

#[test]
fn a_second_subscript_cannot_replace_the_first() {
    let source = "α_i_j";
    let span = location(&parse(source, &[]).unwrap_err(), "math");
    assert_eq!(span.start(), source.rfind('_').unwrap());
}

#[test]
fn mathml_root_index_and_radicand_are_not_interchangeable() {
    let xml = parse_mathml("<mroot><mi>y</mi><mn>3</mn></mroot>").unwrap();
    assert_eq!(xml.linear().unwrap(), "root(3, y)");
}

#[test]
fn xml_scalar_mappings_do_not_count_markup_as_decoded_text() {
    let xml = parse_mathml("<mtext>α&amp;B\r\n<![CDATA[<&]]>c<!--x-->β</mtext>").unwrap();
    assert_eq!(xml.linear().unwrap(), "α&B\n<&cβ");
    assert_eq!(
        xml.tokens
            .iter()
            .map(|t| xml.spelling(t))
            .collect::<Vec<_>>(),
        ["α", "&amp;", "B", "\r\n", "<", "&", "c", "β"]
    );
}

#[test]
fn malformed_mathml_reports_original_locations() {
    let source = r#"<math><mi>α</mi><mi bad="x">y</mi></math>"#;
    let span = location(&parse_mathml(source).unwrap_err(), "mathml");
    assert_eq!(&source[span.start()..span.end()], r#"bad="x""#);
}

#[test]
fn operation_cancellation_survives_parsing_and_reading() {
    let token = CancelToken::new();
    let tree = math(r"\frac{a}{b}");
    let result = operation::run(
        &OperationOptions::default().cancellation(token.clone()),
        || {
            token.cancel();
            assert!(matches!(parse("x", &[]), Err(Error::Cancelled)));
            assert!(matches!(parse_mathml("<mi>x</mi>"), Err(Error::Cancelled)));
            tree.linear()
        },
    );
    assert!(matches!(result, Err(Error::Cancelled)));
}

#[test]
fn import_errors_rebase_formula_offsets_to_the_original_document() {
    use crate::{Text, TextSyntax};
    let source = "速度 $x_i$，\\$5\r\n测量 $α+\\bad$";
    let error = Text::from_markup(source, TextSyntax::Mathtext).unwrap_err();
    let span = location(&error, "mathtext");
    assert_eq!(&source[span.start()..span.end()], r"\bad");
    assert_eq!((span.line(), span.column()), (2, 7));
    assert!(error.to_string().contains("[3]"));
}

#[test]
fn mathml_direction_edit_detaches_markup_but_preserves_the_formula() -> crate::Result<()> {
    use crate::{
        MathDirection::{LeftToRight, RightToLeft},
        Text, TextSyntax,
    };
    let xml = r#"<math dir="rtl"><mi>a</mi><mo>&lt;</mo><mn>12</mn></math>"#;
    let text = Text::from_markup(xml, TextSyntax::Mathml)?.alt_text("less");
    assert_eq!(text.get_math_direction(), Some(RightToLeft));
    assert_eq!(
        text.clone().math_direction(RightToLeft).get_markup_source(),
        Some((TextSyntax::Mathml, xml))
    );
    let edited = text.clone().math_direction(LeftToRight);
    assert_eq!(edited.get_markup_source(), None);
    assert_eq!(edited.get_math_direction(), Some(LeftToRight));
    assert_eq!(edited.get_alt_text(), Some("less"));
    assert_eq!(edited.parts()[0].semantic_text()?, "a<12");
    Ok(())
}

#[test]
fn a_nested_row_cannot_change_the_whole_formulas_direction() {
    let xml = "<math><mi>α</mi><mrow dir='rtl'><mn>1</mn></mrow></math>";
    let span = location(&parse_mathml(xml).unwrap_err(), "mathml");
    assert_eq!(&xml[span.start()..span.end()], "dir='rtl'");
}

#[test]
fn mathml_leaf_survives_detachment_and_remains_a_formula() -> crate::Result<()> {
    use crate::{Text, TextSyntax};
    let xml = "<mfrac><mi>a</mi><mn>2</mn></mfrac>";
    let text = Text::from_markup(xml, TextSyntax::Mathml)?;
    let mixed = Text::from_markup("速度 $x$", TextSyntax::Mathtext)?
        .replace_run([1], text.parts()[0].clone())?;
    assert_eq!(mixed.get_markup_source(), None);
    assert_eq!(mixed.as_str(), format!("速度 {xml}"));
    assert_eq!(mixed.semantic_text()?, "速度 (a)/(2)");
    assert_eq!(mixed.parts()[1].get_syntax(), Some(TextSyntax::Mathml));
    Ok(())
}

#[test]
fn changing_local_macros_invalidates_the_old_reading_only_on_the_edited_copy() -> crate::Result<()>
{
    use crate::{Text, TextSyntax};
    let imported = Text::from_markup(r"rate $\alpha$", TextSyntax::Mathtext)?.alt_text("alpha");
    let redefined = imported.clone().math_macros([(r"\alpha", r"\beta")])?;
    assert_eq!(redefined.get_markup_source(), None);
    assert_eq!(redefined.semantic_text()?, "rate β");
    assert_eq!(imported.as_str(), r"rate $\alpha$");
    assert_eq!(imported.semantic_text()?, "alpha");
    Ok(())
}

#[test]
fn outer_description_replaces_the_entire_formula_span_once() -> crate::Result<()> {
    use crate::{Text, TextRun};
    let span = TextRun::span(vec![
        TextRun::Math(r"\frac{a}{b}".into()).alt_text("inner"),
        " units".into(),
    ])
    .alt_text("outer");
    assert_eq!(
        Text::runs(vec!["before ".into(), span, " after".into()]).semantic_text()?,
        "before outer after"
    );
    Ok(())
}

#[test]
fn a_break_opportunity_cannot_substitute_for_a_fraction_operand() {
    assert!(parse(r"\frac{a}{{\allowbreak}}", &[]).is_err());
    assert_eq!(
        math(r"\frac{a}{{\phantom{x}}}").linear().unwrap(),
        "(a)/(phantom(x))"
    );
}

#[test]
fn empty_mathml_text_can_fill_a_table_cell_but_not_a_denominator() {
    assert!(parse_mathml("<mfrac><mi>x</mi><mrow><mtext/></mrow></mfrac>").is_err());
    let xml = parse_mathml("<mtable><mtr><mtd/><mtd><mtext/></mtd></mtr></mtable>").unwrap();
    assert_eq!(xml.linear().unwrap(), "[, ]");
}

#[test]
fn middle_evaluation_scripts_and_outer_fence_scripts_have_distinct_bases() {
    // A middle can end a segment with its own script; a suffix after
    // the closing delimiter belongs to the whole fence.
    let source = r"\left. f(x)\middle|_{0}\right]^{2}";
    let tree = math(source);
    assert_eq!(tree.linear().unwrap(), "f(x)|_(0)]^(2)");
    let bases: Vec<_> = tree
        .nodes
        .iter()
        .filter_map(|node| match node.kind {
            Kind::Scripts { base, .. } => Some(&source[tree.nodes[base].span.clone()]),
            _ => None,
        })
        .collect();
    assert_eq!(bases, [r"\middle|", r"\left. f(x)\middle|_{0}\right]"]);
}
