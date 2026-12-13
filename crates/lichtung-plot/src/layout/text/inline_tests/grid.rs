//! Physical coordinates and sparse source cells in a frozen math grid.
use super::stretch::controlled;
use super::*;
use crate::text::MathStyle;

const PX: i64 = 1024;

fn grid_plan(s: &str) -> Result<ResolvedTextPlan> {
    selected(&Text::math(s), controlled(1200, 100, 6), "Math")
}

#[test]
fn ruled_array_aligns_both_edges_and_centers_on_actual_column_maxima() -> Result<()> {
    // At 20px the face advances 12px, A/D = 16/4, leading = 2, axis = 5.
    let source = r"\begin{array}{|l||cr|}111&2&3\\1&22&333\end{array}";
    let plan = grid_plan(source)?.freeze_selected();
    let line = &plan.lines[0];
    let obj = &line.objects[0];
    assert_eq!(obj.rules.len(), 4);
    for (rule, x) in obj.rules.iter().zip([0, 57, 60, 161]) {
        assert_eq!(
            rule.bounds,
            TextInkBounds {
                left: x * PX,
                right: (x + 1) * PX,
                top: 26 * PX,
                bottom: -16 * PX
            }
        );
    }
    // Check painted origins rather than the intermediate grid slots.
    assert_eq!(obj.runs.len(), 6);
    for (run, (x, y)) in obj.runs.iter().zip([
        (11, 10),
        (77, 10),
        (139, 10),
        (11, -12),
        (71, -12),
        (115, -12),
    ]) {
        let glyph = &run.run.glyphs[0];
        assert_eq!(
            (glyph.glyph_origin_x_quanta, glyph.glyph_origin_y_quanta),
            (x * PX, y * PX)
        );
    }
    Ok(())
}

#[test]
fn row_extents_come_from_independent_cells_and_clear_all_rules() -> Result<()> {
    let upper = r"\overline{\overline{1}}";
    let lower = r"\underline{\underline{2}}";
    let up = grid_plan(upper)?;
    let down = grid_plan(lower)?;
    let above = up.lines[0].objects[0].ascent;
    let below = down.lines[0].objects[0].descent;
    assert!(above > 16 * PX && below > 4 * PX);
    let plan = grid_plan(&format!(
        r"\begin{{array}}{{l|r}}{upper}&{lower}\\{lower}&{upper}\end{{array}}"
    ))?;
    let obj = &plan.lines[0].objects[0];
    let rows = &obj.grids[0].rows;
    let separator = obj.rules[0].bounds;
    assert_eq!(obj.rules.len(), 9);
    assert_eq!(separator.top - rows[0][0].baseline, above);
    assert_eq!(rows[1][1].baseline - separator.bottom, below);
    assert_eq!(
        rows[0][0].baseline - rows[1][1].baseline,
        above + below + 2 * PX
    );
    for row in rows {
        assert_eq!(row[0].baseline, row[1].baseline);
    }
    let upper_bottom = obj.rules[1..5]
        .iter()
        .map(|r| r.bounds.bottom)
        .min()
        .unwrap();
    let lower_top = obj.rules[5..].iter().map(|r| r.bounds.top).max().unwrap();
    assert!(upper_bottom >= lower_top + 2 * PX);
    Ok(())
}

#[test]
fn only_ruled_arrays_require_separator_thickness_even_when_hidden_on_overflow() -> Result<()> {
    let env = PreparedFontEnvironment::synthetic_faces(&[("Bare", &['1', '2'])]);
    let plain = selected(
        &Text::math(r"\begin{array}{lr}1&2\end{array}"),
        env.clone(),
        "Bare",
    )?;
    assert!(plain.lines[0].objects[0].rules.is_empty());
    let narrow = TextLayout::default()
        .bounds(TextBounds::new(Some(1.), None, None)?)
        .overflow(TextOverflow::hide());
    let unsupported = Text::math(r"\begin{array}{l|r}1&2\end{array}").layout(narrow);
    let error = selected(&unsupported, env, "Bare").unwrap_err().to_string();
    assert!(
        error.contains("array separator") && error.contains("face"),
        "{error}"
    );
    Ok(())
}

#[test]
fn alignment_points_are_real_glyph_origins_in_each_pair() -> Result<()> {
    for (tag, spec, gap) in [("aligned", "", 20 * PX), ("alignedat", "{2}", 0)] {
        let source = format!(r"\begin{{{tag}}}{spec}1&=222&22&=3\\111&=3&1&=22\end{{{tag}}}");
        let plan = grid_plan(&source)?;
        let obj = &plan.lines[0].objects[0];
        let equals: Vec<_> = obj
            .runs
            .iter()
            .filter(|f| f.source.display == "=")
            .map(|f| &f.run.glyphs[0])
            .collect();
        assert_eq!(equals.len(), 4);
        let rows = &obj.grids[0].rows;
        assert_eq!(rows[0][2].x - (rows[0][1].x + rows[0][1].advance), gap);
        for i in 0..2 {
            let col = i * 2;
            assert_eq!(
                rows[0][col].x + rows[0][col].advance,
                rows[1][col].x + rows[1][col].advance
            );
            assert_eq!(
                equals[i].glyph_origin_x_quanta,
                equals[i + 2].glyph_origin_x_quanta
            );
            assert_eq!(equals[i].glyph_origin_x_quanta, rows[0][col + 1].x);
            assert_eq!(
                equals[i + 2].glyph_origin_y_quanta,
                rows[1][col + 1].baseline
            );
        }
        assert_eq!(rows[0][0].x, 24 * PX);
        assert_eq!(rows[1][0].x, 0);
        assert!(rows[0][1].advance > rows[1][1].advance);
    }
    Ok(())
}

#[test]
fn compact_grids_do_not_apply_script_scale_twice_in_a_limit() -> Result<()> {
    let font = controlled(1200, 100, 6);
    let text = Text::math(r"\sum_{\substack{1\\2_3}}\begin{smallmatrix}1&2\\3&1\end{smallmatrix}")
        .math_style(MathStyle::Display);
    let plan = selected(&text, font, "Math")?;
    let obj = &plan.lines[0].objects[0];
    assert_eq!(obj.grids.len(), 2);
    let op = obj.runs[0].run.ink_quanta.unwrap();
    assert!(obj.runs[1].run.ink_quanta.unwrap().top <= op.bottom);
    for (i, f) in obj.runs.iter().enumerate().skip(1) {
        assert_eq!(
            f.run.style.as_ref().unwrap().size,
            if i == 3 {
                ExactRational::new(1, 2)?
            } else {
                ExactRational::new(7, 10)?
            }
        );
    }
    Ok(())
}

#[test]
fn deep_and_sparse_grids_scale_with_authored_cells() -> Result<()> {
    let source = format!(
        "{}1{}",
        r"\begin{matrix}".repeat(8000),
        r"\end{matrix}".repeat(8000)
    );
    let deep = grid_plan(&source)?.freeze_selected();
    assert_eq!(deep.lines.len(), 1);
    assert_eq!(deep.lines[0].objects[0].grids.len(), 8000);
    assert_eq!(deep.lines[0].objects[0].runs.len(), 1);
    assert_eq!(deep.lines[0].logical_advance_quanta, 12 * PX);
    let pairs = isize::MAX as usize / std::mem::size_of::<usize>() / 2;
    let aligned = |n| {
        grid_plan(&format!(
            r"\begin{{alignedat}}{{{n}}}1&=22\\11&=3\end{{alignedat}}"
        ))
    };
    let sparse = aligned(pairs)?;
    let one = aligned(1)?;
    assert_eq!(
        crate::TextMetrics::from_content(&sparse)?,
        crate::TextMetrics::from_content(&one)?
    );
    assert!(aligned(usize::MAX).is_err());
    let ragged = grid_plan(&format!(
        r"\begin{{matrix}}{}1{}\end{{matrix}}",
        "&".repeat(2048),
        r"\\1".repeat(2048)
    ))?;
    let obj = &ragged.lines[0].objects[0];
    assert_eq!(obj.grids[0].rows.iter().map(Vec::len).sum::<usize>(), 4097);
    assert_eq!(
        ragged.lines[0].logical_advance_quanta,
        (2048 * 20 + 24) * PX
    );
    assert_eq!(obj.ascent + obj.descent, (2049 * 20 + 2048 * 2) * PX);
    Ok(())
}

#[test]
fn fit_recomputes_the_column_maximum_when_fixed_space_overtakes_em_width() -> Result<()> {
    let env = controlled(1200, 100, 6);
    let select = |text: &Text| selected(text, env.clone(), "Math");
    let source = r"\begin{array}{r|l}11&1\\\hspace{12bp}&1\end{array}";
    let style = TextRunStyle::default().offset(2., 0.)?;
    let formula = Text::runs(vec![TextRun::Math(source.into()).style(style)]);
    let origin = 2 * PX;
    let original = select(&formula)?;
    let rows = &original.lines[0].objects[0].grids[0].rows;
    assert_eq!(rows[0][0].x, origin);
    assert_eq!(rows[1][0].x, origin + 8 * PX);
    let fitted = select(
        &formula.layout(
            TextLayout::default()
                .bounds(TextBounds::new(Some(33.), None, None)?)
                .fit(TextFit::shrink_to(8.)?),
        ),
    )?
    .freeze_selected();
    let obj = &fitted.lines[0].objects[0];
    let rows = &obj.grids[0].rows;
    assert_eq!(rows[1][0].advance, 16 * PX);
    assert_eq!(rows[1][0].x, origin);
    assert!(rows[0][0].x > origin);
    assert!((rows[0][0].x + rows[0][0].advance - origin - 16 * PX).abs() <= 1);
    assert_eq!(rows[0][1].x, rows[1][1].x);
    assert!(obj.rules[0].bounds.left > origin + 16 * PX);
    assert!(obj.rules[0].bounds.right < rows[0][1].x);
    Ok(())
}
