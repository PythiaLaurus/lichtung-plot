//! Exercise actual SFNT records, including MATH-only glyph IDs. No font
//! installation is needed for the directional selection and connector cases.
use super::*;
use crate::text::MathStyle;
use inline::boxes::stretch::Record;

fn words(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

pub(super) fn controlled(target: u16, minimum: u16, extender: u16) -> PreparedFontEnvironment {
    let tables = math_tables(target, minimum, extender);
    PreparedFontEnvironment::synthetic_shaping_fonts(vec![shaping_tests::sfnt(tables)])
}

pub(super) fn ligating_atoms() -> PreparedFontEnvironment {
    let mut tables = math_tables(1200, 100, 6);
    // All covered scalars map to glyph 1. Two inputs compose to glyph 4.
    let ligature = words(&[1, 18, 1, 8, 1, 4, 4, 2, 1, 1, 1, 1]);
    tables.push((
        *b"GSUB",
        shaping_tests::layout_table(&[(*b"ccmp", 4, ligature)]),
    ));
    PreparedFontEnvironment::synthetic_shaping_fonts(vec![shaping_tests::sfnt(tables)])
}

pub(super) fn math_tables(target: u16, minimum: u16, extender: u16) -> Vec<([u8; 4], Vec<u8>)> {
    let bytes = canonical::tests::build_test_font_with_coverage(
        "Math",
        &[
            '(', ')', '+', '-', '1', '2', '3', '=', '[', ']', 'i', 'n', 's', 'x', '|', '\u{301}',
            '\u{308}', 'א', 'ב', '‖', '\u{20d7}', '∑', '−', '√', '⏞', '⏟', '𝑓', '𝑖',
        ],
    );
    let raw = ttf_parser::RawFace::parse(&bytes, 0).unwrap();
    let mut tables: Vec<_> = raw
        .table_records
        .into_iter()
        .map(|record| {
            let mut data = raw.table(record.tag).unwrap().to_vec();
            let tag = record.tag.0.to_be_bytes();
            let dimensions = [
                (500, 700),
                (500, 1000),
                (500, 1400),
                (1000, 200),
                (1400, 200),
                (500, 600),
                (600, 200),
            ];
            match &tag {
                b"glyf" => {
                    let rect = data.clone();
                    data.clear();
                    for (width, height) in dimensions {
                        let mut g = rect.clone();
                        for (i, v) in [
                            (6, width),
                            (8, height),
                            (20, width),
                            (24, -width),
                            (30, height),
                        ] {
                            g[i..i + 2].copy_from_slice(&i16::to_be_bytes(v));
                        }
                        data.extend(g);
                    }
                }
                b"loca" => data = words(&[0, 0, 17, 34, 51, 68, 85, 102, 119]),
                b"maxp" => data[4..6].copy_from_slice(&8u16.to_be_bytes()),
                b"hhea" => data[34..36].copy_from_slice(&8u16.to_be_bytes()),
                b"hmtx" => {
                    data = words(&[
                        500, 0, 600, 0, 700, 0, 800, 0, 1000, 0, 1400, 0, 500, 0, 600, 0,
                    ]);
                }
                _ => {}
            }
            (tag, data)
        })
        .collect();
    let mut math = words(&[1, 0, 10, 0, 224, 70, 50, 0, target]);
    math.resize(224, 0);
    for (field, val) in [
        (4, 100u16),
        (5, 250),
        (36, 100), // FractionNumeratorGapMin
        (38, 50),
        (39, 150), // FractionDenominatorGapMin
        (43, 100),
        (44, 50),
        (46, 90),
        (47, 60),
        (49, 100),
        (51, 50),
    ] {
        let start = 18 + (field - 4) * 4;
        math[start..start + 2].copy_from_slice(&val.to_be_bytes());
    }
    // Vertical and horizontal coverage both point at gid 1, with disjoint
    // fixed variants and different part records. No cmap for gids 2..7.
    math.extend(words(&[minimum, 14, 14, 1, 1, 20, 68, 1, 1, 1]));
    math.extend(words(&[
        12, 2, 2, 1000, 3, 1400, 75, 0, 3, 6, 0, 200, 600, 0, extender, 150, 150, 600, 1, 6, 200,
        0, 600, 0,
    ]));
    // Horizontal brace: the middle piece separates two extender records.
    math.extend(words(&[
        12, 2, 4, 1000, 5, 1400, 75, 0, 5, 7, 0, 200, 600, 0, extender, 150, 150, 600, 1, 7, 200,
        200, 600, 0, extender, 150, 150, 600, 1, 7, 200, 0, 600, 0,
    ]));
    tables.push((*b"MATH", math));
    tables
}

#[test]
fn invisible_output_is_not_inferred_from_glyph_id_advance_or_cluster() -> Result<()> {
    let mut tables = math_tables(1200, 100, 6);
    for (tag, data) in &mut tables {
        match &*tag {
            b"cmap" => {
                // Both space and visible '3' map to the same zero-advance,
                // empty glyph. '1' + VS1 selects glyph 4 via cmap format 14.
                *data = words(&[0, 2, 3, 10, 0, 20, 0, 5, 0, 72]);
                data.extend(words(&[12, 0, 0, 52, 0, 0, 0, 3]));
                for (scalar, glyph) in [(32, 3), (49, 1), (51, 3)] {
                    data.extend(words(&[0, scalar, 0, scalar, 0, glyph]));
                }
                data.extend(words(&[14, 0, 30, 0, 1]));
                data.extend([0, 0xfe, 0]);
                data.extend(words(&[0, 0, 0, 21, 0, 1]));
                data.extend([0, 0, 49, 0, 4]);
            }
            b"loca" => data[8..10].copy_from_slice(&34u16.to_be_bytes()),
            b"hmtx" => data[12..14].fill(0),
            _ => {}
        }
    }
    let env = PreparedFontEnvironment::synthetic_shaping_fonts(vec![shaping_tests::sfnt(tables)]);
    let plan = |s: &str| selected(&Text::math(s), env.clone(), "Math");
    for (source, gid) in [
        ("1\u{fe00}", 4),
        ("1\u{fe0f}", 1),
        ("1\u{200d}", 1),
        ("1\u{200c}", 1),
        ("1\u{034f}", 1),
    ] {
        let frozen = plan(source)?.freeze_selected();
        let fragment = &frozen.lines[0].objects[0].runs[0];
        assert_eq!(fragment.source.display, source);
        assert_eq!(fragment.source.atoms.len(), 2);
        assert_eq!(fragment.run.glyphs.len(), 1);
        assert_eq!(fragment.run.glyphs[0].glyph_id, gid);
    }
    for source in ["3", "3\u{200d}", "\u{200c}3", "1\u{034f}3"] {
        let error = plan(source).unwrap_err().to_string();
        assert!(
            error.contains("math glyph 3") && error.contains("no outline"),
            "{source:?}: {error}"
        );
    }
    Ok(())
}

#[test]
fn directional_fixed_records_and_assembly_are_selected_from_the_same_face() -> Result<()> {
    let env = controlled(1200, 100, 6);
    for (text, gid) in [
        (Text::math(r"\sum").math_style(MathStyle::Display), 3),
        (Text::math(r"\overbrace{11}"), 5),
    ] {
        let plan = selected(&text, env.clone(), "Math")?;
        let fragments = &plan.lines[0].objects[0].runs;
        let part = fragments.iter().find(|f| f.construction.is_some()).unwrap();
        let origin = part.construction.unwrap();
        assert_eq!(origin.record, Record::Variant(1));
        assert_eq!((origin.target, origin.extent), (1200, 1400));
        let glyph = &part.run.glyphs[0];
        assert_eq!(glyph.glyph_id, gid);
        let ink = glyph.ink_quanta.unwrap();
        if gid == 3 {
            assert_eq!(ink.top - ink.bottom, 28 * 1024);
            assert_eq!(ink.top + ink.bottom, 10 * 1024);
            assert_eq!(plan.lines[0].logical_advance_quanta, 16 * 1024);
        } else {
            assert_eq!(ink.right - ink.left, 28 * 1024);
            assert_eq!(plan.lines[0].logical_advance_quanta, 24 * 1024);
        }
    }
    let op = Text::math(r"\sum").math_style(MathStyle::Display);
    let assembled = selected(&op, controlled(2400, 100, 6), "Math")?;
    let runs = &assembled.lines[0].objects[0].runs;
    // 5*600 - 4*150 = 2400, 4*600 - 3*100 < 2400.
    assert_eq!(runs.len(), 5);
    for (i, f) in runs.iter().enumerate() {
        let origin = f.construction.unwrap();
        assert_eq!(origin.italic, 75);
        assert_eq!(origin.offset, i64::try_from(i).unwrap() * 450);
        assert_eq!(origin.overlap, if i == 0 { 0 } else { 150 });
        assert_eq!(origin.extent, 2400);
        assert_eq!(f.run.glyphs[0].glyph_id, 6);
    }
    assert_eq!(assembled.lines[0].logical_advance_quanta, 10 * 1024);
    for (bad, reason) in [
        (controlled(2400, 180, 6), "connector"),
        (controlled(2400, 100, 0), "glyph 0"),
        (controlled(2400, 100, 8), "glyph 8"),
    ] {
        let err = selected(&op, bad, "Math").unwrap_err().to_string();
        assert!(
            err.contains(reason) && err.contains("display operator"),
            "{err}"
        );
    }
    Ok(())
}

#[test]
fn controlled_radical_rule_degree_and_accent_clearance() -> Result<()> {
    let env = controlled(1200, 100, 6);
    let select = |text: &Text| selected(text, env.clone(), "Math");
    let text = Text::math(r"\sqrt[3]{1}");
    let plan = select(&text)?;
    let obj = &plan.lines[0].objects[0];
    let [degree, sign, body] = obj.runs.as_slice() else {
        panic!("one degree, radical, radicand")
    };
    let rule = obj.rules[0].bounds;
    assert_eq!(rule.top - rule.bottom, 1024);
    assert_eq!(rule.bottom - body.run.ink_quanta.unwrap().top, 2 * 1024);
    assert_eq!(rule.left, body.run.glyphs[0].glyph_origin_x_quanta);
    assert_eq!(rule.right - rule.left, 12 * 1024);
    assert_eq!(rule.top, sign.run.ink_quanta.unwrap().top);
    assert_eq!(
        degree.run.style.as_ref().unwrap().size,
        ExactRational::new(1, 2)?
    );
    for (command, gap, thickness) in [(r"\overline1", 2048, 1024), (r"\underline1", 1844, 1229)] {
        let plan = select(&Text::math(command))?;
        let obj = &plan.lines[0].objects[0];
        let rule = obj.rules[0].bounds;
        let ink = obj.runs[0].run.ink_quanta.unwrap();
        assert_eq!(rule.top - rule.bottom, thickness);
        assert_eq!((rule.bottom - ink.top).max(ink.bottom - rule.top), gap);
    }
    Ok(())
}

#[test]
fn missing_capabilities_only_reject_required_constructions() -> Result<()> {
    let env =
        PreparedFontEnvironment::synthetic_faces(&[("Bare", &['1', 'x', '√', '(', ')', 'ˆ'])]);
    let select = |s: &str| selected(&Text::math(s), env.clone(), "Bare");
    select(r"\hat1")?;
    select(r"\left(1\right)")?;
    for (s, why) in [
        (r"\sqrt{1}", "radical rule"),
        (r"\widehat{11}", "accent"),
        (r"\underline{1}", "rule"),
        (r"\left(\binom11\right)", "delimiter"),
    ] {
        let err = select(s).unwrap_err().to_string();
        assert!(err.contains(why), "{s}: {err}");
    }
    Ok(())
}

#[test]
fn overbrace_repeats_both_extenders_to_keep_the_middle_in_place() -> Result<()> {
    let plan = selected(
        &Text::math(r"\overbrace{11111}"),
        controlled(1200, 100, 6),
        "Math",
    )?;
    let parts: Vec<_> = plan.lines[0].objects[0]
        .runs
        .iter()
        .filter_map(|run| {
            run.construction
                .map(|origin| (origin.record, run.run.glyphs[0].glyph_origin_x_quanta))
        })
        .collect();
    // A single pair spans at most 2600 units; the five digits need 3000.
    assert_eq!(
        parts.iter().map(|p| p.0).collect::<Vec<_>>(),
        [0, 1, 1, 2, 3, 3, 4].map(Record::Part)
    );
    assert_eq!(parts[3].1 - parts[0].1, parts[6].1 - parts[3].1);
    Ok(())
}

#[test]
fn fit_reselects_for_an_absolute_target_without_changing_the_face() -> Result<()> {
    let env = controlled(1200, 100, 7);
    let text = Text::math(r"\overbrace{\hspace{12bp}}111");
    let original = selected(&text, env.clone(), "Math")?;
    let mark = &original.lines[0].objects[0].runs[0];
    assert_eq!(mark.run.glyphs[0].glyph_id, 4);
    let fit = selected(
        &text.layout(
            TextLayout::default()
                .bounds(TextBounds::new(Some(34.), None, None)?)
                .fit(TextFit::shrink_to(8.)?),
        ),
        env,
        "Math",
    )?
    .freeze_selected();
    let parts: Vec<_> = fit.lines[0].objects[0]
        .runs
        .iter()
        .filter(|f| f.construction.is_some())
        .collect();
    assert!(parts.len() > 1);
    for part in parts {
        assert_eq!(part.run.face, mark.run.face);
        assert_eq!(part.run.glyphs[0].glyph_id, 7);
        let origin = part.construction.unwrap();
        assert!(origin.target > 1400 && origin.extent >= origin.target);
    }
    Ok(())
}

#[test]
fn assembly_refuses_only_selectable_replay_and_paints_every_part() -> Result<()> {
    use crate::render::backend::{Backend, PlannedTextPlacement, Point2D, TextAnchor};
    use crate::render::svg_backend::SvgBackend;
    let env = controlled(2400, 100, 6);
    let value = Text::math(r"\sum")
        .math_style(MathStyle::Display)
        .alt_text("sum term");
    let plan = selected(&value, env.clone(), "Math")?;
    env.operation()?.seal_fonts()?;
    canonical::SealedTextVerifier::new(&env).validate_measured(&plan)?;
    let mut svg = SvgBackend::in_memory_with_fonts(100., 100., &env);
    svg.begin(100., 100.)?;
    svg.draw_planned_text(
        PlannedTextPlacement::baseline(Point2D::new(5., 50.), TextAnchor::Start, 0.),
        &plan,
    )?;
    svg.end()?;
    let (size, _, output) = svg.into_output().unwrap().into_parts();
    let message = output.validate_preserve_text().unwrap_err().to_string();
    assert!(
        message.contains("∑") && message.contains("assembled"),
        "{message}"
    );
    let bytes = output.derive_counted(size, output.count_bytes(size)?)?;
    let outline = std::str::from_utf8(&bytes).unwrap();
    assert_eq!(outline.matches("<path ").count(), 5);
    assert_eq!(outline.matches("sum term").count(), 1);
    assert!(!outline.contains("<text"));
    Ok(())
}
