//! Semantic checks on real shaping, plus the public operation boundary.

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
    assert!(Text::math("a")
        .measure()
        .unwrap_err()
        .to_string()
        .contains("box"));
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
