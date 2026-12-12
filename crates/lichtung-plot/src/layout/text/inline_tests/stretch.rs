//! Exercise actual SFNT records, including MATH-only glyph IDs. No font
//! installation is needed for the directional selection and connector cases.
use super::*;
use crate::text::MathStyle;
use inline::boxes::stretch::{Record, Role};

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
        (38, 50),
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
    for (small, large, part) in [(2, 3, 6), (4, 5, 7)] {
        math.extend(words(&[
            12, 2, small, 1000, large, 1400, 75, 0, 3, part, 0, 200, 600, 0, extender, 150, 150,
            600, 1, part, 200, 0, 600, 0,
        ]));
    }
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
#[ignore = "requires installed Cambria Math and DejaVu Math TeX Gyre"]
fn installed_math_controls_retain_source_and_visible_glyphs() -> Result<()> {
    let env = PreparedFontEnvironment::discover_system()?;
    for family in ["Cambria Math", "DejaVu Math TeX Gyre"] {
        for (source, count) in [
            ("∅\u{fe00}", 1),
            ("0\u{fe00}", 1),
            ("1\u{200d}2", 2),
            ("1\u{200c}2", 2),
            ("1\u{fe0f}2", 2),
            ("1\u{034f}2", 2),
            ("A\u{200d}V", 2),
        ] {
            let text = Text::math(source);
            let plan = selected(&text, env.clone(), family)?.freeze_selected();
            assert_eq!(plan.original_source(), source);
            let runs = &plan.lines[0].objects[0].runs;
            assert_eq!(
                runs.iter().map(|r| r.run.glyphs.len()).sum::<usize>(),
                count,
                "{family}: {source:?}"
            );
            assert!(runs.iter().all(|r| r.source.declaration == text.parts()[0]
                && r.run.glyphs.iter().all(|g| g.ink_quanta.is_some())));
        }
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
    let xml = Text::from_markup(
        "<math><mroot><mn>1</mn><mn>3</mn></mroot></math>",
        TextSyntax::Mathml,
    )?;
    let xml = select(&xml)?;
    assert_eq!(
        crate::TextMetrics::from_content(&plan)?,
        crate::TextMetrics::from_content(&xml)?
    );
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
    let native = select(&Text::math(r"\binom12"))?;
    let general = select(&Text::math(r"\genfrac{(}{)}{0pt}{}{1}{2}"))?;
    assert!(native.lines[0].objects[0].rules.is_empty());
    assert_eq!(
        crate::TextMetrics::from_content(&native)?,
        crate::TextMetrics::from_content(&general)?
    );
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
#[ignore = "requires installed Cambria Math and DejaVu Math TeX Gyre"]
fn installed_stretch_assemblies() -> Result<()> {
    let env = PreparedFontEnvironment::discover_system()?;
    for (family, upem, axis, overlap, paren, root, brace) in [
        (
            "Cambria Math",
            2048,
            585,
            200,
            [1737, 1736, 1735],
            [1763, 3379, 4616],
            [4585, 4589, 4586, 4589, 4587],
        ),
        (
            "DejaVu Math TeX Gyre",
            1000,
            275,
            40,
            [3587, 3588, 3589],
            [4224, 4225, 4226],
            [3631, 3632, 3633, 3632, 3634],
        ),
    ] {
        let select = |s: &str| selected(&Text::math(s), env.clone(), family);
        let tall = format!("{}x{}", r"\dfrac{1}{".repeat(12), "}".repeat(12));
        for (source, symbol, gids, vertical) in [
            (format!(r"\left({tall}\right."), "(", &paren[..], true),
            (format!(r"\sqrt[3]{{{tall}}}"), "√", &root[..], true),
            (
                r"\overbrace{12345678901234567890}^{x}".to_owned(),
                "⏞",
                &brace[..],
                false,
            ),
        ] {
            let plan = select(&source)?.freeze_selected();
            let obj = &plan.lines[0].objects[0];
            let parts: Vec<_> = obj
                .runs
                .iter()
                .filter(|f| f.source.display == symbol)
                .collect();
            assert!(parts.len() > gids.len(), "{family} {source}");
            let mut end = 0;
            let mut bottom = i64::MAX;
            let mut top = i64::MIN;
            let mut counts = vec![0; gids.len()];
            for (index, p) in parts.iter().enumerate() {
                let origin = p.construction.unwrap();
                let Record::Part(k) = origin.record else {
                    panic!("expected assembly {origin:?}")
                };
                let k = usize::from(k);
                counts[k] += 1;
                let g = &p.run.glyphs[0];
                assert_eq!(g.glyph_id, gids[k]);
                assert_eq!(origin.offset, end - i64::from(origin.overlap));
                if index != 0 {
                    assert!(origin.overlap >= overlap);
                }
                end = origin.offset + i64::from(origin.length);
                let first = &parts[0].run.glyphs[0];
                let delta = if vertical {
                    g.glyph_origin_y_quanta - first.glyph_origin_y_quanta
                } else {
                    g.glyph_origin_x_quanta - first.glyph_origin_x_quanta
                };
                assert!((delta - origin.offset * 20 * 1024 / upem).abs() <= 1);
                let ink = g.ink_quanta.unwrap();
                bottom = bottom.min(ink.bottom);
                top = top.max(ink.top);
            }
            let origin = parts[0].construction.unwrap();
            assert!(end >= origin.target);
            assert_eq!(end, origin.extent);
            assert_eq!(counts[0], 1);
            assert_eq!(counts[gids.len() - 1], 1);
            if symbol == "(" {
                assert!((top + bottom - 2 * axis * 20 * 1024 / upem).abs() <= 2);
            }
            if symbol == "√" {
                assert_eq!(obj.rules[0].bounds.top, top);
            }
            if symbol == "⏞" {
                assert_eq!(counts[1], counts[3]);
                assert_eq!(counts[2], 1);
                assert!(obj.runs.last().unwrap().run.ink_quanta.unwrap().bottom > top);
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires installed Cambria Math and DejaVu Math TeX Gyre"]
fn installed_scripted_middles() -> Result<()> {
    let env = PreparedFontEnvironment::discover_system()?;
    for family in ["Cambria Math", "DejaVu Math TeX Gyre"] {
        let select = |s: &str| selected(&Text::math(s), env.clone(), family);
        let plan = select(r"\left.\frac{a}{b}\middle|_{0}^{1}\right]^{2}")?;
        let obj = &plan.lines[0].objects[0];
        let find = |s: &str| obj.runs.iter().find(|f| f.source.display == s).unwrap();
        let bar = find("|");
        assert_eq!(bar.construction.unwrap().role, Role::Middle);
        assert!(
            find("0").run.glyphs[0].glyph_origin_x_quanta
                < find("]").run.glyphs[0].glyph_origin_x_quanta
        );
        assert!(
            find("2").run.glyphs[0].glyph_origin_x_quanta
                > find("]").run.glyphs[0].glyph_origin_x_quanta
        );
        assert!(find("1").run.glyphs[0].glyph_origin_y_quanta > 0);
        assert!(find("0").run.glyphs[0].glyph_origin_y_quanta < 0);
    }
    Ok(())
}

#[test]
#[ignore = "requires installed Cambria Math and DejaVu Math TeX Gyre"]
fn installed_accents_cover_their_bases_and_retain_the_command() -> Result<()> {
    let env = PreparedFontEnvironment::discover_system()?;
    for family in ["Cambria Math", "DejaVu Math TeX Gyre"] {
        for command in [
            "hat",
            "tilde",
            "bar",
            "vec",
            "acute",
            "grave",
            "dot",
            "ddot",
            "dddot",
            "ddddot",
            "breve",
            "check",
            "ring",
            "mathring",
            "widehat",
            "widetilde",
            "widebar",
            "widevec",
            "overrightarrow",
            "overleftarrow",
            "overleftrightarrow",
            "overbrace",
            "underbrace",
        ] {
            let base = match command {
                "widehat" | "widetilde" => "ab",
                "widebar" | "widevec" | "overrightarrow" | "overleftarrow"
                | "overleftrightarrow" | "overbrace" | "underbrace" => "1234567890",
                _ => "x",
            };
            let source = format!(r"\{command}{{{base}}}");
            let plan = selected(&Text::math(&source), env.clone(), family)?;
            let runs = &plan.lines[0].objects[0].runs;
            assert!(runs.len() > 1, "{family} {command}");
            let ink = runs[0].run.ink_quanta.unwrap();
            for part in &runs[1..] {
                let mark = part.run.ink_quanta.unwrap();
                assert!(
                    if command == "underbrace" {
                        mark.top < ink.bottom
                    } else {
                        mark.bottom > ink.top
                    },
                    "{family} {source} {mark:?} {ink:?}"
                );
                let TextRun::Math(leaf) = &part.source.declaration else {
                    panic!()
                };
                let tree = leaf.formula()?;
                assert_eq!(
                    &tree.source[tree.nodes[part.source.atoms[0].1].span.clone()],
                    source
                );
                if command == "widehat" || command == "widetilde" {
                    assert_eq!(
                        part.source.display,
                        if command == "widehat" {
                            "\u{302}"
                        } else {
                            "\u{303}"
                        }
                    );
                    assert!(matches!(
                        part.construction.unwrap().record,
                        Record::Variant(_)
                    ));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn frozen_constructs_keep_admission_color_position_and_atomic_elision() -> Result<()> {
    let env = controlled(1200, 100, 7);
    let select = |t: &Text| selected(t, env.clone(), "Math");
    let paint = Color::rgb(21, 31, 41);
    let source = r"\sqrt[3]{\overbrace{111111}^{2}}";
    let formula =
        TextRun::Math(source.into()).style(TextRunStyle::default().color(paint).offset(2., 3.)?);
    let bare = Text::runs(vec![formula.clone()]);
    let initial = select(&bare)?;
    let width = initial.fit_width();
    let fit = select(
        &bare.layout(
            TextLayout::default()
                .bounds(TextBounds::new(Some(width * 0.7), None, None)?)
                .fit(TextFit::shrink_to(5.)?),
        ),
    )?
    .freeze_selected();
    assert!(fit.style.font_size < 20.);
    assert_eq!(fit.lines[0].objects[0].rules.len(), 1);
    let layout = TextLayout::default()
        .bounds(TextBounds::new(Some(width + 13.), None, None)?)
        .overflow(TextOverflow::ellipsis(
            TextEllipsis::new(TextElision::End).marker("-"),
            TextFailure::Error,
        ));
    let shortened =
        select(&Text::runs(vec![formula, "11111".into()]).layout(layout))?.freeze_selected();
    assert_eq!(shortened.source, "\u{fffc}-");
    assert_eq!(shortened.original_source(), format!("{source}11111"));
    assert_eq!(shortened.lines[0].objects, initial.lines[0].objects);
    let hidden = select(&Text::math(format!(r"\phantom{{{source}}}")))?;
    assert!(hidden.lines[0].ink_quanta.is_none());
    assert_eq!(
        initial.lines[0].logical_advance_quanta,
        hidden.lines[0].logical_advance_quanta
    );
    env.operation()?.seal_fonts()?;
    for plan in [&fit, &shortened] {
        let obj = &plan.lines[0].objects[0];
        assert_eq!(obj.rules[0].paint, paint);
        assert!(obj.runs.iter().any(|r| r
            .construction
            .is_some_and(|o| matches!(o.record, Record::Part(_)))));
        for part in &obj.runs {
            let style = part.run.style.as_ref().unwrap();
            let pair = &part.source.pairs[0];
            env.validate_admitted_text(&style.stack, pair, &part.source.display)?;
            assert_eq!(style.paint, paint);
            assert_eq!(pair.pair_ordinal, part.run.pair_ordinal);
            assert!(pair.candidates.contains(&part.run.face));
            assert_eq!(part.run.face, obj.rules[0].face);
        }
    }
    Ok(())
}

#[test]
fn explicit_annotations_follow_ink_and_deep_bars_do_not_recurse() -> Result<()> {
    let env = controlled(1200, 100, 6);
    let select = |s: &str| selected(&Text::math(s), env.clone(), "Math");
    let labels = select(r"\overset{2}{\underset{3}{\sqrt{1}}}")?;
    let object = &labels.lines[0].objects[0];
    let find = |s: &str| {
        object
            .runs
            .iter()
            .find(|f| f.source.display == s)
            .unwrap()
            .run
            .ink_quanta
            .unwrap()
    };
    assert!(find("2").bottom >= object.rules[0].bounds.top);
    assert!(find("3").top <= find("√").bottom);
    let sides = select(r"\genfrac{[}{.}{1bp}{}{1}{2}")?;
    let obj = &sides.lines[0].objects[0];
    assert_eq!(obj.runs.len(), 3);
    assert_eq!(obj.rules.len(), 1);
    assert!(obj.rules[0].bounds.left >= obj.runs[0].run.ink_quanta.unwrap().right);
    let nested = select(&format!(
        "{}1{}",
        r"\overline{".repeat(8000),
        "}".repeat(8000)
    ))?;
    assert_eq!(nested.lines[0].objects[0].rules.len(), 8000);
    assert!(nested.lines[0].objects[0]
        .rules
        .windows(2)
        .all(|w| w[0].bounds.bottom > w[1].bounds.top));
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
#[ignore = "requires installed Cambria Math and DejaVu Math TeX Gyre"]
fn installed_attachments_and_radical_metrics_match_design_units() -> Result<()> {
    let env = PreparedFontEnvironment::discover_system()?;
    // HarfBuzz OT reference: top accent positions of mathematical italic
    // x and combining circumflex; radical gap, rule and degree percentage.
    for (family, em, x, hat, gaps, thickness, raise) in [
        ("Cambria Math", 2048, 664, -288, [166, 345], 133, 65),
        ("DejaVu Math TeX Gyre", 1000, 382, -282, [96, 96], 52, 55),
    ] {
        let select = |t: &Text| selected(t, env.clone(), family);
        let plan = select(&Text::math(r"\hat x"))?;
        let runs = &plan.lines[0].objects[0].runs;
        assert_eq!(runs.len(), 2);
        let dx = runs[1].run.glyphs[0].glyph_origin_x_quanta
            - runs[0].run.glyphs[0].glyph_origin_x_quanta;
        assert!((dx - (x - hat) * 20 * 1024 / em).abs() <= 1);
        for (level, gap) in [MathStyle::Inline, MathStyle::Display]
            .into_iter()
            .zip(gaps)
        {
            let plan = select(&Text::math(r"\sqrt[3]{x}").math_style(level))?;
            let obj = &plan.lines[0].objects[0];
            let [degree, root, base] = obj.runs.as_slice() else {
                panic!("expected fixed radical")
            };
            let rule = obj.rules[0].bounds;
            let sign = root.run.ink_quanta.unwrap();
            assert_eq!(rule.top, sign.top);
            assert_eq!(
                rule.bottom - base.run.ink_quanta.unwrap().top,
                (gap * 20 * 1024 + em - 1) / em
            );
            assert!((rule.top - rule.bottom - thickness * 20 * 1024 / em).abs() <= 1);
            let dy = degree.run.ink_quanta.unwrap().bottom - sign.bottom;
            assert!((dy - (sign.top - sign.bottom) * raise / 100).abs() <= 1);
        }
        for command in ["widehat", "widetilde"] {
            let too_wide = Text::math(format!(r"\{command}{{123456789}}"));
            let error = select(&too_wide).unwrap_err().to_string();
            assert!(
                error.contains("accent") && error.contains("variant"),
                "{error}"
            );
            let fits = Text::math(format!(r"\{command}{{\hspace{{6bp}}}}")).layout(
                TextLayout::default()
                    .bounds(TextBounds::new(Some(40.), None, None)?)
                    .fit(TextFit::shrink_to(5.)?),
            );
            assert_eq!(select(&fits)?.style.font_size.to_bits(), 20_f64.to_bits());
        }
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
