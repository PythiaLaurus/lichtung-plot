//! Check the selected glyphs, not just the number of candidate boundaries.
use super::*;
use crate::{text::TextWrapping, MathBreaks};
use stretch::controlled;

const PX: i64 = 1024;

fn measure(text: &Text) -> Result<ResolvedTextPlan> {
    selected(text, controlled(1200, 100, 6), "Math")
}
fn bound(width: f64) -> Result<TextLayout> {
    Ok(TextLayout::default().bounds(TextBounds::new(Some(width), None, None)?))
}
fn display(line: &TextLinePlan) -> String {
    line.objects
        .iter()
        .flat_map(|o| &o.runs)
        .map(|r| &r.source.display[r.run.source_span.range()])
        .collect()
}
fn origins(line: &TextLinePlan) -> Vec<i64> {
    line.objects
        .iter()
        .flat_map(|o| &o.runs)
        .flat_map(|r| &r.run.glyphs)
        .map(|g| g.glyph_origin_x_quanta)
        .collect()
}

#[test]
fn policy_edits_only_formula_appearance_and_keeps_the_parsed_leaf() -> Result<()> {
    let markup = Text::from_markup("$1=2$", TextSyntax::Mathtext)?.alt_text("one equals two");
    assert_eq!(markup.get_math_breaks(), Some(MathBreaks::default()));
    assert_eq!(
        markup
            .clone()
            .math_breaks(MathBreaks::Explicit)
            .get_markup_source(),
        markup.get_markup_source()
    );
    let edited = markup.clone().math_breaks(MathBreaks::Relations);
    assert!(edited.get_markup_source().is_none());
    assert_eq!(edited.get_alt_text(), Some("one equals two"));
    let leaf = markup.parts()[0].clone().math_breaks(MathBreaks::Relations);
    assert_eq!(edited, markup.clone().replace_run([0], leaf.clone())?);
    assert_ne!(edited, markup);
    let (TextRun::Math(a), TextRun::Math(b)) = (&markup.parts()[0], &leaf) else {
        panic!()
    };
    assert!(std::ptr::eq(a.formula()?, b.formula()?));
    let nested = TextRun::span(vec!["1".into(), leaf])
        .alt_text("span")
        .math_breaks(MathBreaks::Binary);
    assert_eq!(nested.get_alt_text(), Some("span"));
    assert_eq!(nested.get_math_breaks(), None);
    assert_eq!(nested.children()[0].get_math_breaks(), None);
    assert_eq!(
        nested.children()[1].get_math_breaks(),
        Some(MathBreaks::Binary)
    );
    assert_eq!(Text::runs(vec![nested]).get_math_breaks(), None);
    Ok(())
}

#[test]
fn real_line_ends_consume_only_selected_glue_and_never_add_source_breaks() -> Result<()> {
    let source = "1+2=3";
    let formula = Text::math(source);
    let reference = measure(&formula)?;
    assert!(measure(&formula.clone().layout(bound(60.)?)).is_err());
    for (policy, width, expected) in [
        (MathBreaks::Relations, 64., vec!["1+2=", "3"]),
        (MathBreaks::Binary, 50., vec!["1+", "2=3"]),
        (MathBreaks::RelationsAndBinary, 30., vec!["1+", "2=", "3"]),
    ] {
        let enabled = formula.clone().math_breaks(policy);
        let wide = measure(&enabled)?;
        assert_eq!(origins(&wide.lines[0]), origins(&reference.lines[0]));
        assert_eq!(
            wide.lines[0].logical_advance_quanta,
            reference.lines[0].logical_advance_quanta
        );
        let plan = measure(&enabled.clone().layout(bound(width)?))?;
        let frozen = plan.freeze_selected();
        assert!(frozen.shares_content(&plan));
        assert_eq!(
            frozen.lines.iter().map(display).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(frozen.original_source(), source);
        assert_eq!(enabled.semantic_text()?, source);
        assert!(!frozen.source.contains('\n'));
        for (index, (line, piece)) in frozen.lines.iter().zip(expected).enumerate() {
            assert_eq!(line.objects.len(), 1);
            let object = &line.objects[0];
            assert_eq!(object.pieces, index..index + 1);
            assert_eq!(origins(line)[0], 0);
            let independent = measure(&Text::math(piece))?;
            assert_eq!(origins(line), origins(&independent.lines[0]));
            assert_eq!(
                line.logical_advance_quanta,
                independent.lines[0].logical_advance_quanta
            );
            for fragment in &object.runs {
                assert_eq!(fragment.source.declaration, enabled.parts()[0]);
            }
        }
        let no_wrap = bound(width)?
            .wrapping(TextWrapping::NoSoftWrap)
            .overflow(TextOverflow::hide());
        assert!(measure(&enabled.layout(no_wrap))?.lines.is_empty());
    }
    Ok(())
}

#[test]
fn mixed_rtl_moves_one_math_interval_without_reversing_it() -> Result<()> {
    let source = r"1\allowbreak2\allowbreak3\allowbreak1";
    let text = Text::runs(vec!["א".into(), TextRun::Math(source.into()), "ב".into()]);
    let wide = measure(&text)?;
    let line = &wide.lines[0];
    assert_eq!(line.objects.len(), 1);
    assert_eq!(line.objects[0].before_run, 1);
    assert_eq!(line.base_direction, ShapingDirection::RightToLeft);
    assert_eq!(display(line), "1231");
    assert_eq!(origins(line), [12 * PX, 24 * PX, 36 * PX, 48 * PX]);
    assert_eq!(line.runs[0].glyphs[0].glyph_origin_x_quanta, 0);
    assert_eq!(line.runs[1].glyphs[0].glyph_origin_x_quanta, 60 * PX);
    let wrapped = measure(&text.layout(bound(36.)?))?.freeze_selected();
    assert_eq!(wrapped.lines.len(), 2);
    assert_eq!(wrapped.original_source(), format!("א{source}ב"));
    for (i, line) in wrapped.lines.iter().enumerate() {
        assert_eq!(line.base_direction, ShapingDirection::RightToLeft);
        assert_eq!(line.objects.len(), 1);
        assert_eq!(line.objects[0].pieces, 2 * i..2 * i + 2);
        assert_eq!(line.objects[0].before_run, i);
        assert_eq!(display(line), ["12", "31"][i]);
        assert_eq!(origins(line), [[0, 12 * PX], [12 * PX, 24 * PX]][i]);
    }
    Ok(())
}

#[test]
fn nested_controls_are_transparent_and_never_create_outer_lines() -> Result<()> {
    let policy = MathBreaks::RelationsAndBinary;
    for source in [
        r"-1",
        r"\sin(-1+\allowbreak2=3)",
        r"1[1+\allowbreak2]^3",
        r"|1+\allowbreak2|",
        r"\lvert 1+\allowbreak2\rvert^3",
        r"\Vert 1=\allowbreak2\Vert",
        r"{1=\allowbreak2}",
        r"\left(1+\allowbreak2\right)",
        r"\sqrt{1+\allowbreak2}",
        r"\frac{1=\allowbreak2}{1+2}",
        r"1_{1+\allowbreak2}^{2=3}",
        r"{1\allowbreak}^2",
        r"\begin{matrix}1=\allowbreak2&3+1\\2&3\end{matrix}",
        r"\allowbreak 1\allowbreak\allowbreak",
    ] {
        let text = Text::math(source).math_breaks(policy);
        let baseline = Text::math(source.replace(r"\allowbreak", ""));
        let full = measure(&text)?;
        let reference = measure(&baseline)?;
        assert_eq!(text.semantic_text()?, baseline.semantic_text()?, "{source}");
        assert_eq!(
            crate::TextMetrics::from_content(&full)?,
            crate::TextMetrics::from_content(&reference)?,
            "{source}"
        );
        assert_eq!(full.lines[0].objects[0].pieces, 0..1, "{source}");
        assert_eq!(
            origins(&full.lines[0]),
            origins(&reference.lines[0]),
            "{source}"
        );
        assert!(
            measure(&text.layout(bound(full.fit_width() * 0.8)?)).is_err(),
            "{source}"
        );
    }
    let bars = Text::math("|1+2|=3+1").math_breaks(policy);
    let wrapped = measure(&bars.layout(bound(88.)?))?;
    assert_eq!(
        wrapped.lines.iter().map(display).collect::<Vec<_>>(),
        ["|1+2|=", "3+1"]
    );
    let pair = TextRun::scripts(TextRun::Math(r"1+\allowbreak2".into()))
        .subscript(TextRun::Math(r"1=\allowbreak2".into()));
    let paired = Text::runs(vec![pair]).math_breaks(policy);
    let plan = measure(&paired)?;
    assert_eq!(display(&plan.lines[0]), "1+21=2");
    assert_eq!(plan.lines[0].objects[0].pieces, 0..1);
    Ok(())
}

#[test]
fn explicit_macro_cuts_share_original_ids_styles_and_script_level() -> Result<()> {
    let source = r"\chain";
    let paint = Color::rgb(20, 80, 110);
    let run = TextRun::Math(source.into())
        .math_macros([(
            source,
            r"\scriptstyle 11\allowbreak\allowbreak 2_3\allowbreak 33",
        )])?
        .style(TextRunStyle::default().color(paint).offset(2., 3.)?);
    let text = Text::runs(vec![run.clone()]);
    let expected = text.semantic_text()?;
    let TextRun::Math(leaf) = &run else { panic!() };
    let tree = leaf.formula()?;
    let frozen = measure(&text.clone().layout(bound(19.)?))?.freeze_selected();
    assert_eq!(frozen.original_source(), source);
    assert_eq!(expected, text.semantic_text()?);
    assert_eq!(
        frozen.lines.iter().map(display).collect::<Vec<_>>(),
        ["11", "23", "33"]
    );
    let mut ids = Vec::new();
    for line in &frozen.lines {
        let obj = &line.objects[0];
        assert_eq!(origins(line)[0], 2 * PX);
        assert_eq!(obj.runs[0].run.glyphs[0].glyph_origin_y_quanta, 3 * PX);
        for fragment in &obj.runs {
            let TextRun::Math(original) = &fragment.source.declaration else {
                panic!()
            };
            assert!(std::ptr::eq(original.formula()?, tree));
            let style = fragment.run.style.as_ref().unwrap();
            assert_eq!(style.paint, paint);
            assert_eq!(
                style.size,
                if fragment.source.display == "3" {
                    ExactRational::new(1, 2)?
                } else {
                    ExactRational::new(7, 10)?
                }
            );
            ids.extend(fragment.source.atoms.iter().map(|&(_, id, _)| id));
        }
    }
    assert!(ids.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(ids.len(), 6);
    assert!(ids
        .iter()
        .all(|&id| tree.nodes[id].span == (0..source.len())));
    Ok(())
}

#[test]
fn only_complete_graphemes_reach_line_selection_and_ellipsis() -> Result<()> {
    let env = controlled(1200, 100, 6);
    let select = |t: &Text| selected(t, env.clone(), "Math");
    let narrow = bound(90.)?.overflow(TextOverflow::hide());
    for mark in [
        "\u{301}",
        "\u{308}\u{301}",
        "\u{20d7}",
        "\u{fe00}",
        "\u{fe0f}",
        "\u{034f}",
        "\u{200c}",
        "\u{200d}",
    ] {
        let raw = Text::math(format!("11111{mark}22222"));
        let full = select(&raw)?;
        assert!(full.fit_width() > 90.);
        for t in [
            Text::math(format!(r"11111\allowbreak {mark}22222")),
            Text::math(r"11111\cut 22222")
                .math_macros([(r"\cut", format!(r"\allowbreak\allowbreak {mark}"))])?,
        ] {
            let wide = select(&t)?;
            assert_eq!(wide.lines[0].objects[0].pieces, 0..1);
            assert_eq!(display(&wide.lines[0]), display(&full.lines[0]));
            assert_eq!(
                wide.lines[0].objects[0].runs[0].run,
                full.lines[0].objects[0].runs[0].run
            );
            assert_eq!(t.semantic_text()?, raw.semantic_text()?);
            assert!(select(&t.clone().layout(narrow.clone()))?.lines.is_empty());
            for position in [TextElision::Start, TextElision::End, TextElision::Middle] {
                let layout = TextLayout::default()
                    .bounds(TextBounds::new(Some(90.), None, Some(1))?)
                    .overflow(TextOverflow::ellipsis(
                        TextEllipsis::new(position).marker("-"),
                        TextFailure::Error,
                    ));
                let plan = select(&t.clone().layout(layout))?.freeze_selected();
                assert_eq!(plan.original_source(), t.as_str());
                assert!(plan.lines[0].objects.is_empty());
                assert_eq!(plan.lines[0].runs.len(), 1);
            }
        }
        let after = Text::math(format!(r"11111{mark}\allowbreak 22222")).layout(narrow.clone());
        let plan = select(&after)?;
        assert_eq!(plan.lines.len(), 2);
        assert_eq!(display(&plan.lines[0]), format!("11111{mark}"));
        assert_eq!(display(&plan.lines[1]), "22222");
    }
    Ok(())
}

#[test]
fn marked_operators_keep_spacing_and_script_bases_through_nested_commands() -> Result<()> {
    for (op, policy) in [("+", MathBreaks::Binary), ("=", MathBreaks::Relations)] {
        let whole = Text::math(format!("1111{op}\u{301}22222"));
        let raw = measure(&whole)?;
        for text in [
            whole.math_breaks(policy),
            Text::math(format!("1111{op}\\allowbreak \u{301}22222"))
                .math_breaks(MathBreaks::RelationsAndBinary),
        ] {
            let full = measure(&text)?;
            assert_eq!(origins(&full.lines[0]), origins(&raw.lines[0]));
            assert_eq!(full.lines[0].objects[0].pieces, 0..1);
            assert!(
                measure(&text.layout(bound(90.)?.overflow(TextOverflow::hide())))?
                    .lines
                    .is_empty()
            );
        }
    }
    for source in [
        "1\\allowbreak \u{308}\\allowbreak \u{301}_2",
        "\\sqrt{1+\\allowbreak \u{301}2}",
        "1^{2\\allowbreak \u{301}}",
    ] {
        let marked = Text::math(source);
        let plain = Text::math(source.replace("\\allowbreak ", ""));
        assert_eq!(marked.semantic_text()?, plain.semantic_text()?);
        let full = measure(&marked)?;
        let reference = measure(&plain)?;
        assert_eq!(
            crate::TextMetrics::from_content(&full)?,
            crate::TextMetrics::from_content(&reference)?
        );
    }
    Ok(())
}

#[test]
fn optional_cuts_do_not_split_required_gsub_until_selected() -> Result<()> {
    let env = stretch::ligating_atoms();
    let select = |t: &Text| selected(t, env.clone(), "Math");
    let fi = Text::math(r"f\allowbreak i");
    let joined = select(&fi)?;
    let ligature = &joined.lines[0].objects[0].runs[0].run;
    assert_eq!(
        *ligature,
        select(&Text::math("fi"))?.lines[0].objects[0].runs[0].run
    );
    assert_eq!(ligature.glyphs.len(), 1);
    assert_eq!(ligature.glyphs[0].glyph_id, 4);
    let split = select(&fi.layout(bound(13.)?))?;
    assert_eq!(
        split.lines.iter().map(display).collect::<Vec<_>>(),
        ["𝑓", "𝑖"]
    );
    let explicit = Text::math(r"1\allowbreak2\allowbreak3");
    let wide = select(&explicit)?;
    let reference = select(&Text::math("123"))?;
    let merged = &wide.lines[0].objects[0].runs;
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].run, reference.lines[0].objects[0].runs[0].run);
    assert_eq!(
        merged[0]
            .run
            .glyphs
            .iter()
            .map(|g| g.glyph_id)
            .collect::<Vec<_>>(),
        [4, 1]
    );
    let partial = select(&explicit.clone().layout(bound(21.)?))?;
    assert_eq!(partial.lines.len(), 2);
    assert_eq!(
        partial.lines[0].objects[0].runs[0].run.glyphs[0].glyph_id,
        4
    );
    let single = select(&explicit.layout(bound(13.)?))?;
    assert_eq!(single.lines.len(), 3);
    for line in &single.lines {
        assert_eq!(line.objects[0].runs[0].run.glyphs[0].glyph_id, 1);
        assert_eq!(line.logical_advance_quanta, 12 * PX);
    }
    Ok(())
}

#[test]
fn ellipsis_retains_whole_pieces_and_original_formula_on_both_sides() -> Result<()> {
    let source = "1\\allowbreak \u{034f}\\allowbreak 222\\allowbreak 3\\allowbreak \u{fe0f}";
    let text = Text::math(source);
    for (position, expected, intervals) in [
        (TextElision::Start, "3\u{fe0f}", vec![2]),
        (TextElision::End, "1\u{034f}", vec![0]),
        (TextElision::Middle, "1\u{034f}3\u{fe0f}", vec![0, 2]),
    ] {
        let layout = TextLayout::default()
            .bounds(TextBounds::new(Some(37.), None, Some(1))?)
            .overflow(TextOverflow::ellipsis(
                TextEllipsis::new(position).marker("-"),
                TextFailure::Error,
            ));
        let plan = measure(&text.clone().layout(layout))?.freeze_selected();
        assert_eq!(plan.lines.len(), 1);
        let line = &plan.lines[0];
        assert_eq!(display(line), expected);
        assert_eq!(line.runs.len(), 1);
        assert_eq!(
            line.objects
                .iter()
                .flat_map(|obj| obj.pieces.clone())
                .collect::<Vec<_>>(),
            intervals
        );
        for object in &line.objects {
            assert_eq!(object.runs[0].source.declaration, text.parts()[0]);
        }
        let map = plan.display_map.as_ref().unwrap();
        assert!(map
            .iter()
            .any(|f| f.original.is_none() && &plan.source[f.display.clone()] == "-"));
        assert_eq!(plan.original_source(), source);
    }
    let bad = Text::math(r"1\allowbreak4").layout(bound(10.)?.overflow(TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End).marker("-"),
        TextFailure::Hide,
    )));
    let err = measure(&bad).unwrap_err().to_string();
    assert!(err.contains("U+0034"), "{err}");
    Ok(())
}

#[test]
fn fitted_and_mixed_prose_lines_use_real_fragment_extents() -> Result<()> {
    let formula = TextRun::Math(r"11\allowbreak22".into());
    let mixed = Text::runs(vec!["3".into(), formula.clone(), "3".into()]);
    let plan = measure(&mixed.layout(bound(37.)?))?.freeze_selected();
    assert_eq!(plan.lines.len(), 2);
    assert_eq!(origins(&plan.lines[0]), [12 * PX, 24 * PX]);
    assert_eq!(origins(&plan.lines[1]), [0, 12 * PX]);
    assert_eq!(
        plan.lines[1].runs[0].glyphs[0].glyph_origin_x_quanta,
        24 * PX
    );
    let fit = |lines| -> Result<_> {
        measure(
            &Text::runs(vec![formula.clone()]).layout(
                TextLayout::default()
                    .bounds(TextBounds::new(Some(25.), None, Some(lines))?)
                    .fit(TextFit::shrink_to(8.)?),
            ),
        )
    };
    let two = fit(2)?;
    assert_eq!(two.lines.len(), 2);
    assert_eq!(two.style.font_size.to_bits(), 20f64.to_bits());
    let one = fit(1)?;
    assert_eq!(one.lines.len(), 1);
    assert!(one.style.font_size < 20.);
    assert_eq!(display(&one.lines[0]), "1122");
    assert!(one.lines[0].logical_advance_quanta <= 25 * PX);
    let rule = Text::math(r"111\allowbreak\frac{1}{2}").layout(bound(37.)?);
    let result = measure(&rule)?.freeze_selected();
    assert_eq!(result.lines.len(), 2);
    assert!(result.lines[0].objects[0].rules.is_empty());
    assert_eq!(result.lines[1].objects[0].rules[0].formula, rule.parts()[0]);
    assert!(result.lines[1].translation_y_quanta > result.lines[0].translation_y_quanta);
    Ok(())
}

#[test]
fn cancellation_after_a_real_line_trial_leaves_the_same_formula_retryable() -> Result<()> {
    let text = Text::math(r"11\allowbreak22\allowbreak33").layout(bound(25.)?);
    let env = controlled(1200, 100, 6);
    let select = || selected(&text, env.clone(), "Math");
    TEXT_WORK.with(|w| w.set(TextWork::default()));
    let options = crate::operation::OperationOptions::default().with_interrupt_check(|_| {
        if TEXT_WORK.with(|w| w.get().exact_trials >= 2) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    });
    assert!(matches!(
        crate::operation::run(&options, select),
        Err(Error::Cancelled)
    ));
    assert_eq!(
        select()?.lines.iter().map(display).collect::<Vec<_>>(),
        ["11", "22", "33"]
    );
    Ok(())
}

#[test]
fn long_and_deep_rows_share_the_original_tree_and_visit_local_intervals() -> Result<()> {
    let source = format!(
        r"{}{}1\allowbreak2{}\allowbreak3",
        r"1\allowbreak".repeat(4096),
        "{".repeat(8000),
        "}".repeat(8000)
    );
    let text = Text::math(&source).layout(bound(96.)?);
    TEXT_WORK.with(|w| w.set(TextWork::default()));
    let plan = measure(&text)?.freeze_selected();
    let work = TEXT_WORK.with(std::cell::Cell::get);
    assert_eq!(plan.original_source(), source);
    assert_eq!(plan.lines.len(), 513);
    assert_eq!(display(plan.lines.last().unwrap()), "123");
    assert!(work.shaping_scalars < 5 * 4096, "{work:?}");
    assert!(work.proposal_visits < 2 * 4096, "{work:?}");
    let TextRun::Math(original) = &text.parts()[0] else {
        panic!()
    };
    for line in &plan.lines {
        for fragment in &line.objects[0].runs {
            let TextRun::Math(leaf) = &fragment.source.declaration else {
                panic!()
            };
            assert!(std::ptr::eq(leaf.formula()?, original.formula()?));
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires installed Cambria Math and DejaVu Math TeX Gyre"]
fn installed_faces_match_unbroken_geometry_and_real_continuations() -> Result<()> {
    let env = PreparedFontEnvironment::discover_system()?;
    for name in ["Cambria Math", "DejaVu Math TeX Gyre"] {
        let select = |t: &Text| selected(t, env.clone(), name);
        let marked = r"x_i+\allowbreak y^2=\allowbreak \sqrt{\frac{1}{2}}";
        let formula = Text::math(marked);
        let unmarked = Text::math(marked.replace(r"\allowbreak", ""));
        let full = select(&formula)?;
        for text in [
            &unmarked,
            &unmarked.clone().math_breaks(MathBreaks::RelationsAndBinary),
        ] {
            let compare = select(text)?;
            assert_eq!(origins(&full.lines[0]), origins(&compare.lines[0]));
            assert_eq!(
                crate::TextMetrics::from_content(&full)?,
                crate::TextMetrics::from_content(&compare)?
            );
            assert_eq!(text.semantic_text()?, formula.semantic_text()?);
        }
        let mut parts = Vec::new();
        let mut width = 0.0_f64;
        for s in marked.split(r"\allowbreak") {
            let part = select(&Text::math(s))?;
            width = width.max(part.fit_width());
            parts.push(part);
        }
        let layout = bound(width + 1.)?;
        for text in [
            formula,
            unmarked.math_breaks(MathBreaks::RelationsAndBinary),
        ] {
            let selected = select(&text.clone().layout(layout.clone()))?.freeze_selected();
            assert_eq!(selected.lines.len(), 3, "{name}");
            for (line, part) in selected.lines.iter().zip(&parts) {
                assert_eq!(origins(line), origins(&part.lines[0]));
                assert_eq!(line.ink_quanta, part.lines[0].ink_quanta);
                assert_eq!(
                    line.logical_advance_quanta,
                    part.lines[0].logical_advance_quanta
                );
            }
            assert_eq!(selected.original_source(), text.as_str());
        }
        let xml = Text::from_markup(
            "<math><mn>12</mn><mo>=</mo><mn>333</mn></math>",
            TextSyntax::Mathml,
        )?
        .math_breaks(MathBreaks::Relations);
        let native = Text::math("12=333").math_breaks(MathBreaks::Relations);
        let width = select(&Text::math("12="))?
            .fit_width()
            .max(select(&Text::math("333"))?.fit_width())
            + 1.;
        let a = select(&xml.layout(bound(width)?))?;
        let b = select(&native.layout(bound(width)?))?;
        assert_eq!(a.lines.len(), 2);
        assert_eq!(
            crate::TextMetrics::from_content(&a)?,
            crate::TextMetrics::from_content(&b)?
        );
    }
    Ok(())
}

#[test]
fn reflow_reuses_admission_and_keeps_equal_looking_leaves_distinct() -> Result<()> {
    let env = controlled(1200, 100, 6);
    let first = TextRun::Math(r"1\allowbreak 22".into());
    let second = TextRun::Math(r"1\allowbreak 22".into());
    let text = Text::runs(vec![first, second]);
    let wide = selected(&text, env.clone(), "Math")?;
    let before = canonical::FONT_SOURCE_ADMISSIONS.with(std::cell::Cell::get);
    let widths = wide.intrinsic_from_analysis(2)?;
    assert_eq!(widths.hard_width_quanta, 24 * PX);
    assert_eq!(widths.natural_width_quanta, 70 * PX);
    let mut input = tests::input(&wide.source, 25 * PX, PhysicalTextAlignment::Start);
    input.stack = &wide.style.stack;
    input.font_size = wide.style.font_size;
    let plan = wide.reflow(input)?;
    assert!(plan.shares_analysis(&wide));
    assert_eq!(
        plan.lines.iter().map(display).collect::<Vec<_>>(),
        ["1", "22", "1", "22"]
    );
    assert_eq!(
        canonical::FONT_SOURCE_ADMISSIONS.with(std::cell::Cell::get),
        before
    );
    let frozen = plan.freeze_selected();
    env.operation()?.seal_fonts()?;
    for (i, line) in frozen.lines.iter().enumerate() {
        let fragment = &line.objects[0].runs[0];
        let TextRun::Math(actual) = &fragment.source.declaration else {
            panic!()
        };
        for (j, run) in text.parts().iter().enumerate() {
            let TextRun::Math(original) = run else {
                panic!()
            };
            assert_eq!(
                std::ptr::eq(actual.formula()?, original.formula()?),
                i / 2 == j
            );
        }
        env.validate_admitted_text(
            &fragment.run.style.as_ref().unwrap().stack,
            &fragment.source.pairs[0],
            &fragment.source.display,
        )?;
    }
    Ok(())
}
