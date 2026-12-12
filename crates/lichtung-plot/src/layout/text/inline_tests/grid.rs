//! Physical coordinates and sparse source cells in a frozen math grid.
use super::stretch::controlled;
use super::*;
use crate::text::{math::Kind, MathStyle};
use inline::boxes::stretch::{Record, Role};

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
    let grid = &obj.grids[0];
    assert_eq!(grid.first_rule, 0);
    assert_eq!(line.logical_advance_quanta, 162 * PX);
    assert_eq!((obj.ascent, obj.descent), (26 * PX, 16 * PX));
    assert_eq!(obj.rules.len(), 4);
    for (rule, x) in obj.rules.iter().zip([0, 57, 60, 161]) {
        assert_eq!(rule.node, grid.node);
        assert_eq!(rule.before_run, 0);
        assert_eq!(rule.formula, grid.formula);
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
    assert_eq!(
        line.ink_quanta,
        Some(TextInkBounds {
            left: 0,
            right: 162 * PX,
            top: 26 * PX,
            bottom: -16 * PX
        })
    );
    assert_eq!(obj.runs.len(), 6);
    for ((cell, run), (x, y, n)) in grid.rows.iter().flatten().zip(&obj.runs).zip([
        (11, 10, 3),
        (77, 10, 1),
        (139, 10, 1),
        (11, -12, 1),
        (71, -12, 2),
        (115, -12, 3),
    ]) {
        let glyph = &run.run.glyphs[0];
        assert_eq!(
            (cell.x, cell.baseline, cell.advance),
            (x * PX, y * PX, n * 12 * PX)
        );
        assert_eq!(
            (glyph.glyph_origin_x_quanta, glyph.glyph_origin_y_quanta),
            (cell.x, cell.baseline)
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
fn authored_slots_survive_freezing_without_filling_the_ragged_tail() -> Result<()> {
    let native = Text::math(r"\begin{matrix}1&&3\\2&\\1\end{matrix}");
    let xml = Text::from_markup(
        concat!(
            "<math><mtable>",
            "<mtr><mtd><mn>1</mn></mtd><mtd/><mtd><mn>3</mn></mtd></mtr>",
            "<mtr><mtd><mn>2</mn></mtd><mtd/></mtr>",
            "<mtr><mtd><mn>1</mn></mtd></mtr></mtable></math>"
        ),
        TextSyntax::Mathml,
    )?;
    let env = controlled(1200, 100, 6);
    let mut metrics = None;
    for text in [native, xml] {
        assert_eq!(text.semantic_text()?, "[1, , 3; 2, ; 1]");
        let plan = selected(&text, env.clone(), "Math")?.freeze_selected();
        let measured = crate::TextMetrics::from_content(&plan)?;
        assert_eq!(&measured, metrics.get_or_insert(measured.clone()));
        assert_eq!(measured.line_count(), 1);
        assert_eq!(measured.first_baseline(), measured.last_baseline());
        let obj = &plan.lines[0].objects[0];
        let grid = &obj.grids[0];
        assert_eq!(
            grid.rows.iter().map(Vec::len).collect::<Vec<_>>(),
            [3, 2, 1]
        );
        assert_eq!(grid.rows[0][1].advance, 0);
        assert_eq!(grid.rows[0][2].x, 52 * PX);
        assert_eq!(grid.rows[1][1].x, grid.rows[0][1].x);
        let TextRun::Math(leaf) = &grid.formula else {
            panic!()
        };
        let tree = leaf.formula()?;
        let Kind::Grid(source) = &tree.nodes[grid.node].kind else {
            panic!()
        };
        let mut runs = obj.runs.iter();
        for (row, original) in grid.rows.iter().zip(&source.rows) {
            for (cell, &id) in row.iter().zip(original) {
                assert_eq!(cell.node, id);
                let Kind::Row(atoms) = &tree.nodes[id].kind else {
                    panic!()
                };
                if atoms.is_empty() {
                    continue;
                }
                let run = runs.next().unwrap();
                assert_eq!(run.source.atoms[0].1, atoms[0]);
                assert_eq!(run.run.glyphs[0].glyph_origin_y_quanta, cell.baseline);
            }
        }
        assert!(runs.next().is_none());
        assert_eq!(
            obj.runs
                .iter()
                .map(|f| f.source.display.as_str())
                .collect::<Vec<_>>(),
            ["1", "3", "2", "1"]
        );
    }
    Ok(())
}

#[test]
fn zero_ink_cells_have_metrics_and_only_authored_separators_paint() -> Result<()> {
    let empty = grid_plan(r"\begin{matrix}&\\&\end{matrix}")?;
    let phantom = grid_plan(r"\begin{matrix}\phantom1&\\&\phantom2\end{matrix}")?;
    let lap = grid_plan(r"\begin{matrix}\rlap1&\\&\llap2\end{matrix}")?;
    for plan in [&empty, &phantom, &lap] {
        let obj = &plan.lines[0].objects[0];
        assert_eq!(obj.ascent + obj.descent, 42 * PX);
    }
    assert!(empty.lines[0].ink_quanta.is_none() && phantom.lines[0].ink_quanta.is_none());
    assert_eq!(phantom.lines[0].logical_advance_quanta, 44 * PX);
    assert_eq!(empty.lines[0].logical_advance_quanta, 20 * PX);
    assert_eq!(lap.lines[0].logical_advance_quanta, 20 * PX);
    assert!(lap.lines[0].ink_quanta.is_some());
    let rules = grid_plan(r"\begin{array}{||lc|r||}\phantom{1}\\\phantom{2}\end{array}")?;
    let obj = &rules.lines[0].objects[0];
    assert!(obj.runs.is_empty());
    assert_eq!(obj.rules.len(), 5);
    assert_eq!(
        obj.rules.last().unwrap().bounds.right,
        rules.lines[0].logical_advance_quanta
    );
    assert!(obj
        .rules
        .windows(2)
        .all(|w| w[0].bounds.right < w[1].bounds.left));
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
    for tag in ["aligned", "align*", "alignedat", "alignat*", "split"] {
        let spec = if tag.contains("at") { "{2}" } else { "" };
        let (tail, other) = if tag == "split" {
            ("", "")
        } else {
            ("&22&=3", "&1&=22")
        };
        let source = format!(r"\begin{{{tag}}}{spec}1&=222{tail}\\111&=3{other}\end{{{tag}}}");
        let plan = grid_plan(&source)?;
        let obj = &plan.lines[0].objects[0];
        let equals: Vec<_> = obj
            .runs
            .iter()
            .filter(|f| f.source.display == "=")
            .map(|f| &f.run.glyphs[0])
            .collect();
        let pairs = if tag == "split" { 1 } else { 2 };
        assert_eq!(equals.len(), 2 * pairs);
        let rows = &obj.grids[0].rows;
        for i in 0..pairs {
            let col = i * 2;
            assert_eq!(
                rows[0][col].x + rows[0][col].advance,
                rows[1][col].x + rows[1][col].advance
            );
            assert_eq!(
                equals[i].glyph_origin_x_quanta,
                equals[i + pairs].glyph_origin_x_quanta
            );
            assert_eq!(equals[i].glyph_origin_x_quanta, rows[0][col + 1].x);
            assert_eq!(
                equals[i + pairs].glyph_origin_y_quanta,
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
fn explicit_rows_display_operators_and_compact_stacks_keep_their_levels() -> Result<()> {
    for tag in ["gathered", "gather*", "equation*", "displaymath"] {
        let plan = grid_plan(&format!(r"\begin{{{tag}}}\sum\\111\end{{{tag}}}"))?;
        let obj = &plan.lines[0].objects[0];
        assert_eq!(obj.runs[0].construction.unwrap().role, Role::Operator);
        assert_eq!(obj.grids[0].rows[0][0].x, 10 * PX);
        assert_eq!(plan.lines.len(), 1);
    }
    let raw = grid_plan(r"1\\111\\2")?;
    assert_eq!(raw.lines.len(), 1);
    assert_eq!(raw.lines[0].objects[0].grids[0].rows[0][0].x, 12 * PX);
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
fn panel_body_limits_fit_or_elide_whole_grids_and_keep_rule_coordinates() -> Result<()> {
    let env = controlled(1200, 100, 6);
    let select = |t: &Text| selected(t, env.clone(), "Math");
    let source = r"\begin{array}{l||r}1&222\\33&2\end{array}";
    let paint = Color::rgb(11, 33, 99);
    let formula =
        TextRun::Math(source.into()).style(TextRunStyle::default().color(paint).offset(2., 3.)?);
    let panel = crate::layout::TextPanel::new("", Text::runs(vec![formula.clone()]))?;
    let body = panel.get_body();
    let natural = select(body)?;
    let width = natural.fit_width();
    let narrow = TextBounds::new(Some(width * 0.7), None, Some(1))?;
    let layout = TextLayout::default().bounds(narrow);
    let hidden = select(
        &body
            .clone()
            .layout(layout.clone().overflow(TextOverflow::hide())),
    )?;
    assert!(hidden.lines.is_empty());
    let fit = select(&body.clone().layout(layout.fit(TextFit::shrink_to(5.)?)))?.freeze_selected();
    assert!(fit.style.font_size < 20. && fit.lines.len() == 1);
    let grid = &fit.lines[0].objects[0];
    assert_eq!(grid.rules.len(), 2);
    assert_eq!(grid.grids[0].rows[0][0].x, 2 * PX);
    for rule in &grid.rules {
        assert_eq!(rule.paint, paint);
        assert!(rule.bounds.right - rule.bounds.left < PX);
    }
    let elision = TextLayout::default()
        .bounds(TextBounds::new(Some(width + 13.), None, Some(1))?)
        .overflow(TextOverflow::ellipsis(
            TextEllipsis::new(TextElision::End).marker("-"),
            TextFailure::Error,
        ));
    let marked =
        select(&Text::runs(vec![formula, "11111".into()]).layout(elision))?.freeze_selected();
    assert_eq!(marked.source, "\u{fffc}-");
    assert_eq!(marked.original_source(), format!("{source}11111"));
    assert_eq!(marked.lines[0].objects, natural.lines[0].objects);
    assert_eq!(select(body)?.lines, natural.lines);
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
    let huge = grid_plan(r"\begin{matrix}\hspace{100000000000000000em}\end{matrix}").unwrap_err();
    assert!(huge.to_string().contains("overflow"), "{huge}");
    Ok(())
}

#[test]
#[ignore = "requires installed Cambria Math and DejaVu Math TeX Gyre"]
fn installed_grid_fences_span_every_row_using_real_parts() -> Result<()> {
    let env = PreparedFontEnvironment::discover_system()?;
    for family in ["Cambria Math", "DejaVu Math TeX Gyre"] {
        let select = |s: &str| selected(&Text::math(s), env.clone(), family);
        let body = r"1&2\\3&4\\\frac{5}{6}&7\\8&9\\0&1\\2&3\\4&5\\6&7";
        let unwrapped = format!(r"\begin{{matrix}}{body}\end{{matrix}}");
        let matrix = select(&unwrapped)?;
        for (tag, left, right) in [
            ("pmatrix", "(", ")"),
            ("bmatrix", "[", "]"),
            ("Bmatrix", r"\{", r"\}"),
            ("vmatrix", "|", "|"),
            ("Vmatrix", r"\Vert", r"\Vert"),
            ("cases", r"\{", "."),
        ] {
            let source = format!(r"\begin{{{tag}}}{body}\end{{{tag}}}");
            let plan = select(&source)?.freeze_selected();
            let obj = &plan.lines[0].objects[0];
            assert_eq!(plan.lines.len(), 1);
            assert_eq!(obj.grids[0].rows.len(), 8);
            if tag == "cases" {
                assert!(obj.grids[0]
                    .rows
                    .iter()
                    .all(|row| row[0].x == obj.grids[0].rows[0][0].x
                        && row[1].x == obj.grids[0].rows[0][1].x));
            } else {
                let manual = select(&format!(r"\left{left}{unwrapped}\right{right}"))?;
                assert_eq!(
                    crate::TextMetrics::from_content(&plan)?,
                    crate::TextMetrics::from_content(&manual)?
                );
            }
            for role in [Role::Left, Role::Right] {
                let parts: Vec<_> = obj
                    .runs
                    .iter()
                    .filter(|f| f.construction.is_some_and(|o| o.role == role))
                    .collect();
                if tag == "cases" && role == Role::Right {
                    assert!(parts.is_empty());
                    continue;
                }
                assert!(parts.len() > 1, "{family} {tag} {role:?}");
                let mut top = i64::MIN;
                let mut bottom = i64::MAX;
                for part in parts {
                    let origin = part.construction.unwrap();
                    assert!(matches!(origin.record, Record::Part(_)));
                    assert!(origin.extent >= origin.target);
                    assert_ne!(part.run.glyphs[0].glyph_id, 0);
                    assert_eq!(part.source.atoms[0].1, obj.grids[0].node);
                    let ink = part.run.ink_quanta.unwrap();
                    top = top.max(ink.top);
                    bottom = bottom.min(ink.bottom);
                }
                let content = matrix.lines[0].objects[0].ink.unwrap();
                assert!(
                    top >= content.top && bottom <= content.bottom,
                    "{family} {tag} {role:?}"
                );
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires installed Cambria Math and DejaVu Math TeX Gyre"]
fn installed_nested_alignment_and_empty_rule_ink_survive_freezing() -> Result<()> {
    let env = PreparedFontEnvironment::discover_system()?;
    for (family, em, thickness) in [
        ("Cambria Math", 2048, 133),
        ("DejaVu Math TeX Gyre", 1000, 64),
    ] {
        let source = r"\begin{aligned}x&=\begin{cases}\sqrt[3]{y}&y>0\\0&y=0\end{cases}\\x_{12}&=\begin{array}{|c||c|}\phantom1&\phantom2\\\phantom2&\phantom3\end{array}\end{aligned}";
        let plan = selected(&Text::math(source), env.clone(), family)?.freeze_selected();
        let obj = &plan.lines[0].objects[0];
        let [outer, cases, array] = obj.grids.as_slice() else {
            panic!("three nested grids")
        };
        let equals: Vec<_> = obj
            .runs
            .iter()
            .filter(|r| r.source.display == "=")
            .collect();
        assert_eq!(equals.len(), 3);
        for (row, part) in outer.rows.iter().zip([equals[0], equals[2]]) {
            let glyph = &part.run.glyphs[0];
            assert_eq!(glyph.glyph_origin_x_quanta, outer.rows[0][1].x);
            assert_eq!(glyph.glyph_origin_y_quanta, row[0].baseline);
        }
        let rules = &obj.rules[array.first_rule..];
        assert_eq!(rules.len(), 4);
        assert!(cases.rows[1][0].baseline > rules[0].bounds.top);
        for rule in rules {
            assert_eq!(rule.node, array.node);
            assert_eq!(
                rule.bounds.right - rule.bounds.left,
                (thickness * 20 * PX + em / 2) / em
            );
            assert!(
                rule.bounds.top > array.rows[0][1].baseline
                    && rule.bounds.bottom < array.rows[1][1].baseline
            );
        }
        let panel = crate::layout::TextPanel::new(
            "",
            Text::math(source).layout(TextLayout::default().overflow(TextOverflow::hide())),
        )?;
        let theme = Theme::publication();
        let style = theme
            .typography()
            .get_composition()
            .get_body()
            .clone()
            .stack(canonical::named_stack(&[family]))?
            .font_size(20.)?;
        let body = panel.get_body();
        let narrow = TextBounds::new(Some(2.), None, None)?;
        assert!(body.measure_with(&style, narrow)?.is_hidden());
        let options = crate::operation::OperationOptions::default().with_interrupt_check(|phase| {
            if phase == crate::errors::OperationPhase::Layout {
                Err(Error::Cancelled)
            } else {
                Ok(())
            }
        });
        assert!(matches!(
            body.measure_with_options_with_operation(&style, None, &options),
            Err(Error::Cancelled)
        ));
        let retried = body.measure_with(&style, None)?;
        assert_eq!(retried, crate::TextMetrics::from_content(&plan)?);
    }
    Ok(())
}

#[test]
fn fit_recomputes_the_column_maximum_when_fixed_space_overtakes_em_width() -> Result<()> {
    let env = controlled(1200, 100, 6);
    let select = |text: &Text| selected(text, env.clone(), "Math");
    let formula = Text::math(r"\begin{array}{r|l}11&1\\\hspace{12bp}&1\end{array}");
    let original = select(&formula)?;
    let rows = &original.lines[0].objects[0].grids[0].rows;
    assert_eq!(rows[0][0].x, 0);
    assert_eq!(rows[1][0].x, 8 * PX);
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
    assert_eq!(rows[1][0].x, 0);
    assert!(rows[0][0].x > 0);
    assert!((rows[0][0].x + rows[0][0].advance - 16 * PX).abs() <= 1);
    assert_eq!(rows[0][1].x, rows[1][1].x);
    assert!(obj.rules[0].bounds.left > 16 * PX);
    assert!(obj.rules[0].bounds.right < rows[0][1].x);
    Ok(())
}
