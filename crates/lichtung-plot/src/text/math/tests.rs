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
fn operators_text_and_whitespace_have_distinct_semantics() {
    let tree = math(
        r"-x - -2 \sin \alpha \to \operatorname{rank}\text{a-b c}\,\!\hspace{.5}\hspace{-3mu}\hspace{2pt}\hspace{3bp}",
    );
    assert_eq!(
        atoms(&tree),
        [
            ("−", Class::Unary),
            ("x", Class::Variable),
            ("−", Class::Binary),
            ("−", Class::Unary),
            ("2", Class::Number),
            ("sin", Class::Function(Limits::Side)),
            ("α", Class::Variable),
            ("→", Class::Relation),
            ("rank", Class::Function(Limits::Side)),
            ("a-b c", Class::Text)
        ]
    );
    let spaces: Vec<_> = tree
        .nodes
        .iter()
        .filter_map(|n| {
            if let Kind::Space(s) = n.kind {
                Some(s)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        spaces,
        [
            Length::Mu(3.),
            Length::Mu(-3.),
            Length::Em(0.5),
            Length::Mu(-3.),
            Length::Pt(2.),
            Length::Bp(3.)
        ]
    );
    assert_eq!(
        math(r"\forall x\in A\cup B\Rightarrow x\notin\emptyset\;\$\%\#\&\_\{\}")
            .linear()
            .unwrap(),
        "∀x∈A∪B⇒x∉∅$%#&_{}"
    );
}

#[test]
fn scripts_share_a_base_and_limits_are_semantic() {
    let tree = math(r"{}_{92}^{238}U_i^{n_j}");
    assert_eq!(
        tree.linear().unwrap(),
        "left_sub(92)left_sup(238)U_(i)^(n_(j))"
    );
    assert_eq!(
        math(r"f''_i+\prescript{2}{1}{X}").linear().unwrap(),
        "f_(i)^(′′)+left_sub(1)left_sup(2)X"
    );
    let ops = math(r"\sum\prod\nolimits\lim\int\oint\limits");
    assert_eq!(
        atoms(&ops),
        [
            ("∑", Class::Operator(Limits::Display)),
            ("∏", Class::Operator(Limits::Side)),
            ("lim", Class::Function(Limits::Display)),
            ("∫", Class::Operator(Limits::Side)),
            ("∮", Class::Operator(Limits::Always)),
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
    for source in [r"x+{}^2_1U^4_3", r"x+\prescript{2}{1}{U}_3^4"] {
        let tree = math(source);
        let scripts: Vec<_> = tree
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, Kind::Scripts { .. }))
            .collect();
        assert_eq!(scripts.len(), 1);
        assert_eq!(&tree.source[scripts[0].span.clone()], &source[2..]);
        assert_eq!(tree.linear().unwrap(), "x+left_sub(1)left_sup(2)U_(3)^(4)");
    }
    assert_eq!(
        math(r"\prescript{2}{}{X}").linear().unwrap(),
        "left_sup(2)X"
    );
    for source in [
        r"\prescript{}{}{X}",
        r"\prescript{a}{b}{}",
        "x+{}_1",
        "_1^2^3X",
    ] {
        assert!(parse(source, &[]).is_err(), "{source}");
    }
}

#[test]
fn fractions_fences_and_radicals_preserve_operands_and_requested_rules() {
    let source =
        r"\left.\frac{\Delta x}{\sqrt[3]{1+t^2}}\middle|\genfrac{[}{]}{.4pt}{2}{a}{b}\right\rangle";
    let tree = math(source);
    assert_eq!(tree.source.as_ref(), source);
    let fraction = tree
        .nodes
        .iter()
        .find(|n| matches!(n.kind, Kind::Fraction { .. }))
        .unwrap();
    assert_eq!(
        &source[fraction.span.clone()],
        r"\frac{\Delta x}{\sqrt[3]{1+t^2}}"
    );
    assert!(tree.nodes.iter().any(|n| matches!(n.kind, Kind::Fraction { options, .. } if options.left == Some('[') && options.right == Some(']') && options.level == Some(Level::Script) && options.rule == Some(Length::Pt(0.4)))));
    assert_eq!(tree.linear().unwrap(), "(Δx)/(root(3, 1+t^(2)))|[(a)/(b)]⟩");
    assert_eq!(
        math(r"\tfrac ab+\dfrac12+\binom nk").linear().unwrap(),
        "(a)/(b)+(1)/(2)+(stack(n, k))"
    );
}

#[test]
fn column_limits_identify_the_actual_extra_separator() {
    for source in [
        r"\begin{array}{lc}α&b\\d&e&f\end{array}",
        r"\begin{alignedat}{1}a&b&c\end{alignedat}",
        r"\begin{cases}a&b&c\end{cases}",
        r"\substack{a&b}",
    ] {
        let span = location(&parse(source, &[]).unwrap_err(), "math");
        assert_eq!(span.start(), source.rfind('&').unwrap());
        assert_eq!(span.end(), span.start() + 1);
    }
}

#[test]
fn macro_parameters_substitute_tokens_without_merging_control_words() {
    let macros = [
        (r"\R".into(), r"\mathbb{R}".into()),
        (r"\ratio".into(), r"\frac{#2}{#1}".into()),
        (r"\f".into(), r"\alpha#1#1".into()),
    ];
    let source = r"\ratio{\R}{\f x}";
    let tree = parse(source, &macros).unwrap();
    assert_eq!(tree.linear().unwrap(), "(αxx)/(R)");
    assert_eq!(tree.definitions[1].parameters, 2);
    assert_eq!(tree.expansions[0].arguments.len(), 2);
    assert_eq!(
        tree.spelling(&tree.expansions[0].arguments[1][0]),
        r"{\f x}"
    );
    let x = tree
        .tokens
        .iter()
        .find(|t| tree.spelling(t) == "x")
        .unwrap();
    assert_eq!(&tree.source[x.span.clone()], "x");
    let alpha = tree
        .tokens
        .iter()
        .find(|t| tree.spelling(t) == r"\alpha")
        .unwrap();
    assert_eq!(tree.definitions[alpha.definition.unwrap()].name, r"\f");
    assert_eq!(
        &source[tree.expansions[alpha.expansion.unwrap()].call.span.clone()],
        r"\f"
    );
    assert!(parse(r"\R", &[]).is_err());
    assert_eq!(
        parse(r"\f{\f y}", &macros).unwrap().linear().unwrap(),
        "ααyyαyy"
    );
    let err = parse(r"α+\R", &[(r"\R".into(), r"\bad".into())]).unwrap_err();
    let span = location(&err, "math");
    assert_eq!((span.start(), span.end()), (3, 5));
}

#[test]
fn malformed_macros_are_rejected_even_when_unused() {
    for defs in [
        vec![(r"\a", r"\a")],
        vec![(r"\a", r"\b"), (r"\b", r"\a")],
        vec![(r"\a", "#2")],
        vec![(r"\a", "#0")],
        vec![("x", "a")],
        vec![(r"\x", "a"), (r"\x", "b")],
    ] {
        let defs: Vec<_> = defs
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        assert!(parse("a", &defs).is_err());
    }
    for source in [r"\f", r"\f{a", r"\f{\f}"] {
        assert!(parse(source, &[(r"\f".into(), "#1".into())]).is_err());
    }
}

#[test]
fn invalid_structure_is_never_reinterpreted_as_literal_text() {
    for source in [
        "",
        " ",
        "x_1_2",
        "x^a^b",
        "x'^a",
        "x_^2",
        "x_{}",
        "x^",
        "_1",
        r"\frac{a}",
        r"\sqrt[]{x}",
        r"\sqrt",
        r"\frac{}{b}",
        r"\left(x",
        r"\middle|",
        r"\right)",
        r"\left(x\right",
        r"\left(x\right a",
        r"x\limits",
        r"\sum\limits\nolimits",
        r"\genfrac{}{}{-1pt}{}ab",
        r"\begin{array}{p}x\end{array}",
        r"\begin{alignedat}{0}a\end{alignedat}",
        r"\begin{matrix}a\end{aligned}",
        r"\begin{unknown}x\end{unknown}",
        r"\input{file}",
        r"\def\x{x}",
        r"\hspace{1cm}",
        r"\text{\bad}",
        "x}",
        "{x",
        "a&b",
    ] {
        assert!(parse(source, &[]).is_err(), "{source}");
    }
}

#[test]
fn presentation_mathml_and_native_math_share_semantics() {
    let source = r#"<math xmlns="http://www.w3.org/1998/Math/MathML" display="block"><mrow><mfrac><mi>&#x3b1;</mi><msqrt><msubsup><mi>x</mi><mn>1</mn><mn>2</mn></msubsup></msqrt></mfrac><mo>+</mo><mroot><mi>y</mi><mn>3</mn></mroot><mtext> a-b c</mtext></mrow></math>"#;
    let xml = parse_mathml(source).unwrap();
    assert_eq!(xml.source.as_ref(), source);
    assert_eq!(
        xml.linear().unwrap(),
        math(r"\frac{\alpha}{\sqrt{x_1^2}}+\sqrt[3]{y}\text{ a-b c}")
            .linear()
            .unwrap()
    );
    let token = xml
        .nodes
        .iter()
        .find(|n| matches!(&n.kind, Kind::Atom { text, .. } if text == "α"))
        .unwrap();
    assert_eq!(&source[token.span.clone()], "<mi>&#x3b1;</mi>");
    assert_eq!(xml.spelling(&xml.tokens[token.tokens.start]), "&#x3b1;");
    let xml = parse_mathml("<mtable><mtr><mtd><msup><mi>a</mi><mn>2</mn></msup></mtd><mtd/></mtr><mtr><mtd><msub><mi>b</mi><mn>3</mn></msub></mtd></mtr></mtable>").unwrap();
    assert_eq!(xml.linear().unwrap(), "[a^(2), ; b_(3)]");
    let xml = parse_mathml(r#"<math><munder><mo>∑</mo><mi>i</mi></munder><mover><mi mathvariant="double-struck">R</mi><mo>→</mo></mover><munderover><mo>∫</mo><mn>0</mn><mn>1</mn></munderover></math>"#).unwrap();
    assert_eq!(
        xml.linear().unwrap(),
        "under(∑, i)over(R, →)underover(∫, 0, 1)"
    );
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
    for xml in [
        "<math/>",
        "<mi>x</mi><mi>y</mi>",
        "<mrow>x</mrow>",
        "<math><mi>x</math>",
        "<msub><mi>x</mi></msub>",
        "<mfrac><mn>1</mn></mfrac>",
        "<mi><mo>+</mo></mi>",
        "<mtd/>",
        "<mtable><mi>x</mi></mtable>",
        "<mrow><mtr/></mrow>",
        "<script/>",
        "<math xmlns='urn:unknown'><mi>x</mi></math>",
        "<!DOCTYPE math><math><mi>x</mi></math>",
    ] {
        location(&parse_mathml(xml).unwrap_err(), "mathml");
    }
}

#[test]
fn deep_inputs_do_not_recurse_on_the_native_stack() {
    let source = format!("{}a{}", "{".repeat(10_000), "}".repeat(10_000));
    assert_eq!(math(&source).linear().unwrap(), "a");
    let source = format!(
        "{}<mi>x</mi>{}",
        "<mrow>".repeat(10_000),
        "</mrow>".repeat(10_000)
    );
    location(&parse_mathml(source.as_str()).unwrap_err(), "mathml");
    let source = format!("<math>{}</math>", "<mi>x</mi>".repeat(1_000));
    assert_eq!(
        parse_mathml(source.as_str())
            .unwrap()
            .linear()
            .unwrap()
            .len(),
        1_000
    );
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
    let error = Text::from_markup(r"一 $a$ 二 $\frac{a}$", TextSyntax::Mathtext).unwrap_err();
    assert_eq!(location(&error, "mathtext").start(), r"一 $a$ 二 $".len());
}

#[test]
fn mathml_direction_edit_detaches_markup_but_preserves_the_formula() -> crate::Result<()> {
    use crate::{
        MathDirection::{LeftToRight, RightToLeft},
        Text, TextRun, TextSyntax,
    };
    let ltr = Text::from_markup("<math dir='ltr'><mn>1</mn></math>", TextSyntax::Mathml)?;
    assert_eq!(ltr.get_math_direction(), Some(LeftToRight));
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
    let (TextRun::Math(a), TextRun::Math(b)) = (&text.parts()[0], &edited.parts()[0]) else {
        panic!()
    };
    assert!(std::ptr::eq(a.formula()?, b.formula()?));
    Ok(())
}

#[test]
fn mathml_direction_is_exact_and_only_on_the_math_root() {
    for xml in [
        "<math\n dir='auto'><mn>1</mn></math>",
        "<math dir='RTL'><mn>1</mn></math>",
        "<math><mi>α</mi><mrow dir='rtl'><mn>1</mn></mrow></math>",
    ] {
        let span = location(
            &crate::Text::from_markup(xml, crate::TextSyntax::Mathml).unwrap_err(),
            "mathml",
        );
        assert_eq!(span.start(), xml.find("dir=").unwrap());
        assert_eq!(
            span.end(),
            xml[span.start()..].find('>').unwrap() + span.start()
        );
    }
}

#[test]
fn mathml_leaf_survives_detachment_and_remains_a_formula() -> crate::Result<()> {
    use crate::{MathStyle, Text, TextRun, TextSyntax};
    assert_eq!(
        Text::from_markup("<math>\n\t<mi>x</mi>\n</math>", TextSyntax::Mathml)?.semantic_text()?,
        "x"
    );
    assert!(Text::from_markup("<mtext>a&#9;b</mtext>", TextSyntax::Mathml).is_err());
    let xml = r#"<math display="block"><mfrac><mi>a</mi><msub><mi>b</mi><mn>2</mn></msub></mfrac></math>"#;
    let text = Text::from_markup(xml, TextSyntax::Mathml)?;
    assert_eq!(text.get_math_style(), Some(MathStyle::Display));
    let mixed = Text::from_markup("速度 $x$", TextSyntax::Mathtext)?
        .replace_run([1], text.parts()[0].clone())?;
    assert_eq!(mixed.get_markup_source(), None);
    assert_eq!(mixed.as_str(), format!("速度 {xml}"));
    assert_eq!(mixed.semantic_text()?, "速度 (a)/(b_(2))");
    assert_eq!(mixed.parts()[1].get_syntax(), Some(TextSyntax::Mathml));
    assert!(text.clone().math_macros([(r"\R", "x")]).is_err());
    let edited = text.math_style(MathStyle::Inline);
    assert_eq!(edited.get_math_style(), Some(MathStyle::Inline));
    assert_eq!(edited.get_markup_source(), None);
    assert_eq!(
        edited
            .replace_run([0], TextRun::Math("c".into()))?
            .semantic_text()?,
        "c"
    );
    Ok(())
}

#[test]
fn macros_are_scoped_to_the_current_declaration_and_edits_are_atomic() -> crate::Result<()> {
    use crate::{Text, TextRun, TextSyntax};
    let first = TextRun::Math(r"\v".into())
        .math_macros([(r"\v", r"\frac{a}{b}")])?
        .alt_text("measured");
    let other = TextRun::Math(r"\v".into()).math_macros([(r"\v", r"\sqrt{x}")])?;
    let original = Text::runs(vec![
        TextRun::span(vec![first, other.clone()]).alt_text("pair")
    ])
    .alt_text("old");
    assert_eq!(original.semantic_text()?, "old");
    let edited = original.clone().replace_run([0, 0], other)?;
    assert_eq!(edited.get_alt_text(), None);
    assert_eq!(edited.parts()[0].get_alt_text(), None);
    assert_eq!(edited.semantic_text()?, "sqrt(x)sqrt(x)");
    let changed = original.clone().math_macros([(r"\v", "x_i")])?;
    assert_eq!(changed.semantic_text()?, "x_(i)x_(i)");
    assert_eq!(changed.parts()[0].children()[0].get_alt_text(), None);
    assert_eq!(original.semantic_text()?, "old");
    let old = &original.parts()[0].children()[0];
    assert_eq!(old.clone().clear_alt_text().semantic_text()?, "(a)/(b)");
    assert_eq!(old.get_math_macros().unwrap()[0].1, r"\frac{a}{b}");
    let bad = original
        .clone()
        .replace_run([0, 1], TextRun::Math(r"\frac{b}".into()))
        .unwrap_err();
    assert!(bad.to_string().contains("[0, 1]"));
    location(&bad, "math");
    let imported = Text::from_markup(r"rate $\alpha$", TextSyntax::Mathtext)?.alt_text("alpha");
    let redefined = imported.clone().math_macros([(r"\alpha", r"\beta")])?;
    assert_eq!(redefined.get_markup_source(), None);
    assert_eq!(redefined.get_alt_text(), None);
    assert_eq!(redefined.semantic_text()?, "rate β");
    assert_eq!(imported.as_str(), r"rate $\alpha$");
    Ok(())
}

#[test]
fn semantic_reading_uses_alt_once_and_cache_is_not_declaration_identity() -> crate::Result<()> {
    use crate::{Text, TextRun, TextSyntax};
    let source = r"rate $\frac{a}{b}$";
    let original = Text::from_markup(source, TextSyntax::Mathtext)?;
    let declared = TextRun::Math(r"\frac{a}{b}".into());
    assert_eq!(original.parts()[1], declared);
    let mixed = Text::runs(vec![
        "H".into(),
        TextRun::Subscript("2".into()),
        "O ".into(),
        TextRun::span(vec![declared.clone().alt_text("inner")]).alt_text("outer"),
        TextRun::scripts("U").left_superscript("238").subscript("i"),
    ]);
    assert_eq!(mixed.semantic_text()?, "H_(2)O outerleft_sup(238)U_(i)");
    assert_eq!(declared.semantic_text()?, "(a)/(b)");
    assert_eq!(original.parts()[1], declared);
    let TextRun::Math(run) = &declared else {
        panic!()
    };
    let cloned = run.clone();
    assert!(std::ptr::eq(run.formula()?, cloned.formula()?));
    Ok(())
}

#[test]
fn required_operands_see_through_groups_styles_and_breaks() {
    use crate::{Text, TextSyntax};
    for source in [
        r"{{\displaystyle}\allowbreak}",
        r"\text{}",
        r"\frac{a}{{}}",
        r"\frac{{\allowbreak}{{}}}{b}",
        r"\sqrt{\text{}}",
        r"\sqrt[{\scriptstyle}{}]{x}",
        r"x_{\scriptstyle}",
        r"{}_{\allowbreak}X",
        r"_1{{}}",
        r"\prescript{\scriptstyle}{1}{X}",
        r"\frac{a}{\substack{\scriptstyle}}",
        r"\left({\scriptstyle}\right)",
        r"\left(x\middle|{\allowbreak}\right)",
    ] {
        let error = Text::from_markup(source, TextSyntax::Math).expect_err(source);
        location(&error, "math");
    }
    let deep = format!(
        r"\frac{{x}}{{{}\allowbreak{}}}",
        "{".repeat(10_000),
        "}".repeat(10_000)
    );
    assert!(parse(deep.as_str(), &[]).is_err());
    // Invisible ink and zero advance do not make an operand absent.
    assert_eq!(
        math(r"\frac{\phantom{x}}{\llap{y}}+\sqrt{\;}")
            .linear()
            .unwrap(),
        "(phantom(x))/(y)+sqrt()"
    );
}

#[test]
fn mathml_requires_real_operands_but_keeps_empty_cells() {
    for source in [
        "<math><mrow><mtext/></mrow></math>",
        "<mfrac><mi>x</mi><mrow><mtext/></mrow></mfrac>",
        "<mroot><mi>x</mi><mtext mathvariant='bold'/></mroot>",
        "<math><mi>x</mi><msqrt><mrow><mtext/></mrow></msqrt></math>",
        "<munderover><mo>∑</mo><mn>1</mn><mrow><mtext/></mrow></munderover>",
    ] {
        location(&parse_mathml(source).expect_err(source), "mathml");
    }
    let xml = parse_mathml("<mtable><mtr><mtd/><mtd><mtext/></mtd></mtr></mtable>").unwrap();
    assert_eq!(xml.linear().unwrap(), "[, ]");
    assert_eq!(
        parse_mathml("<msqrt><mtext/><mi>x</mi></msqrt>")
            .unwrap()
            .linear()
            .unwrap(),
        "sqrt(x)"
    );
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
    assert_eq!(
        math(r"\left.x\middle|_0^2g(x)\right.").linear().unwrap(),
        "x|_(0)^(2)g(x)"
    );
    for source in [
        r"\left.\middle|_0\right.",
        r"\left.x\middle._0\right.",
        r"\left.x\middle|\right]",
        r"\left.x\middle|_\right]",
        r"\left.x\middle|_{}\right]",
        r"\left.x\middle|_0_1\right]",
        r"\left.x\middle|_0",
        r"\middle|_0",
    ] {
        assert!(parse(source, &[]).is_err(), "{source}");
    }
}
