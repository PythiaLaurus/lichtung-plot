//! Physical glyphs and coordinates of isolated mathematical rows.
use super::*;
use crate::{MathBreaks, MathDirection::RightToLeft, MathStyle};
use inline::boxes::stretch::{Record, Role};

fn rtl(source: &str) -> Text {
    Text::math(source).math_direction(RightToLeft)
}

fn fixture() -> PreparedFontEnvironment {
    let mut tables = stretch::math_tables(1200, 100, 6);
    let math = &mut tables.iter_mut().find(|t| t.0 == *b"MATH").unwrap().1;
    let info = u16::try_from(math.len()).unwrap();
    math[6..8].copy_from_slice(&info.to_be_bytes());
    math[70..72].copy_from_slice(&50u16.to_be_bytes()); // SpaceAfterScript
    math.extend(
        [
            8u16, 0, 0, 22, // GlyphInfo
            8, 1, 100, 0, 1, 1, 1, // italic correction for gid 1
            12, 1, 18, 24, 30, 36, 1, 1, 1, // four corner tables for gid 1
            0, 100, 0, 0, 60, 0, 0, 20, 0, 0, 10, 0,
        ]
        .into_iter()
        .flat_map(u16::to_be_bytes),
    );
    // Unequal hmtx advances and distinct glyphs for corresponding mirrors.
    // Only gid 1 has a vertical MATH construction. The native rtlm maps
    // radical and sum to 1. It must *not* run again on the mirror of '<'.
    let mut mapping = [
        ('1', 1),
        ('2', 2),
        ('3', 3),
        ('.', 4),
        ('4', 5),
        ('<', 6),
        ('>', 7),
        ('(', 3),
        (')', 1),
        ('[', 2),
        (']', 3),
        ('+', 6),
        ('=', 5),
        ('-', 1),
        ('𝑥', 1),
        ('𝑦', 2),
        ('s', 1),
        ('i', 2),
        ('n', 3),
        ('א', 4),
        ('ב', 5),
        ('√', 7),
        ('∑', 7),
        ('≤', 2),
        ('≥', 3),
        ('∈', 4),
        ('∋', 5),
    ];
    mapping.sort_unstable();
    let cmap = &mut tables.iter_mut().find(|t| t.0 == *b"cmap").unwrap().1;
    *cmap = [0u16, 1, 3, 10, 0, 12, 12, 0]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    let count = u32::try_from(mapping.len()).unwrap();
    for v in [16 + 12 * count, 0, count] {
        cmap.extend(v.to_be_bytes());
    }
    for (c, gid) in mapping {
        for v in [u32::from(c), u32::from(c), gid] {
            cmap.extend(v.to_be_bytes());
        }
    }
    let sub = [2u16, 8, 1, 1, 1, 1, 7]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    tables.push((*b"GSUB", shaping_tests::layout_table(&[(*b"rtlm", 1, sub)])));
    PreparedFontEnvironment::synthetic_shaping_fonts(vec![shaping_tests::sfnt(tables)])
}

fn measure(t: &Text) -> Result<ResolvedTextPlan> {
    selected(t, fixture(), "Math")
}

fn glyphs(line: &TextLinePlan) -> Vec<&PlannedGlyph> {
    let mut result: Vec<_> = line
        .objects
        .iter()
        .flat_map(|o| &o.runs)
        .flat_map(|f| &f.run.glyphs)
        .collect();
    result.sort_by_key(|g| g.glyph_origin_x_quanta);
    result
}

fn ids(line: &TextLinePlan) -> Vec<u16> {
    glyphs(line).iter().map(|g| g.glyph_id).collect()
}

#[test]
fn rtl_rows_shape_real_mirrors_once_and_keep_logical_tokens() -> Result<()> {
    for (source, expected) in [
        ("12<3", vec![3, 7, 1, 2]),
        ("12.34≤xy", vec![2, 1, 3, 1, 2, 4, 3, 5]),
        ("1≥2", vec![2, 2, 1]),
        ("12.34^2", vec![2, 1, 2, 4, 3, 5]),
        (r"1\allowbreak2^3", vec![3, 1, 2]),
        (r"\sin(12)>3", vec![3, 6, 3, 1, 2, 1, 1, 2, 3]),
        (r"1\in2", vec![2, 5, 1]),
        (r"1\allowbreak2<3", vec![3, 7, 1, 2]),
        (r"1+\text{אב12}", vec![1, 2, 5, 4, 6, 1]),
        (r"1+\operatorname{sin}", vec![1, 2, 3, 6, 1]),
    ] {
        let text = rtl(source);
        let plan = measure(&text)?;
        let frozen = plan.freeze_selected();
        assert!(frozen.shares_content(&plan));
        assert_eq!(ids(&frozen.lines[0]), expected, "{source}");
        assert_eq!(frozen.original_source(), source);
        for fragment in &frozen.lines[0].objects[0].runs {
            assert_eq!(fragment.source.declaration, text.parts()[0]);
            for g in &fragment.run.glyphs {
                assert!(g.ink_quanta.is_some() && g.x_advance_quanta > 0);
                assert!(fragment
                    .source
                    .atoms
                    .iter()
                    .any(|a| a.0 == g.cluster as usize));
            }
        }
    }
    let xml = "<math dir='rtl'><mn>12</mn><mo>&lt;</mo><mi>sin</mi></math>";
    let text = Text::from_markup(xml, TextSyntax::Mathml)?;
    let p = measure(&text)?;
    assert_eq!(ids(&p.lines[0]), [1, 2, 3, 7, 1, 2]);
    let f = p.lines[0].objects[0]
        .runs
        .iter()
        .find(|f| f.run.glyphs[0].glyph_id == 7)
        .unwrap();
    let TextRun::Math(leaf) = &f.source.declaration else {
        panic!()
    };
    let tree = leaf.formula()?;
    let node = &tree.nodes[f.source.atoms[0].1];
    assert_eq!(&xml[tree.tokens[node.tokens.start].span.clone()], "&lt;");
    Ok(())
}

#[test]
fn admission_requires_the_mirrored_scalar_not_its_source_partner() -> Result<()> {
    let select = |chars: &[char]| {
        selected(
            &rtl("1<2"),
            PreparedFontEnvironment::synthetic_faces(&[("Base", chars)]),
            "Base",
        )
    };
    let plan = select(&['1', '2', '>'])?;
    assert_eq!(plan.lines[0].objects[0].runs[1].source.display, ">");
    let missing = select(&['1', '2', '<']).unwrap_err();
    assert!(missing.to_string().contains("U+003E"), "{missing}");
    Ok(())
}

#[test]
fn paragraph_only_orders_objects_and_physical_script_slots_keep_their_sides() -> Result<()> {
    for dir in [TextDirection::RightToLeft, TextDirection::LeftToRight] {
        let layout = TextLayout::default().direction(dir);
        for (text, expected) in [(Text::math("1<2"), [1, 6, 2]), (rtl("1<2"), [2, 7, 1])] {
            assert_eq!(
                ids(&measure(&text.layout(layout.clone()))?.lines[0]),
                expected
            );
        }
    }
    let ordinary = TextRun::scripts(TextRun::Math("1".into()))
        .left_subscript("2")
        .superscript("3");
    let p = measure(&Text::runs(vec![ordinary]).math_direction(RightToLeft))?;
    assert_eq!(ids(&p.lines[0]), [2, 1, 3]);
    let p = measure(&rtl(r"\prescript{3}{}{1}_2"))?;
    assert_eq!(ids(&p.lines[0]), [2, 1, 3]);
    let g = glyphs(&p.lines[0]);
    assert!(g[0].glyph_origin_y_quanta < 0 && g[2].glyph_origin_y_quanta > 0);
    let p = measure(&rtl(r"\prescript{3}{}{1}^2"))?;
    let g = glyphs(&p.lines[0]);
    // At 20 px, 50 units outside spacing; 490 units for script 2 and
    // 60 top-left kern. On the right, add 600 + 100 italic + 100 kern.
    assert_eq!(g[0].glyph_origin_x_quanta, 1024);
    assert_eq!(g[1].glyph_origin_x_quanta, 12 * 1024);
    assert_eq!(g[2].glyph_origin_x_quanta, 28 * 1024);
    let p = measure(&rtl(r"\sum_2^3").math_style(MathStyle::Display))?;
    let object = &p.lines[0].objects[0];
    assert_eq!(object.runs[0].construction.unwrap().base, 1);
    assert_eq!(object.runs[0].run.glyphs[0].glyph_id, 3);
    assert!(object.runs[1].run.glyphs[0].glyph_origin_y_quanta < 0);
    assert!(object.runs[2].run.glyphs[0].glyph_origin_y_quanta > 0);
    Ok(())
}

#[test]
fn rtl_constructions_use_the_mirrored_base_and_keep_rule_joins() -> Result<()> {
    let text = rtl(r"\left(\frac{1<2}{3+1}\right.");
    let plan = measure(&text)?;
    let object = &plan.lines[0].objects[0];
    let rule = object.rules[0].bounds;
    let mut parts = Vec::new();
    let mut above = Vec::new();
    let mut below = Vec::new();
    for f in &object.runs {
        let g = &f.run.glyphs[0];
        if let Some(origin) = f.construction {
            assert_eq!((origin.base, origin.role), (1, Role::Left));
            assert!(matches!(origin.record, Record::Part(_)));
            assert_eq!(g.glyph_id, 6);
            assert_eq!(g.glyph_origin_x_quanta, rule.right);
            parts.push(g.glyph_origin_y_quanta);
        } else if g.glyph_origin_y_quanta >= rule.top {
            above.push(g.glyph_id);
        } else {
            below.push(g.glyph_id);
        }
    }
    assert_eq!(above, [2, 7, 1]);
    assert_eq!(below, [1, 6, 3]);
    assert!(parts.len() > 2 && parts.windows(2).all(|p| p[0] < p[1]));
    let p = measure(&rtl(r"\sqrt[3]{1<2}"))?;
    let o = &p.lines[0].objects[0];
    let sign = o.runs.iter().find(|f| f.construction.is_some()).unwrap();
    assert_eq!(sign.construction.unwrap().base, 1);
    assert_eq!(
        sign.run.glyphs[0].glyph_origin_x_quanta,
        o.rules[0].bounds.right
    );
    assert_eq!(o.rules[0].bounds.left, 0);
    assert!(o.runs[0].run.glyphs[0].glyph_origin_x_quanta > o.rules[0].bounds.right);
    let missing =
        selected(&rtl(r"\sqrt{1}"), stretch::controlled(1200, 100, 6), "Math").unwrap_err();
    assert!(missing.to_string().contains("radical"));
    Ok(())
}

#[test]
fn grids_keep_logical_cell_identity_moving_columns_and_separators() -> Result<()> {
    for spec in ["matrix", "aligned", "array"] {
        let columns = if spec == "array" { "{|c||c}" } else { "" };
        let p = measure(&rtl(&format!(
            r"\begin{{{spec}}}{columns}1&22\\33&1\end{{{spec}}}"
        )))?;
        let o = &p.lines[0].objects[0];
        let rows = &o.grids[0].rows;
        assert!(rows[0][0].baseline > rows[1][0].baseline);
        for row in rows {
            assert!(row[0].x > row[1].x + row[1].advance);
            assert_eq!(row[0].baseline, row[1].baseline);
        }
        if spec == "aligned" {
            assert_eq!(rows[0][0].x, rows[1][0].x);
            assert_eq!(
                rows[0][1].x + rows[0][1].advance,
                rows[1][1].x + rows[1][1].advance
            );
        }
        if spec == "array" {
            assert_eq!(o.rules.len(), 3);
            assert_eq!(o.rules[0].bounds.right, p.lines[0].logical_advance_quanta);
            assert!(o.rules[1].bounds.right < rows[1][0].x);
            assert!(o.rules[2].bounds.right < o.rules[1].bounds.left);
            assert!(o.rules[2].bounds.left > rows[0][1].x + rows[0][1].advance);
        }
    }
    Ok(())
}

#[test]
fn deep_selected_intervals_keep_break_and_elision_provenance() -> Result<()> {
    let source = format!("1<{}2{}+3", "{".repeat(8000), "}".repeat(8000));
    let text = rtl(&source).math_breaks(MathBreaks::RelationsAndBinary);
    let bounds = TextLayout::default().bounds(TextBounds::new(Some(40.), None, None)?);
    let p = measure(&text.clone().layout(bounds.clone()))?.freeze_selected();
    assert_eq!(
        p.lines.iter().map(ids).collect::<Vec<_>>(),
        [vec![7, 1], vec![6, 2], vec![3]]
    );
    for (i, line) in p.lines.iter().enumerate() {
        assert_eq!(line.objects[0].pieces, i..i + 1);
    }
    let ellipsis = TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End).marker("-"),
        TextFailure::Error,
    );
    let layout = bounds
        .bounds(TextBounds::new(Some(44.), None, Some(1))?)
        .overflow(ellipsis);
    let view = measure(&text.layout(layout))?.freeze_selected();
    assert_eq!(view.original_source(), source);
    assert_eq!(view.lines[0].objects[0].pieces, 0..1);
    assert_eq!(ids(&view.lines[0]), [7, 1]);
    assert_eq!(view.lines[0].runs.len(), 1);
    Ok(())
}

#[test]
#[ignore = "requires installed DejaVu Math TeX Gyre"]
fn installed_rtl_math_matches_native_mirror_glyphs() -> Result<()> {
    let env = PreparedFontEnvironment::discover_system()?;
    let select = |t: &Text| selected(t, env.clone(), "DejaVu Math TeX Gyre");
    for (source, physical) in [
        ("12.34<xy", "yx>12.34"),
        (r"\left[1<2\right)", r"\left(2>1\right]"),
        ("1≤2", "2≥1"),
        ("1≥2", "2≤1"),
    ] {
        let p = select(&rtl(source))?;
        let reference = select(&Text::math(physical))?;
        assert_eq!(ids(&p.lines[0]), ids(&reference.lines[0]));
        let xs = |l: &TextLinePlan| {
            glyphs(l)
                .iter()
                .map(|g| g.glyph_origin_x_quanta)
                .collect::<Vec<_>>()
        };
        assert_eq!(xs(&p.lines[0]), xs(&reference.lines[0]));
    }
    Ok(())
}
