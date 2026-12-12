//! Semantic checks on real shaping, plus the public operation boundary.

mod breaks;
mod direction;
mod grid;
mod stretch;

use super::*;
use crate::text::{
    TextBounds, TextDirection, TextElision, TextEllipsis, TextFailure, TextFit, TextFitGrouping,
    TextLayout, TextOrientation, TextOverflow, TextRequestContext, TextService, TextVisibility,
};
use crate::{Error, Result, Text, TextRun, TextRunStyle, TextSyntax, Theme};

fn selected(
    text: &Text,
    environment: PreparedFontEnvironment,
    family: &str,
) -> Result<ResolvedTextPlan> {
    let theme = Theme::publication().resolve()?;
    let service = TextService::default();
    service.fonts.set(environment).unwrap();
    let role = theme
        .typography
        .get_composition()
        .get_body()
        .clone()
        .stack(canonical::named_stack(&[family]))?
        .font_size(20.0)?;
    let appearance = text.appearance(&role);
    let prose = inline::Prose::new(text, appearance.theme)?;
    let context = TextRequestContext::new(&theme, &service);
    crate::layout::fit::measured(prose.measure(
        &context,
        appearance,
        i64::MAX,
        PhysicalTextAlignment::Start,
        "test prose",
        &crate::layout::fit::ROOT_SCOPE,
    ))
    .map_err(crate::layout::fit::PlanError::into_error)
}

fn painted(s: &str) -> TextRun {
    TextRun::from(s).style(TextRunStyle::default().color(Color::rgb(180, 20, 30)))
}

#[test]
fn paint_boundaries_preserve_arabic_joining_and_visual_clusters() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_shaping_fonts(shaping_tests::contextual_fonts());
    let text = Text::runs(vec!["ب".into(), painted("ب"), "ب".into()]);
    canonical::FONT_SHAPE_CALLS.with(|calls| calls.set(0));
    let plan = selected(&text, env.clone(), "First")?;
    canonical::FONT_SHAPE_CALLS.with(|calls| assert_eq!(calls.get(), 1));
    let unchanged = selected(&Text::new("ببب"), env, "First")?;
    let runs = &plan.lines[0].runs;
    assert_eq!(runs.len(), 3);
    assert_eq!(
        runs[1].style.as_ref().unwrap().paint,
        Color::rgb(180, 20, 30)
    );
    assert!(runs
        .iter()
        .flat_map(|r| &r.glyphs)
        .eq(unchanged.lines[0].runs.iter().flat_map(|r| &r.glyphs)));
    assert_eq!(
        runs.iter().map(|r| r.glyphs[0].cluster).collect::<Vec<_>>(),
        [4, 2, 0]
    );
    assert_eq!(plan.lines[0].ink_quanta, unchanged.lines[0].ink_quanta);
    Ok(())
}

#[test]
fn actual_features_and_family_override_apply_to_whole_graphemes() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_shaping_fonts(shaping_tests::contextual_fonts());
    let style = TextRunStyle::default()
        .family(canonical::named_stack(&["Second"]))
        .language("sr")?;
    let first = TextRun::span(vec!["A".into(), "\u{301}".into()]).style(style.clone());
    let second = TextRun::from("A\u{301}").style(style.features([("kern", 0)])?);
    let plan = selected(&Text::runs(vec![first, second]), env, "Unused")?;
    let [a, b] = &plan.lines[0].runs[..] else {
        panic!("two profiles")
    };
    assert_eq!(a.units_per_em, 2000);
    assert_eq!(a.glyphs.len(), 1);
    assert_eq!(a.glyphs[0].glyph_id, 4);
    assert_eq!(a.glyphs[0].design_x_advance, 589);
    assert_eq!(b.glyphs[0].design_x_advance, 600);
    assert_eq!(b.glyphs[0].cluster, 3);
    assert_eq!(a.pair_ordinal, b.pair_ordinal);
    assert_eq!(
        a.style
            .as_ref()
            .unwrap()
            .language
            .as_ref()
            .unwrap()
            .as_str(),
        "sr"
    );
    Ok(())
}

#[test]
fn mixed_ems_scripts_and_rules_have_real_origins_and_one_exact_pen() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Base", &['A'])]);
    let raised = TextRun::span(vec![TextRun::from("A").style(
        TextRunStyle::default()
            .relative_size(0.5)?
            .offset(3.0, 2.0)?
            .underline(true)
            .strikethrough(true),
    )])
    .style(TextRunStyle::default().relative_size(2.0)?);
    let text = Text::runs(vec![
        "A".into(),
        raised,
        TextRun::Subscript("A".into()),
        TextRun::Superscript("A".into()),
    ]);
    let plan = selected(&text, env, "Base")?;
    let [base, shifted, sub, sup] = &plan.lines[0].runs[..] else {
        panic!("four pieces")
    };
    assert_eq!(base.logical_advance_quanta, shifted.logical_advance_quanta);
    assert_eq!(
        shifted.glyphs[0].glyph_origin_x_quanta,
        base.logical_advance_quanta + 3072
    );
    assert_eq!(shifted.glyphs[0].glyph_origin_y_quanta, 2048);
    let [Some(under), Some(strike)] = shifted.rules else {
        panic!("both decorations")
    };
    assert!(under.top < strike.bottom);
    assert_eq!(under.left, shifted.glyphs[0].glyph_origin_x_quanta);
    assert!(shifted.ink_quanta.unwrap().right >= strike.right);
    assert_eq!(sub.shift_quanta.1, -4 * 1024);
    assert_eq!(sup.shift_quanta.1, 8 * 1024);
    assert!(sub.logical_advance_quanta < base.logical_advance_quanta);
    assert_eq!(sub.logical_advance_quanta, sup.logical_advance_quanta);
    let frozen = plan.freeze_selected();
    assert_eq!(
        crate::TextMetrics::from_content(&plan)?,
        crate::TextMetrics::from_content(&frozen)?
    );
    Ok(())
}

#[test]
fn fit_keeps_fixed_px_and_projects_actual_styles_through_ellipsis() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Base", &['A', '-'])]);
    let fixed = TextRun::from("A").style(TextRunStyle::default().font_size(10.0)?.underline(true));
    let text = Text::runs(vec![fixed.clone(), "A".into()]);
    let initial = selected(&text, env.clone(), "Base")?;
    let width = initial.fit_width() * 0.86;
    let layout = TextLayout::default()
        .fit(TextFit::shrink_to(6.0)?)
        .bounds(TextBounds::new(Some(width), None, None)?);
    let fit = selected(&text.layout(layout), env.clone(), "Base")?;
    assert!(fit.style.font_size < 20.0 && fit.style.font_size >= 6.0);
    assert_eq!(initial.lines[0].runs[0].glyphs, fit.lines[0].runs[0].glyphs);
    assert!(
        initial.lines[0].runs[1].logical_advance_quanta
            > fit.lines[0].runs[1].logical_advance_quanta
    );
    let ellipsis = TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End).marker("-"),
        TextFailure::Error,
    );
    let layout = TextLayout::default()
        .bounds(TextBounds::new(
            Some(initial.fit_width() + 1.0),
            None,
            None,
        )?)
        .overflow(ellipsis);
    let view = selected(
        &Text::runs(vec![fixed, "AAAA".into()]).layout(layout),
        env,
        "Base",
    )?;
    assert_eq!(view.original_source(), "AAAAA");
    assert_eq!(view.source, "A-");
    assert_eq!(view.lines[0].runs[0].rules, initial.lines[0].runs[0].rules);
    assert!(view.lines[0].runs[1].rules.iter().all(Option::is_none));
    Ok(())
}

#[test]
fn standalone_body_markup_and_local_geometry() -> Result<()> {
    let theme = Theme::publication();
    let body = theme.typography().get_composition().get_body();
    let plain = Text::new("A & B\n\nA");
    let measured = plain.measure()?;
    assert_eq!(measured, plain.measure_with(body, None)?);
    assert_eq!(measured.line_count(), 3);
    assert_eq!(
        measured.first_baseline(),
        Some(measured.lines()[0].baseline())
    );
    assert_eq!(
        measured.last_baseline(),
        Some(measured.lines()[2].baseline())
    );
    assert!(measured.lines()[1].ink_bounds().is_none());
    assert!(measured.ink_bounds().is_some());
    assert_eq!(
        measured.font_size().to_bits(),
        body.get_font_size().to_bits()
    );
    let html = Text::from_markup("A &amp; B<br><br>A", TextSyntax::Html)?;
    assert_eq!(measured, html.measure()?);
    let split = Text::runs(vec![painted("A & B\r"), "\n\nA".into()]);
    assert_eq!(measured, split.measure()?);
    let bold = Text::from_markup("**bold**", TextSyntax::Markdown)?;
    let strong = Text::new("bold").style(body.clone().weight(TextWeight::Bold)?);
    assert_eq!(bold.measure()?, strong.measure()?);
    let empty = Text::runs(vec![]).measure()?;
    assert_eq!(empty.line_count(), 1);
    assert!(empty.height() > 0.0 && empty.ink_bounds().is_none());
    Ok(())
}

#[test]
fn local_constraints_intersect_and_run_edges_do_not_authorize_breaks() -> Result<()> {
    let theme = Theme::publication();
    let body = theme.typography().get_composition().get_body();
    let width = Text::new("test ").measure()?.lines()[0].advance() + 1.0;
    let narrow = TextBounds::new(Some(width), None, None)?;
    let text = Text::runs(vec![painted("test"), " test".into()]);
    let wrapped = text.measure_with(body, narrow)?;
    assert_eq!(wrapped.line_count(), 2);
    let capped = text.layout(
        TextLayout::default()
            .bounds(narrow)
            .overflow(TextOverflow::hide()),
    );
    let hidden = capped.measure_with(body, TextBounds::new(Some(width * 4.0), None, Some(1))?)?;
    assert!(hidden.is_hidden() && hidden.first_baseline().is_none());
    let unbreakable = Text::runs(vec![painted("test"), "test".into()]);
    assert!(unbreakable.measure_with(body, narrow).is_err());
    assert!(Text::new("test")
        .measure_with(body, TextBounds::new(None, Some(0.0), None)?)
        .is_err());
    Ok(())
}

#[test]
fn syntax_context_and_cancellation_precede_font_work() -> Result<()> {
    let hidden = TextLayout::default().visibility(TextVisibility::hidden());
    assert!(Text::new("A").layout(hidden.clone()).measure()?.is_hidden());
    let bad = Text::runs(vec![
        TextRun::scripts("A"),
        TextRun::Math(r"\frac{a}".into()),
    ]);
    let err = bad.layout(hidden).measure().unwrap_err().to_string();
    assert!(err.contains("run [1]"), "{err}");

    let incompatible = Text::runs(vec!["e".into(), painted("\u{301}")]);
    let error = incompatible.measure().unwrap_err().to_string();
    assert!(
        error.contains("grapheme") && error.contains("0..3"),
        "{error}"
    );
    let group = TextFit::fixed().grouping(TextFitGrouping::Uniform);
    assert!(Text::new("A")
        .layout(TextLayout::default().fit(group))
        .measure()
        .is_err());
    let auto = TextOrientation::automatic_ticks(vec![]);
    assert!(Text::new("A")
        .layout(TextLayout::default().orientation(auto))
        .measure()
        .is_err());
    let point = |v| -> Result<_> {
        let x = crate::coordinates::DataCoordinate::numeric(v)?;
        Ok(crate::coordinates::DataPosition::new(x.clone(), x))
    };
    let data = TextOrientation::data_direction(point(0.0)?, point(1.0)?);
    assert!(Text::new("A")
        .layout(TextLayout::default().orientation(data))
        .measure()
        .is_err());
    let unique = TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End).distinct(true),
        TextFailure::Error,
    );
    assert!(Text::new("A")
        .layout(TextLayout::default().overflow(unique))
        .measure()
        .is_err());
    let token = crate::operation::CancelToken::new();
    token.cancel();
    let options = crate::operation::OperationOptions::default().cancellation(token);
    assert!(matches!(
        Text::new("A").measure_with_operation(&options),
        Err(Error::Cancelled)
    ));
    Ok(())
}

#[test]
fn bidi_is_paragraph_wide_across_paint_and_wrap() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Base", &['א', 'ב', 'A', ' '])]);
    let text = Text::runs(vec!["א".into(), painted("ב"), " A A".into()]);
    let width = selected(&Text::new("אב "), env.clone(), "Base")?.fit_width() + 1.0;
    let layout = TextLayout::default()
        .direction(TextDirection::Auto)
        .bounds(TextBounds::new(Some(width), None, None)?);
    let plan = selected(&text.layout(layout), env, "Base")?;
    assert_eq!(plan.lines.len(), 2);
    assert!(plan
        .lines
        .iter()
        .all(|line| line.base_direction == ShapingDirection::RightToLeft));
    assert_eq!(
        plan.lines[0]
            .runs
            .iter()
            .flat_map(|r| &r.glyphs)
            .map(|g| g.cluster)
            .collect::<Vec<_>>(),
        [4, 2, 0]
    );
    Ok(())
}

#[test]
fn sealed_mixed_family_coverage_includes_the_whole_display() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Latin", &['A']), ("Other", &['B'])]);
    let other = TextRunStyle::default().family(canonical::named_stack(&["Other"]));
    let text = Text::runs(vec![
        "A".into(),
        TextRun::from("B\n").style(other),
        "A".into(),
    ]);
    let plan = selected(&text, env.clone(), "Latin")?
        .without_analysis()
        .freeze_selected();
    let names = plan
        .inline_coverage
        .as_ref()
        .expect("original pair identities");
    env.operation()?.seal_fonts()?;
    let mut ranges = Vec::new();
    for (range, stack, pair) in names.segments(&plan.pair_provenance) {
        let s = &plan.source[range];
        env.validate_admitted_text(stack, pair, s)?;
        ranges.push((s, pair.pair_ordinal));
    }
    assert_eq!(ranges, [("A", 0), ("B\n", 1), ("A", 0)]);
    assert_eq!(plan.lines[0].runs[1].pair_ordinal, 1);
    assert_ne!(plan.lines[0].runs[0].face, plan.lines[0].runs[1].face);
    Ok(())
}

#[test]
fn real_cluster_conflict_reports_both_graphemes_and_keeps_the_join() -> Result<()> {
    let mut fonts = shaping_tests::contextual_fonts();
    // The controlled ccmp ligature normally joins A + acute. Change only
    // its second input to A, making this a two-grapheme shaping cluster.
    for font in &mut fonts {
        let face = ttf_parser::RawFace::parse(font, 0).unwrap();
        let gsub = face
            .table_records
            .into_iter()
            .find(|r| r.tag.0.to_be_bytes() == *b"GSUB")
            .unwrap();
        let table = &mut font[gsub.offset as usize..][..gsub.length as usize];
        let needle = [0, 4, 0, 2, 0, 2, 0, 1, 0, 1, 0, 1];
        let at = table
            .windows(needle.len())
            .position(|s| s == needle)
            .unwrap();
        table[at + 5] = 1;
    }
    let env = PreparedFontEnvironment::synthetic_shaping_fonts(fonts);
    let both = Text::runs(vec![painted("A"), painted("A")]);
    let joined = selected(&both, env.clone(), "First")?;
    assert_eq!(joined.lines[0].runs[0].glyphs.len(), 1);
    assert_eq!(joined.lines[0].runs[0].glyphs[0].glyph_id, 4);
    let split = Text::runs(vec![painted("A"), "A".into()]);
    let err = selected(&split, env, "First").unwrap_err().to_string();
    assert!(
        err.contains("AA") && err.contains("cluster") && err.contains("0..2"),
        "{err}"
    );
    Ok(())
}

#[test]
fn unused_marker_is_not_admitted_and_missing_original_is_fatal() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Base", &['A'])]);
    let overflow = TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End).marker("X"),
        TextFailure::Hide,
    );
    let layout = TextLayout::default().overflow(overflow);
    let text = Text::runs(vec![painted("A")]);
    selected(&text.clone().layout(layout.clone()), env.clone(), "Base")?;
    let narrow = layout.bounds(TextBounds::new(Some(0.0), None, None)?);
    let err = selected(&text.layout(narrow.clone()), env.clone(), "Base")
        .unwrap_err()
        .to_string();
    assert!(err.contains("U+0058"), "{err}");
    let original = Text::runs(vec![painted("A"), "Y".into()]).layout(narrow);
    let err = selected(&original, env, "Base").unwrap_err().to_string();
    assert!(err.contains("U+0059"), "{err}");
    Ok(())
}

#[test]
fn standalone_math_and_imported_content_share_metrics() -> Result<()> {
    let native = Text::math(r"\frac{x_i}{2}");
    let xml = Text::from_markup(
        "<math><mfrac><msub><mi>x</mi><mi>i</mi></msub><mn>2</mn></mfrac></math>",
        TextSyntax::Mathml,
    )?;
    let measured = native.measure()?;
    assert_eq!(measured, xml.measure()?);
    assert_eq!(
        measured,
        Text::from_markup(r"$\frac{x_i}{2}$", TextSyntax::Mathtext)?.measure()?
    );
    assert!(measured.height() > Text::math("x").measure()?.height());
    assert!(
        measured.lines()[0].advance() < Text::new(native.as_str()).measure()?.lines()[0].advance()
    );
    assert_eq!(
        Text::math(r"x\allowbreak y").measure()?,
        Text::math("xy").measure()?
    );
    Ok(())
}

#[test]
fn side_pairs_share_width_and_preserve_each_child_baseline() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Base", &['A', '1', '2', '3'])]);
    let plan = |run| selected(&Text::runs(vec![run]), env.clone(), "Base");
    let singles = TextRun::scripts("A")
        .left_superscript("123")
        .subscript("12");
    let both = singles.clone().left_subscript("1").superscript("3");
    let full = plan(both)?;
    assert_eq!(
        plan(singles)?.lines[0].logical_advance_quanta,
        full.lines[0].logical_advance_quanta
    );
    let object = &full.lines[0].objects[0];
    let origin = |s: &str| {
        let g = &object
            .runs
            .iter()
            .find(|r| r.source.display == s)
            .unwrap()
            .run
            .glyphs[0];
        (g.glyph_origin_x_quanta, g.glyph_origin_y_quanta)
    };
    assert!(origin("123").0 < origin("1").0 && origin("1").0 < origin("A").0);
    assert!(origin("A").0 < origin("12").0);
    assert_eq!(origin("12").0, origin("3").0);
    assert!(origin("12").1 < 0 && origin("1").1 < 0 && origin("123").1 > 0 && origin("3").1 > 0);
    Ok(())
}

#[test]
fn only_visible_isolated_marks_get_a_dotted_circle_at_line_start() -> Result<()> {
    // The face must actually cover U+25CC to expose automatic insertion.
    let env = PreparedFontEnvironment::synthetic_faces(&[("Circle", &[' ', '2', '\u{301}', '◌'])]);
    let plan = |text: Text| selected(&text, env.clone(), "Circle");
    let constructors: [fn(&str) -> Text; 3] = [
        |s| Text::new(s),
        |s| Text::math(s),
        |s| Text::math(format!(r"\text{{{s}}}")),
    ];
    for make in constructors {
        let digit = plan(make("2"))?;
        for control in ["\u{034f}", "\u{fe00}", "\u{fe0f}\u{034f}"] {
            let alone = plan(make(control))?;
            assert_eq!(alone.lines.len(), 1);
            assert_eq!(alone.lines[0].logical_advance_quanta, 0);
            assert!(alone.lines[0].ink_quanta.is_none());
            let leading = plan(make(&format!("{control}2")))?;
            assert_eq!(
                crate::TextMetrics::from_content(&leading)?,
                crate::TextMetrics::from_content(&digit)?
            );
        }
        for visible in ["◌", "\u{301}", "\u{034f}\u{301}"] {
            let line = &plan(make(visible))?.lines[0];
            assert_eq!(
                line.logical_advance_quanta,
                digit.lines[0].logical_advance_quanta
            );
            assert!(line.ink_quanta.is_some());
        }
    }
    let reference = plan(Text::new("2\n2"))?;
    let prefixed = plan(Text::new("2\n\u{fe00}2"))?;
    assert_eq!(
        crate::TextMetrics::from_content(&reference)?,
        crate::TextMetrics::from_content(&prefixed)?
    );
    Ok(())
}

#[test]
fn encoded_math_letters_keep_their_glyph_in_native_and_mathml_identifiers() -> Result<()> {
    // One upright face only. Include both theta variants so an unwanted
    // second mapping to italic would still shape, but change the source.
    let symbols = "ℂℇℊℋℌℍℎℏℐℑℒℓℕ℘ℙℚℛℜℝℤℨℬℭℯℰℱℳℴℵℶℷℸℼℽℾℿ⅀ⅅⅆⅇⅈⅉ\
                   ϐϑϒϕϖϰϱϴϵ𝐀𝑥𝚤𝛼𝜗𝟋𝟠𞸀𞺡";
    let coverage: Vec<_> = symbols.chars().chain("απ\u{212a}".chars()).collect();
    let env = PreparedFontEnvironment::synthetic_faces(&[("Math", &coverage)]);
    let plan = |text: &Text| selected(text, env.clone(), "Math");
    for c in symbols.chars() {
        let s = c.to_string();
        let literal = plan(&Text::new(&s))?;
        let xml = Text::from_markup(format!("<math><mi>{c}</mi></math>"), TextSyntax::Mathml)?;
        for text in [Text::math(&s), xml] {
            let measured = plan(&text)?;
            let fragment = &measured.lines[0].objects[0].runs[0];
            assert_eq!(fragment.source.display, s);
            assert_eq!(fragment.run.glyphs, literal.lines[0].runs[0].glyphs, "{c}");
        }
    }
    for (source, expected) in [
        ("h", "ℎ"),
        (r"\mathcal B", "ℬ"),
        (r"\mathfrak C", "ℭ"),
        (r"\mathbb π", "ℼ"),
        (r"\mathit ϑ", "𝜗"),
        ("α", "𝛼"),
    ] {
        let measured = plan(&Text::math(source))?;
        assert_eq!(
            measured.lines[0].objects[0].runs[0].source.display,
            expected
        );
    }
    // Ordinary variables still need an italic glyph or a genuine slanted
    // face, even when their scalar lies in Letterlike Symbols.
    for c in ["π", "\u{212a}"] {
        let error = plan(&Text::math(c)).unwrap_err();
        assert!(error.to_string().contains("italic"), "{c}: {error}");
    }
    Ok(())
}

#[test]
fn math_selection_is_not_literal_and_font_failures_are_fatal() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[
        ("Base", &['R', 'x', '-']),
        ("Math", &['ℝ', '𝑥', '2']),
    ]);
    let style = TextRunStyle::default().math_family(canonical::named_stack(&["Math"]));
    let formula = TextRun::Math(r"\mathbb{R}x^2".into()).style(style);
    let plan = selected(&Text::runs(vec!["R".into(), formula]), env.clone(), "Base")?;
    let object = &plan.lines[0].objects[0];
    assert!(object.runs.iter().any(|r| r.source.display == "ℝ"));
    assert!(object.runs.iter().any(|r| r.source.display == "𝑥"));
    assert!(object
        .runs
        .iter()
        .all(|r| r.run.face != plan.lines[0].runs[0].face));
    let layout = TextLayout::default()
        .bounds(TextBounds::new(Some(0.), None, None)?)
        .overflow(TextOverflow::ellipsis(
            TextEllipsis::new(TextElision::End).marker("-"),
            TextFailure::Hide,
        ));
    for formula in [r"\mathbb{R}", "x", r"\frac{\mathrm{R}}{\mathrm{R}}"] {
        let err = selected(
            &Text::math(formula).layout(layout.clone()),
            env.clone(),
            "Base",
        )
        .unwrap_err();
        if formula.starts_with(r"\frac") {
            assert!(err.to_string().contains("fraction rule"), "{err}");
        }
    }
    Ok(())
}

#[test]
fn atomic_math_wrap_fit_and_ellipsis() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Base", &['A', '𝑥', '2', '-', 'א'])]);
    let math = TextRun::Math("x^2".into());
    let select = |text: &Text| selected(text, env.clone(), "Base");
    let alone = Text::runs(vec![math.clone()]);
    let width = select(&alone)?.fit_width() + 1.;
    let rtl = Text::runs(vec!["א".into(), math.clone(), "א".into()]);
    let wrapped = select(&rtl.layout(TextLayout::default().bounds(TextBounds::new(
        Some(width),
        None,
        None,
    )?)))?;
    assert_eq!(wrapped.lines.len(), 3);
    assert!(wrapped
        .lines
        .iter()
        .all(|l| l.base_direction == ShapingDirection::RightToLeft));
    assert_eq!(wrapped.lines[1].objects.len(), 1);
    let small = select(
        &alone.layout(
            TextLayout::default()
                .bounds(TextBounds::new(Some(width * 0.7), None, None)?)
                .fit(TextFit::shrink_to(5.)?),
        ),
    )?;
    assert!(small.style.font_size < 20.);
    let marker = select(&Text::new("-"))?.fit_width();
    let text = Text::runs(vec![math, "AAAA".into()]).layout(
        TextLayout::default()
            .bounds(TextBounds::new(Some(width + marker), None, None)?)
            .overflow(TextOverflow::ellipsis(
                TextEllipsis::new(TextElision::End).marker("-"),
                TextFailure::Error,
            )),
    );
    let view = select(&text)?.freeze_selected();
    assert_eq!(view.source, "\u{fffc}-");
    assert_eq!(view.lines[0].objects.len(), 1);
    assert_eq!(view.original_source(), "x^2AAAA");
    Ok(())
}

#[test]
fn deep_math_measures_without_recursive_layout() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Base", &['1'])]);
    let source = format!("{}1{}", "{".repeat(8000), "}".repeat(8000));
    let deep = selected(&Text::math(source), env.clone(), "Base")?;
    let mut run = TextRun::Math("1".into());
    for _ in 0..8000 {
        run = TextRun::span(vec![run]);
    }
    let nested = selected(&Text::runs(vec![run]), env.clone(), "Base")?;
    let one = selected(&Text::math("1"), env, "Base")?;
    assert_eq!(
        crate::TextMetrics::from_content(&one)?,
        crate::TextMetrics::from_content(&nested)?
    );
    assert_eq!(
        crate::TextMetrics::from_content(&deep)?,
        crate::TextMetrics::from_content(&one)?
    );
    Ok(())
}

#[test]
#[ignore = "requires installed Cambria Math and DejaVu Math TeX Gyre reference faces"]
fn installed_math_reference_positions() -> Result<()> {
    use crate::text::MathStyle;
    let env = PreparedFontEnvironment::discover_system()?;
    for (name, face, upem, script, nested, axis, thickness, gap, x_id) in [
        ("Cambria Math", 1, 2048, 73, 60, 585, 133, 133, 1876),
        ("DejaVu Math TeX Gyre", 0, 1000, 80, 65, 275, 64, 96, 476),
    ] {
        let select = |text: &Text| selected(text, env.clone(), name);
        let plan = select(&Text::math("x_{1_2}"))?;
        let object = &plan.lines[0].objects[0];
        let find = |s: &str| {
            &object
                .runs
                .iter()
                .find(|r| r.source.display == s)
                .unwrap()
                .run
        };
        assert_eq!(find("𝑥").glyphs[0].glyph_id, x_id);
        assert_eq!(find("𝑥").face.face_index, face);
        for (s, pct) in [("1", script), ("2", nested)] {
            assert_eq!(
                find(s).style.as_ref().unwrap().size,
                ExactRational::new(pct, 100)?
            );
        }
        if name == "Cambria Math" {
            // Independent HarfBuzz reference at 20px/2048: hmtx 1090,
            // top-right kern 50, italic correction 62, bottom-right kern -20.
            let pair = select(&Text::math("x_1^2"))?;
            let runs = &pair.lines[0].objects[0].runs;
            assert_eq!(
                runs[1].run.glyphs[0].glyph_origin_x_quanta,
                (1090 - 20) * 10
            );
            assert_eq!(
                runs[2].run.glyphs[0].glyph_origin_x_quanta,
                (1090 + 62 + 50) * 10
            );
        }
        let plan = select(&Text::math(r"\frac{a}{b}"))?;
        let frac = &plan.lines[0].objects[0];
        let rule = frac.rules[0].bounds;
        let units = |n: i64| n * 20 * 1024 / upem;
        assert!((rule.top + rule.bottom - 2 * units(axis)).abs() <= 2);
        assert!((rule.top - rule.bottom - units(thickness)).abs() <= 1);
        let ink = |s: &str| {
            frac.runs
                .iter()
                .find(|r| r.source.display == s)
                .unwrap()
                .run
                .ink_quanta
                .unwrap()
        };
        assert!(ink("𝑎").bottom >= rule.top + units(gap));
        assert!(ink("𝑏").top <= rule.bottom - units(gap));
        let inline = select(&Text::math(r"\sum_{i=1}^2"))?;
        let display = select(&Text::math(r"\sum_{i=1}^2").math_style(MathStyle::Display))?;
        let side = select(&Text::math(r"\sum\nolimits_{i=1}^2").math_style(MathStyle::Display))?;
        assert!(display.height() > inline.height());
        assert!(display.lines[0].logical_advance_quanta < side.lines[0].logical_advance_quanta);
    }
    Ok(())
}

#[test]
fn math_units_spacing_and_paint_use_the_actual_box() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Base", &['1', '2', '−', '=', '𝑥'])]);
    let select = |s: &str| selected(&Text::math(s), env.clone(), "Base");
    let advance = |s: &str| -> Result<i64> { Ok(select(s)?.lines[0].logical_advance_quanta) };
    let plain = advance("12")?;
    for (source, extra) in [
        (r"1\hspace{1}2", 20 * 1024),
        (r"1\hspace{9mu}2", 10 * 1024),
        (r"1\hspace{3bp}2", 4 * 1024),
        (r"1\hspace{72.27pt}2", 96 * 1024),
        (r"1\,\!2", 0),
    ] {
        assert_eq!(advance(source)? - plain, extra, "{source}");
    }
    assert_eq!(advance("−12")? - plain, 12 * 1024);
    assert_eq!(advance("1-2")? - advance("−12")?, (20 * 1024 * 8 + 9) / 18);
    assert_eq!(advance("1=2")? - advance("−12")?, (20 * 1024 * 10 + 9) / 18);
    let phantom = select(r"\phantom{12}")?;
    assert_eq!(plain, phantom.lines[0].logical_advance_quanta);
    assert!(phantom.lines[0].ink_quanta.is_none());
    let lap = select(r"\rlap{12}")?;
    assert_eq!(0, lap.lines[0].logical_advance_quanta);
    assert!(lap.lines[0].ink_quanta.is_some());
    let script = select("x_{1_2}")?;
    let runs = &script.lines[0].objects[0].runs;
    assert_eq!(
        runs[1].run.style.as_ref().unwrap().size,
        ExactRational::new(71, 100)?
    );
    assert_eq!(
        runs[2].run.style.as_ref().unwrap().size,
        ExactRational::new(5041, 10000)?
    );
    Ok(())
}

#[test]
fn retained_math_sources_cover_admitted_clusters_after_sealing() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[
        ("Base", &['1', 'א', 'ב']),
        ("Symbols", &['ℝ', '𝑥']),
    ]);
    let declaration = TextRun::Math(r"\R\text{אב}x".into())
        .math_macros([(r"\R", r"\mathbb{R}")])?
        .style(
            TextRunStyle::default()
                .math_family(canonical::named_stack(&["Symbols"]))
                .offset(2., 3.)?
                .language("he")?,
        );
    let plan = selected(
        &Text::runs(vec!["1".into(), declaration]),
        env.clone(),
        "Base",
    )?
    .freeze_selected();
    env.operation()?.seal_fonts()?;
    let line = &plan.lines[0];
    let object = &line.objects[0];
    assert_eq!(object.before_run, 1);
    assert_eq!(object.runs.len(), 3);
    assert_eq!(object.runs[0].source.display, "ℝ");
    assert_eq!(
        object.runs[0].run.glyphs[0].glyph_origin_x_quanta,
        14 * 1024
    );
    assert_eq!(object.runs[0].run.glyphs[0].glyph_origin_y_quanta, 3 * 1024);
    assert_eq!(object.runs[1].run.direction, ShapingDirection::RightToLeft);
    assert_eq!(object.runs[2].source.display, "𝑥");
    for fragment in &object.runs {
        let source = &fragment.source;
        let run = &fragment.run;
        let style = run.style.as_ref().unwrap();
        let pair = source
            .pairs
            .iter()
            .find(|p| p.pair_ordinal == run.pair_ordinal)
            .unwrap();
        env.validate_admitted_text(&style.stack, pair, &source.display[run.source_span.range()])?;
        assert!(pair.candidates.contains(&run.face));
        let TextRun::Math(leaf) = &source.declaration else {
            panic!("retained formula")
        };
        let tree = leaf.formula()?;
        for glyph in &run.glyphs {
            let &(_, node, _) = source
                .atoms
                .iter()
                .find(|(at, _, _)| *at == glyph.cluster as usize)
                .unwrap();
            assert!(matches!(
                tree.nodes[node].kind,
                crate::text::math::Kind::Atom { .. }
            ));
            if source.display == "ℝ" {
                let token = &tree.tokens[tree.nodes[node].tokens.start];
                assert!(token.expansion.is_some());
                assert_eq!(&tree.source[token.span.clone()], r"\R");
            }
        }
    }
    Ok(())
}

#[test]
fn uniform_prose_retains_the_declaration_even_without_a_paint_boundary() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Base", &['A'])]);
    for value in [
        Text::new("A").alt_text("first"),
        Text::runs(vec![TextRun::span(vec!["A".into()]).alt_text("second")]),
        Text::from_markup("<span>A</span>", TextSyntax::Html)?,
    ] {
        let plan = selected(&value, env.clone(), "Base")?;
        let frozen = plan.freeze_selected();
        assert_eq!(frozen.source, "A");
        assert_eq!(
            frozen.inline_coverage.as_ref().unwrap().original(),
            Some(&value)
        );
    }
    Ok(())
}
