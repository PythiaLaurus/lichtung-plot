use super::*;

fn identity_of(bytes: &[u8]) -> FaceIdentity {
    FaceIdentity {
        sha256: Sha256::digest(bytes).into(),
        face_index: 0,
        weight_bits: None,
    }
}

fn slanted(style: FontStyle, weight: u16, coverage: &[char]) -> Vec<u8> {
    let mut tables = admission::tables(&build_test_font_with_coverage("Slants", coverage));
    let os2 = &mut tables.iter_mut().find(|(tag, _)| tag == b"OS/2").unwrap().1;
    // OS/2 version 4 defines distinct ITALIC and OBLIQUE fsSelection bits.
    os2.resize(96, 0);
    set_u16(os2, 0, 4);
    set_u16(os2, 4, weight);
    set_u16(
        os2,
        62,
        match style {
            FontStyle::Italic => 1,
            FontStyle::Oblique => 1 << 9,
            FontStyle::Normal => unreachable!(),
        },
    );
    build_sfnt(tables)
}

#[test]
fn native_slant_precedes_weight_and_filters_the_entire_fallback_list() {
    let upright = build_test_font_with_coverage("Slants", &['A', 'B', '\u{301}']);
    let italic = slanted(FontStyle::Italic, 400, &['A']);
    let bold = slanted(FontStyle::Italic, 700, &['A']);
    let oblique = slanted(FontStyle::Oblique, 400, &['A', '\u{301}']);
    let [regular, italic_id, bold_id, oblique_id] =
        [&upright, &italic, &bold, &oblique].map(|file| identity_of(file));
    let env = PreparedFontEnvironment::synthetic_shaping_fonts(vec![
        oblique,
        bold,
        upright,
        italic.clone(),
        italic,
    ]);
    let stack = named_stack(&["Slants"]);
    let italic = RequestedWeight::styled(TextWeight::Normal, FontStyle::Italic);
    let oblique = RequestedWeight::styled(TextWeight::Bold, FontStyle::Oblique);
    let emphasis = RequestedWeight::styled(TextWeight::Semibold, FontStyle::Italic);
    let normal = RequestedWeight::styled(TextWeight::Normal, FontStyle::Normal);
    env.prepare_pairs(
        [normal, italic, oblique, emphasis]
            .into_iter()
            .zip(0..4)
            .map(|(weight, ordinal)| {
                FontPairPreparationRequest::new(ordinal, &stack, weight, &['A'])
            }),
        None,
    )
    .unwrap();
    let pair = |weight| env.prepared_pair(&stack, weight).unwrap().unwrap();
    assert_eq!(
        pair(RequestedWeight::Normal).provenance.candidates,
        [regular, oblique_id, italic_id, bold_id]
    );
    assert_eq!(
        pair(italic).provenance.candidates,
        [italic_id, bold_id, oblique_id]
    );
    assert_eq!(
        pair(oblique).provenance.candidates,
        [oblique_id, bold_id, italic_id]
    );
    assert_eq!(pair(emphasis).primary, bold_id);

    // The complete base+mark pair exists on the alternate slant and upright.
    let unit = "A\u{301}";
    assert_eq!(env.admit_text(&stack, italic, unit, None).unwrap(), 1);
    for scalar in unit.chars() {
        assert_eq!(
            pair(italic).selection_for_unit(unit, scalar).unwrap(),
            ScalarFaceSelection::Face(oblique_id)
        );
    }
    let error = env
        .admit_text(&stack, italic, "B", None)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("italic") && error.contains("U+0042"),
        "{error}"
    );
    assert_eq!(pair(italic).primary, italic_id);
}

#[test]
fn same_physical_slant_does_not_alias_requests_or_sealed_provenance() {
    let env = PreparedFontEnvironment::synthetic_shaping_fonts(vec![
        build_test_font_with_coverage("Upright", &['A']),
        slanted(FontStyle::Italic, 400, &['A', 'B']),
    ]);
    let italic = RequestedWeight::styled(TextWeight::Normal, FontStyle::Italic);
    let oblique = RequestedWeight::styled(TextWeight::Normal, FontStyle::Oblique);
    let stack = named_stack(&["Upright"]);
    let error = env
        .admit_text(&stack, oblique, "", None)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("oblique") && error.contains("Upright"),
        "{error}"
    );

    let stack = named_stack(&["Upright", "Slants"]);
    assert_eq!(env.admit_text(&stack, oblique, "A", None).unwrap(), 0);
    assert_eq!(env.admit_text(&stack, italic, "AB", None).unwrap(), 1);
    env.operation().unwrap().seal_fonts().unwrap();
    let frozen = SealedTextVerifier::new(&env).retain_fonts().unwrap();
    let before = loading::observations();
    let mut first = env
        .prepared_pair(&stack, oblique)
        .unwrap()
        .unwrap()
        .provenance;
    let second = env
        .prepared_pair(&stack, italic)
        .unwrap()
        .unwrap()
        .provenance;
    assert_eq!(first.candidates, second.candidates);
    assert_eq!(first.candidates.len(), 1);
    frozen.validate_admitted_text(&stack, &first, "A").unwrap();
    frozen
        .validate_admitted_text(&stack, &second, "AB")
        .unwrap();
    assert!(matches!(
        env.admit_text(&stack, oblique, "B", None),
        Err(FontError::PreparedPairAfterSeal { pair_ordinal: 0 })
    ));
    first.weight = italic;
    assert!(matches!(
        frozen.validate_admitted_text(&stack, &first, "A"),
        Err(FontError::UnadmittedText { .. })
    ));
    assert_eq!(loading::observations(), before);
}

#[test]
fn language_selects_localized_glyphs_and_ordered_features_override_them() {
    let mut tables = admission::tables(&build_test_font_with_coverage("Localized", &['б']));
    // SingleSubst 1 -> 2, exposed only by cyrl/SRB/locl. No default LangSys.
    let mut gsub = Vec::new();
    let mut words = |values: &[u16]| {
        gsub.extend(values.iter().flat_map(|v| v.to_be_bytes()));
    };
    words(&[1, 0, 10, 36, 50]);
    words(&[
        1, 0x6379, 0x726c, 8, 0, 1, 0x5352, 0x4220, 10, 0, 0xffff, 1, 0,
    ]);
    words(&[1, 0x6c6f, 0x636c, 8, 0, 1, 0]);
    words(&[1, 4, 1, 0, 1, 8, 1, 6, 1, 1, 1, 1]);
    tables.push((*b"GSUB", gsub));
    let font = build_sfnt(tables);
    let face = identity_of(&font);
    let env = PreparedFontEnvironment::synthetic_shaping_fonts(vec![font]);
    let shape = |language, features: &[(String, u32)]| {
        let run = env
            .shape_run_with_context(
                face,
                "б",
                ShapingDirection::LeftToRight,
                rustybuzz::script::CYRILLIC,
                ShapingContext {
                    language,
                    features,
                    ..ShapingContext::default()
                },
            )
            .unwrap();
        run.glyphs[0].glyph_id
    };
    assert_eq!(shape(None, &[]), 1);
    assert_eq!(shape(Some("sr"), &[]), 2);
    assert_eq!(
        shape(Some("sr"), &[("locl".into(), 1), ("locl".into(), 0)]),
        1
    );
    assert_eq!(
        shape(Some("sr"), &[("locl".into(), 0), ("locl".into(), 1)]),
        2
    );
}
