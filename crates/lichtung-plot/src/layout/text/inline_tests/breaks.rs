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
fn real_line_ends_consume_only_selected_glue_and_never_add_source_breaks() -> Result<()> {
    let source = "1+2=3";
    let formula = Text::math(source);
    let combined = formula.clone().math_breaks(MathBreaks::RelationsAndBinary);
    let no_wrap = bound(30.)?
        .wrapping(TextWrapping::NoSoftWrap)
        .overflow(TextOverflow::hide());
    assert!(measure(&combined.clone().layout(no_wrap))?.lines.is_empty());
    let reference = measure(&formula)?;
    let wide = measure(&combined)?;
    assert_eq!(origins(&wide.lines[0]), origins(&reference.lines[0]));
    assert_eq!(
        wide.lines[0].logical_advance_quanta,
        reference.lines[0].logical_advance_quanta
    );
    let wrapped = measure(&combined.layout(bound(30.)?))?;
    assert_eq!(
        wrapped.lines.iter().map(display).collect::<Vec<_>>(),
        ["1+", "2=", "3"]
    );
    assert_eq!(wrapped.original_source(), source);
    assert!(!wrapped.source.contains('\n'));
    // At a line edge there is no neighbour for operator glue.
    for (line, piece) in wrapped.lines.iter().zip(["1+", "2=", "3"]) {
        let independent = measure(&Text::math(piece))?;
        assert_eq!(origins(line), origins(&independent.lines[0]));
        assert_eq!(
            line.logical_advance_quanta,
            independent.lines[0].logical_advance_quanta
        );
    }
    Ok(())
}

#[test]
fn mixed_rtl_moves_one_math_interval_without_reversing_it() -> Result<()> {
    let source = r"1\allowbreak2\allowbreak3\allowbreak1";
    let text = Text::runs(vec!["א".into(), TextRun::Math(source.into()), "ב".into()]);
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
fn nested_controls_never_create_outer_lines() -> Result<()> {
    let policy = MathBreaks::RelationsAndBinary;
    // Unary signs, bare paired delimiters and structural boxes use
    // different rules for suppressing otherwise legal outer cuts.
    for source in ["-1", r"1[1+\allowbreak2]^3", r"\frac{1=\allowbreak2}{1+2}"] {
        let text = Text::math(source).math_breaks(policy);
        let full = measure(&text)?;
        assert_eq!(full.lines[0].objects[0].pieces, 0..1, "{source}");
    }
    let bars = Text::math("|1+2|=3+1").math_breaks(policy);
    let wrapped = measure(&bars.layout(bound(88.)?))?;
    assert_eq!(
        wrapped.lines.iter().map(display).collect::<Vec<_>>(),
        ["|1+2|=", "3+1"]
    );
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
    let text = Text::runs(vec![run]).layout(bound(19.)?);
    let TextRun::Math(leaf) = &text.parts()[0] else {
        panic!()
    };
    let tree = leaf.formula()?;
    let frozen = measure(&text)?.freeze_selected();
    assert_eq!(frozen.original_source(), source);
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
    let narrow = bound(90.)?.overflow(TextOverflow::hide());
    // Expansion inserts a discretionary cut *inside* a multi-mark cluster.
    let raw = Text::math("11111\u{308}\u{301}22222");
    let text = Text::math(r"11111\cut 22222")
        .math_macros([(r"\cut", "\\allowbreak\\allowbreak \u{308}\u{301}")])?;
    let wide = measure(&text)?;
    let reference = measure(&raw)?;
    assert_eq!(wide.lines[0].objects[0].pieces, 0..1);
    assert_eq!(
        wide.lines[0].objects[0].runs[0].run,
        reference.lines[0].objects[0].runs[0].run
    );
    assert_eq!(text.semantic_text()?, raw.semantic_text()?);
    assert!(measure(&text.clone().layout(narrow.clone()))?
        .lines
        .is_empty());

    let layout = TextLayout::default()
        .bounds(TextBounds::new(Some(90.), None, Some(1))?)
        .overflow(TextOverflow::ellipsis(
            TextEllipsis::new(TextElision::End).marker("-"),
            TextFailure::Error,
        ));
    let plan = measure(&text.clone().layout(layout))?.freeze_selected();
    assert_eq!(plan.original_source(), text.as_str());
    assert!(plan.lines[0].objects.is_empty());
    assert_eq!(plan.source, "-");

    let after = Text::math("11111\u{308}\u{301}\\allowbreak 22222").layout(narrow);
    let plan = measure(&after)?;
    assert_eq!(
        plan.lines.iter().map(display).collect::<Vec<_>>(),
        ["11111\u{308}\u{301}", "22222"]
    );
    Ok(())
}

#[test]
fn marked_operators_keep_spacing_and_script_bases_through_nested_commands() -> Result<()> {
    let whole = Text::math("1111+\u{301}22222");
    let raw = measure(&whole)?;
    for text in [
        whole.math_breaks(MathBreaks::Binary),
        Text::math("1111+\\allowbreak \u{301}22222").math_breaks(MathBreaks::Binary),
    ] {
        let full = measure(&text)?;
        assert_eq!(origins(&full.lines[0]), origins(&raw.lines[0]));
        assert_eq!(full.lines[0].objects[0].pieces, 0..1);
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
    let explicit = Text::math(r"1\allowbreak2\allowbreak3");
    let wide = select(&explicit)?;
    let merged = &wide.lines[0].objects[0].runs;
    assert_eq!(merged.len(), 1);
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
    // The middle view keeps two disjoint pieces, including each
    // invisible suffix, without assigning the marker a source span.
    let layout = TextLayout::default()
        .bounds(TextBounds::new(Some(37.), None, Some(1))?)
        .overflow(TextOverflow::ellipsis(
            TextEllipsis::new(TextElision::Middle).marker("-"),
            TextFailure::Error,
        ));
    let plan = measure(&text.layout(layout))?.freeze_selected();
    let line = &plan.lines[0];
    assert_eq!(display(line), "1\u{034f}3\u{fe0f}");
    assert_eq!(
        line.objects
            .iter()
            .flat_map(|o| o.pieces.clone())
            .collect::<Vec<_>>(),
        [0, 2]
    );
    let map = plan.display_map.as_ref().unwrap();
    assert!(map
        .iter()
        .any(|f| f.original.is_none() && &plan.source[f.display.clone()] == "-"));
    assert_eq!(plan.original_source(), source);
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
