use super::super::admission::{ScanReason, TableState};
use super::*;

fn core(fonts: Vec<Vec<u8>>) -> CanonicalFontCore {
    CanonicalFontCore::from_generated(
        fonts,
        &HostGenericNames::default(),
        FontPreparation::new(),
        scalar_presence_map(),
    )
    .unwrap()
}

pub(super) fn tables(bytes: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    let raw = ttf_parser::RawFace::parse(bytes, 0).unwrap();
    raw.table_records
        .into_iter()
        .map(|record| {
            (
                record.tag.0.to_be_bytes(),
                raw.table(record.tag).unwrap().to_vec(),
            )
        })
        .collect()
}

#[test]
fn family_without_id6_and_after_bad_record_is_admitted() {
    let mut data = tables(&build_test_font());
    let name = &mut data.iter_mut().find(|(tag, _)| tag == b"name").unwrap().1;
    // First record is out of bounds; ID16 is later and valid; ID6 is absent.
    set_u16(name, 6 + 10, u16::MAX);
    set_u16(name, 6 + 2 * 12 + 6, 2);
    let core = core(vec![build_sfnt(data)]);
    assert_eq!(core.faces().len(), 1);
    assert_eq!(core.faces()[0].names.len(), 1);
    assert_eq!(core.faces()[0].names[0].record_ordinal, 1);
    assert!(core
        .database
        .face(core.faces()[0].database_id)
        .unwrap()
        .post_script_name
        .is_empty());
    assert!(
        core.fonts.issues.is_empty(),
        "unknown record and absent optional ID6 are not scan issues"
    );
    let environment = PreparedFontEnvironment::for_core(core).unwrap();
    let pair = environment
        .resolve_pair(
            0,
            &named_stack(&["Test Sans"]),
            RequestedWeight::Normal,
            &['A'],
        )
        .unwrap();
    assert_eq!(pair.primary.face_index, 0);
    assert!(!environment
        .shape_run(
            pair.primary,
            "A",
            ShapingDirection::LeftToRight,
            rustybuzz::script::LATIN
        )
        .unwrap()
        .glyphs
        .is_empty());
}

#[test]
fn unrelated_bad_or_unsupported_names_do_not_add_scan_requirements() {
    let mut data = tables(&build_test_font());
    let name = &mut data.iter_mut().find(|(tag, _)| tag == b"name").unwrap().1;
    // Valid ID16 remains. A malformed Unicode copyright and a non-Unicode
    // FullName are neither matching keys nor the optional ID6 mirror.
    set_u16(name, 6 + 6, 0);
    set_u16(name, 42, 0xd800);
    set_u16(name, 6 + 2 * 12, 1); // Macintosh, not the supported Unicode encoding.
    set_u16(name, 6 + 2 * 12 + 2, 0);
    set_u16(name, 6 + 2 * 12 + 6, 4);
    let bytes = build_sfnt(data);
    let parsed = ttf_parser::Face::parse(&bytes, 0).unwrap();
    assert!(parsed.names().get(0).unwrap().to_string().is_none());
    assert!(!parsed.names().get(2).unwrap().is_unicode());
    let core = core(vec![bytes]);
    assert!(
        core.fonts.issues.is_empty(),
        "no diagnostics allocated for unconsumed names/defaults"
    );
    assert_eq!(core.faces()[0].names.len(), 1);
    assert_eq!(core.faces()[0].names[0].value, "Test Sans");
    assert_eq!(core.faces()[0].names[0].record_ordinal, 1);
    let mirror = core.database.face(core.faces()[0].database_id).unwrap();
    assert_eq!(mirror.families[0].0, "Test Sans");
    assert!(mirror.post_script_name.is_empty());
    let environment = PreparedFontEnvironment::for_core(core).unwrap();
    let pair = environment
        .resolve_pair(
            0,
            &named_stack(&["Test Sans"]),
            RequestedWeight::Normal,
            &['A'],
        )
        .unwrap();
    assert!(environment
        .shape_run(
            pair.primary,
            "A",
            ShapingDirection::LeftToRight,
            rustybuzz::script::LATIN
        )
        .unwrap()
        .glyphs[0]
        .ink
        .is_some());
}

#[test]
fn rejected_content_keeps_bytes_and_precise_classification() {
    let all = tables(&build_test_font());
    let name_only = all
        .iter()
        .filter(|(tag, _)| tag == b"name")
        .cloned()
        .collect();
    let mut apple = vec![
        (*b"bhed", vec![0; 54]),
        (*b"bdat", vec![0; 4]),
        (*b"bloc", vec![0; 4]),
    ];
    apple.extend(all.iter().filter(|(tag, _)| tag == b"name").cloned());
    let mut bad_head = all.clone();
    bad_head
        .iter_mut()
        .find(|(tag, _)| tag == b"head")
        .unwrap()
        .1
        .truncate(8);
    let mut empty = all;
    empty.retain(|(tag, _)| !matches!(tag, b"glyf" | b"loca"));
    let core = core(vec![
        build_test_font(),
        build_sfnt(name_only),
        build_sfnt(apple),
        build_sfnt(bad_head),
        build_sfnt(empty),
    ]);
    assert_eq!(core.files().len(), 5);
    assert_eq!(core.faces().len(), 2, "all-empty glyphs are not image-only");
    let parser_issues: Vec<_> = core
        .fonts
        .issues
        .iter()
        .filter(|issue| matches!(issue.reason, ScanReason::Parser { .. }))
        .collect();
    assert_eq!(parser_issues.len(), 3);
    for (issue, ordinal, apple_bitmap_tables, head) in [
        (parser_issues[0], 1, false, TableState::Absent),
        (parser_issues[1], 2, true, TableState::Absent),
        (parser_issues[2], 3, false, TableState::Readable),
    ] {
        assert_eq!(issue.file_ordinal, ordinal);
        assert_eq!(issue.face_index, Some(0));
        assert_eq!(
            issue.reason,
            ScanReason::Parser {
                error: ttf_parser::FaceParsingError::NoHeadTable,
                head,
                apple_bitmap_tables,
            }
        );
        assert_eq!(
            core.files()[ordinal].sha256,
            Sha256::digest(core.files()[ordinal].bytes.as_slice()).as_slice()
        );
    }
}

#[test]
fn collection_sibling_failure_preserves_original_index_and_truncated_count_is_bounded() {
    let sfnt = build_test_font();
    let mut collection = b"ttcf\0\x01\0\0\0\0\0\x02".to_vec();
    push_u32(&mut collection, u32::MAX);
    push_u32(&mut collection, 20);
    let mut shifted = sfnt.clone();
    for ordinal in 0..usize::from(u16::from_be_bytes([sfnt[4], sfnt[5]])) {
        let offset = 12 + ordinal * 16 + 8;
        let value = u32::from_be_bytes(sfnt[offset..offset + 4].try_into().unwrap());
        set_u32(&mut shifted, offset, value + 20);
    }
    collection.extend(shifted);
    let truncated = b"ttcf\0\x01\0\0\xff\xff\xff\xff".to_vec();
    let core = core(vec![collection, truncated]);
    assert_eq!(core.faces().len(), 1);
    assert_eq!(core.faces()[0].identity.face_index, 1);
    assert_eq!(
        core.database
            .face(core.faces()[0].database_id)
            .unwrap()
            .index,
        1
    );
    assert!(core
        .fonts
        .issues
        .iter()
        .any(|issue| issue.face_index == Some(0) && issue.file_ordinal == 0));
    assert!(
        core.fonts
            .issues
            .iter()
            .any(|issue| issue.face_index.is_none()
                && issue.reason == ScanReason::TruncatedCollection)
    );
    assert_eq!(
        core.fonts.faces.capacity(),
        1,
        "never reserve the untrusted TTC count"
    );
}

#[test]
fn admission_does_not_absorb_allocation_or_internal_failures() {
    let mut storage = Vec::<FontScanIssue>::new();
    assert!(matches!(
        reserve_prepared_or_local(&mut storage, usize::MAX, "font scan diagnostics", None),
        Err(FontError::Allocation(_))
    ));
    assert!(matches!(
        CanonicalFontCore::from_generated(
            vec![vec![0; 16]],
            &HostGenericNames::default(),
            FontPreparation::new(),
            Vec::new(),
        ),
        Err(FontError::Arithmetic("Unicode scalar presence map"))
    ));
}

#[cfg(unix)]
#[test]
fn a_discovered_font_target_io_error_is_not_a_smaller_admitted_catalog() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("good.ttf"), build_test_font()).unwrap();
    std::os::unix::fs::symlink(
        directory.path().join("gone.ttf"),
        directory.path().join("broken.ttf"),
    )
    .unwrap();
    let roots = ordinal_roots(vec![directory.path().to_path_buf()], None).unwrap();
    assert!(matches!(
        discover_indexed_files(&roots, None),
        Err(FontError::Io { .. })
    ));
}

#[test]
fn image_only_declarations_and_optional_defaults_do_not_become_an_outline_sanitizer() {
    let mut image = tables(&build_test_font());
    image.retain(|(tag, _)| !matches!(tag, b"glyf" | b"loca"));
    // A declaration-only classification witness, not a claim of valid sbix data.
    image.push((*b"sbix", vec![0; 8]));
    let mut mixed = tables(&build_test_font());
    mixed.push((*b"sbix", vec![0; 8]));
    let mut optional = tables(&build_test_font());
    optional.retain(|(tag, _)| tag != b"OS/2");
    optional.push((*b"post", vec![0; 4]));
    let core = core(vec![
        build_sfnt(image),
        build_sfnt(mixed),
        build_sfnt(optional),
    ]);
    assert_eq!(
        core.faces().len(),
        2,
        "an optional paint parser None does not reject vectors"
    );
    assert_eq!(
        core.fonts.issues[0].reason,
        ScanReason::UnsupportedImageOnly
    );
    assert_eq!(core.fonts.issues[0].file_ordinal, 0);
    let optional = &core.faces()[1];
    assert_eq!(
        (optional.style, optional.stretch, optional.weight),
        (Style::Normal, Stretch::Normal, 400)
    );
    let mirror = core.database.face(optional.database_id).unwrap();
    assert!(
        !mirror.monospaced,
        "short post is not positive monospaced/italic evidence"
    );
    assert!(
        !core
            .fonts
            .issues
            .iter()
            .any(|issue| issue.file_ordinal == 2),
        "normal optional-field defaults are not invalid-font diagnostics"
    );
}

#[test]
fn required_table_ranges_and_absent_family_have_distinct_local_diagnostics() {
    let mut out_of_bounds = build_test_font();
    let directory = (12..12
        + usize::from(u16::from_be_bytes([out_of_bounds[4], out_of_bounds[5]])) * 16)
        .step_by(16)
        .find(|offset| &out_of_bounds[*offset..*offset + 4] == b"head")
        .unwrap();
    set_u32(&mut out_of_bounds, directory + 8, u32::MAX);
    let mut unaddressable = tables(&build_test_font());
    let names = &mut unaddressable
        .iter_mut()
        .find(|(tag, _)| tag == b"name")
        .unwrap()
        .1;
    set_u16(names, 6 + 6, 2);
    set_u16(names, 6 + 12 + 6, 2);
    let core = core(vec![
        out_of_bounds,
        build_sfnt(unaddressable),
        build_test_font(),
    ]);
    assert_eq!(core.faces().len(), 1);
    assert!(core.fonts.issues.iter().any(|issue| matches!(
        issue.reason,
        ScanReason::Parser {
            head: TableState::OutOfBounds,
            apple_bitmap_tables: false,
            ..
        }
    )));
    assert!(core
        .fonts
        .issues
        .iter()
        .any(|issue| issue.file_ordinal == 1 && issue.reason == ScanReason::MissingFamily));
}

#[test]
fn uninspectable_directories_and_rejected_lookups_are_not_absent_or_out_of_bounds() {
    let missing = build_sfnt(
        tables(&build_test_font())
            .into_iter()
            .filter(|(tag, _)| tag == b"name")
            .collect(),
    );
    let mut invalid_hhea = tables(&build_test_font());
    invalid_hhea
        .iter_mut()
        .find(|(tag, _)| tag == b"hhea")
        .unwrap()
        .1
        .truncate(8);
    let mut unsorted = build_sfnt(invalid_hhea);
    // Put the valid head record where binary search cannot find it. This is
    // adversarial generated input; admission must not reorder or repair it.
    unsorted[12..12 + 4 * 16].rotate_right(16);
    let raw = ttf_parser::RawFace::parse(&unsorted, 0).unwrap();
    assert!(raw.table(ttf_parser::Tag::from_bytes(b"head")).is_none());
    let head = raw
        .table_records
        .into_iter()
        .find(|record| record.tag == ttf_parser::Tag::from_bytes(b"head"))
        .unwrap();
    assert!(usize::try_from(head.offset + head.length).unwrap() <= unsorted.len());
    let originals = vec![missing, vec![0; 16], unsorted];
    let core = core(originals.clone());
    assert!(core.faces().is_empty());
    let observations: Vec<_> = core
        .fonts
        .issues
        .iter()
        .filter_map(|issue| {
            if let ScanReason::Parser { head, .. } = issue.reason {
                Some(head)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        observations,
        [
            TableState::Absent,
            TableState::Uninspectable,
            TableState::LookupRejected
        ]
    );
    for (file, original) in core.files().iter().zip(&originals) {
        assert_eq!(file.bytes.as_slice(), original);
    }
}

#[test]
fn family_aliases_preserve_variant_matching_and_coverage_fallback() {
    let mut regular = tables(&build_test_font_with_coverage("Family", &['A']));
    let (_, names) = regular.iter_mut().find(|(tag, _)| tag == b"name").unwrap();
    // Regular advertises only the legacy (ID1) family, as in Arial Regular.
    set_u16(
        names,
        6 + 12 + 6,
        ttf_parser::name_id::TYPOGRAPHIC_SUBFAMILY,
    );
    let regular = build_sfnt(regular);
    let mut heavy = tables(&build_test_font_with_coverage("Family", &['A', 'B']));
    let (_, names) = heavy.iter_mut().find(|(tag, _)| tag == b"name").unwrap();
    // The first string belongs to ID1; ID16 still advertises the shared family.
    names[42..54].copy_from_slice(&utf16_be("Strong"));
    let (_, os2) = heavy.iter_mut().find(|(tag, _)| tag == b"OS/2").unwrap();
    set_u16(os2, 4, 900);
    let heavy = build_sfnt(heavy);
    let regular_id = FaceIdentity {
        sha256: Sha256::digest(&regular).into(),
        face_index: 0,
    };
    let heavy_id = FaceIdentity {
        sha256: Sha256::digest(&heavy).into(),
        face_index: 0,
    };
    let environment = PreparedFontEnvironment::for_core(core(vec![heavy, regular])).unwrap();

    let stack = named_stack(&["Family", "Strong", "Family"]);
    let pair = environment
        .resolve_pair(0, &stack, RequestedWeight::Normal, &['A', 'B'])
        .unwrap();
    assert_eq!(pair.primary, regular_id, "the ID1 match has exact weight");
    assert_eq!(pair.provenance.candidates, [regular_id, heavy_id]);
    assert_eq!(
        pair.selection_for_unit("A", 'A').unwrap(),
        ScalarFaceSelection::Face(regular_id)
    );
    assert_eq!(
        pair.selection_for_unit("B", 'B').unwrap(),
        ScalarFaceSelection::Face(heavy_id),
        "the ID16 match remains available for missing coverage"
    );

    let explicit = named_stack(&["Strong", "Family"]);
    let pair = environment
        .resolve_pair(1, &explicit, RequestedWeight::Normal, &['A'])
        .unwrap();
    assert_eq!(
        pair.primary, heavy_id,
        "an earlier named stack entry still wins"
    );
    assert_eq!(pair.provenance.candidates, [heavy_id, regular_id]);
}

#[test]
fn admission_order_is_not_candidate_order_and_failures_retain_context() {
    let one = build_test_font_with_coverage("Same", &['A']);
    let two = build_test_font_with_coverage("Same", &['A', 'B']);
    let rejected = build_sfnt(
        tables(&one)
            .into_iter()
            .filter(|(tag, _)| tag == b"name")
            .collect(),
    );
    let stack = named_stack(&["Same"]);
    let mut orders = Vec::new();
    for fonts in [
        vec![one.clone(), rejected.clone(), two.clone()],
        vec![two, one, rejected],
    ] {
        let environment = PreparedFontEnvironment::for_core(core(fonts)).unwrap();
        environment
            .admit_text(&stack, RequestedWeight::Normal, "A", None)
            .unwrap();
        orders.push(
            environment
                .prepared_pair(&stack, RequestedWeight::Normal)
                .unwrap()
                .unwrap()
                .provenance
                .candidates,
        );
        let error = environment
            .admit_text(
                &named_stack(&["Not installed"]),
                RequestedWeight::Normal,
                "A",
                None,
            )
            .unwrap_err();
        assert!(matches!(error, FontError::Admission { .. }));
        let message = error.to_string();
        for expected in [
            "Not installed",
            "generated-font.ttf",
            "sha256",
            "NoHeadTable",
            "index=Some(0)",
        ] {
            assert!(message.contains(expected), "{message}");
        }
    }
    assert_eq!(orders[0], orders[1]);
}

// Run real host discovery in child processes: never mutate process-global font
// configuration in the parallel test harness. Only Linux has this fontconfig path.
#[cfg(target_os = "linux")]
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one child-process witness keeps discovery, two operations and post-deletion replay together"
)]
fn linux_public_api_ignores_unrelated_name_only_and_freezes_output() {
    const CHILD: &str = "LICHTUNG_FONT_ADMISSION_CHILD";
    const FAMILY: &str = "Generated Canvas Sans";
    const TITLE: &str = "Font admission";
    const BODY: &str = "Actual Canvas text";
    if let Some(output) = std::env::var_os(CHILD) {
        let output = PathBuf::from(output);
        let canvas = || {
            crate::Canvas::grid(1, 1)
                .unwrap()
                .panel(0, 0, crate::layout::TextPanel::new(TITLE, BODY).unwrap())
                .unwrap()
                .size(640, 320)
        };
        let normal_bytes =
            usize::try_from(fs::metadata(output.join("fonts/normal.ttf")).unwrap().len()).unwrap();
        let matched_bytes = fs::metadata(output.join("fonts/matched.ttf"))
            .map_or(0, |metadata| usize::try_from(metadata.len()).unwrap());
        super::loading::reset_observations();
        let first = canvas().svg(output.join("first.svg")).unwrap();
        let once = super::loading::observations();
        assert_eq!(once.full_bytes, normal_bytes + matched_bytes);
        assert_eq!(once.hash_bytes, once.full_bytes);
        assert_eq!(once.materialized.len(), 1 + usize::from(matched_bytes > 0));
        assert_eq!(once.face_checks.len(), once.materialized.len());
        assert_eq!(once.frozen_files, once.materialized);
        assert!(once.materialized.iter().all(|(path, _)| {
            matches!(
                path.file_name().unwrap().to_str(),
                Some("normal.ttf" | "matched.ttf")
            )
        }));
        if output.join("fonts/unrelated.ttf").exists() {
            let unrelated = fs::canonicalize(output.join("fonts/unrelated.ttf")).unwrap();
            assert!(once.metadata_bytes[&unrelated] < 1024);
        }
        // A second new Canvas operation in this SAME process must index and
        // materialize again. This is not Output replay or a process-global cache.
        let frozen = canvas()
            .svg_preserve_text(output.join("preserved.svg"))
            .unwrap();
        let twice = super::loading::observations();
        super::loading::assert_two_operations(&once, &twice);
        super::loading::print_observations(output.file_name().unwrap().to_str().unwrap(), &once);
        // This Output has not outlined yet. Its first outlining and PNG must
        // still work after source deletion; cached SVG paths cannot mask a reread.
        fs::remove_file(output.join("fonts/normal.ttf")).unwrap();
        if matched_bytes > 0 {
            fs::write(
                output.join("fonts/matched.ttf"),
                b"changed after materialization",
            )
            .unwrap();
        }
        frozen
            .svg(output.join("replay.svg"))
            .unwrap()
            .png(output.join("scene.png"))
            .unwrap();
        assert_eq!(
            fs::read(output.join("first.svg")).unwrap(),
            fs::read(output.join("replay.svg")).unwrap()
        );
        first.svg(output.join("again.svg")).unwrap();
        assert_eq!(super::loading::observations(), twice);
        let svg = fs::read_to_string(output.join("first.svg")).unwrap();
        assert!(
            svg.contains("<path") && !svg.contains("<text"),
            "actual generated glyphs paint paths"
        );
        assert!(fs::metadata(output.join("scene.png")).unwrap().len() > 100);
        return;
    }
    let mut coverage: Vec<_> = TITLE.chars().chain(BODY.chars()).chain(['0']).collect();
    coverage.sort_unstable();
    coverage.dedup();
    // The extra '0' is the actual TextPanel intrinsic ch-width probe.
    let normal = build_test_font_with_coverage(FAMILY, &coverage);
    let directory = tempfile::tempdir().unwrap();
    for mode in ["normal", "mixed", "matched"] {
        let output = directory.path().join(mode);
        fs::create_dir_all(output.join("fonts")).unwrap();
        fs::write(output.join("fonts/normal.ttf"), &normal).unwrap();
        if mode == "mixed" {
            let unrelated = super::loading::name_only("Unused", 2 * 1024 * 1024);
            assert!(matches!(
                ttf_parser::Face::parse(&unrelated, 0),
                Err(ttf_parser::FaceParsingError::NoHeadTable)
            ));
            fs::write(output.join("fonts/unrelated.ttf"), unrelated).unwrap();
            fs::write(output.join("fonts/unaddressable.ttf"), [0; 16]).unwrap();
        } else if mode == "matched" {
            fs::write(
                output.join("fonts/matched.ttf"),
                super::loading::name_only(FAMILY, 0),
            )
            .unwrap();
        }
        let config = output.join("fonts.conf");
        fs::write(&config, format!("<fontconfig><dir>{}</dir><alias><family>sans-serif</family><prefer><family>{FAMILY}</family></prefer></alias><alias><family>serif</family><prefer><family>{FAMILY}</family></prefer></alias><alias><family>monospace</family><prefer><family>{FAMILY}</family></prefer></alias></fontconfig>", output.join("fonts").display())).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "font::canonical::tests::admission::linux_public_api_ignores_unrelated_name_only_and_freezes_output", "--nocapture"])
            .env(CHILD, &output).env("FONTCONFIG_FILE", config).status().unwrap();
        assert!(status.success(), "mode={mode}");
    }
    assert_eq!(
        fs::read(directory.path().join("normal/first.svg")).unwrap(),
        fs::read(directory.path().join("mixed/first.svg")).unwrap()
    );
    assert_eq!(
        fs::read(directory.path().join("normal/first.svg")).unwrap(),
        fs::read(directory.path().join("matched/first.svg")).unwrap()
    );
}

fn build_test_font_with_box_glyph(
    family_name: &str,
    coverage: &[char],
    width: i16,
    height: i16,
) -> Vec<u8> {
    let base = build_test_font_with_coverage(family_name, coverage);
    let mut font_tables = tables(&base);
    let head = &mut font_tables
        .iter_mut()
        .find(|(tag, _)| tag == b"head")
        .unwrap()
        .1;
    set_i16(head, 40, width);
    set_i16(head, 42, height);
    let glyf = &mut font_tables
        .iter_mut()
        .find(|(tag, _)| tag == b"glyf")
        .unwrap()
        .1;
    set_i16(glyf, 6, width);
    set_i16(glyf, 8, height);
    for (offset, value) in [(18, 0), (20, width), (22, 0), (24, -width)] {
        set_i16(glyf, offset, value);
    }
    for (offset, value) in [(26, 0), (28, 0), (30, height), (32, 0)] {
        set_i16(glyf, offset, value);
    }
    build_sfnt(font_tables)
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "exercises all negative frozen text proof boundaries on one deterministic pair of synthetic fonts"
)]
fn frozen_text_validation_rejects_unsealed_wrong_registry_and_tampered_plans() {
    use crate::elements::drawn::DrawnElement;
    use crate::elements::{Element, ElementRole, LayerSlot};
    use crate::layout::{PanelPath, Rect};
    use crate::orchestrator::elements_draw::DrawOp;
    use crate::render::backend::{PlacedText, PlannedTextPlacement, Point2D, TextAnchor};

    const FAMILY: &str = "Shared Synthetic Family";
    let measure_plan = |font_bytes: Vec<u8>, label: &str| {
        let environment = PreparedFontEnvironment::for_core(
            CanonicalFontCore::from_generated(
                vec![font_bytes],
                &HostGenericNames::default(),
                FontPreparation::new(),
                scalar_presence_map(),
            )
            .unwrap(),
        )
        .unwrap();
        let style = crate::theme::TextTheme::new(
            named_stack(&[FAMILY]),
            crate::Color::rgb(10, 20, 30),
            14.0,
            crate::text::TextWeight::Normal,
            1.2,
        )
        .unwrap();
        let resolved_theme = crate::Theme::publication().resolve().unwrap();
        let text_service = crate::text::TextService::default();
        text_service.fonts.set(environment.clone()).unwrap();
        let request = crate::text::TextRequestContext::new(&resolved_theme, &text_service);
        let plan = crate::layout::fit::measured(crate::layout::fit::text(
            &request,
            label,
            &style,
            200.0,
            crate::text::TextAlignment::Center.into(),
            "frozen proof test",
            &crate::layout::fit::FitScope::root(),
        ))
        .unwrap();
        (environment, plan)
    };

    let v1_bytes = build_test_font_with_box_glyph(FAMILY, &[' ', 'A', 'B'], 500, 700);
    let v2_bytes = build_test_font_with_box_glyph(FAMILY, &[' ', 'A', 'B'], 300, 450);
    let (env_v1, plan_v1) = measure_plan(v1_bytes, "A");
    let (env_v2, plan_v2) = measure_plan(v2_bytes, "A");
    assert_eq!(plan_v1.pair_provenance.pair_ordinal, 0);
    assert_eq!(plan_v2.pair_provenance.pair_ordinal, 0);
    assert_ne!(
        plan_v1.pair_provenance.candidates,
        plan_v2.pair_provenance.candidates
    );

    // Unsealed snapshot must never satisfy frozen text validation.
    let unsealed_v1 = env_v1.materialized_snapshot_for_test();
    assert!(matches!(
        unsealed_v1.validate_frozen_plan(&plan_v1),
        Err(FontError::UnadmittedText { pair_ordinal: 0 })
    ));

    let alive_v1 = env_v1.liveness_probe();
    let op_alive_v1 = env_v1.operation().unwrap().liveness_probe();
    let analysis_alive_v1 = plan_v1.analysis_liveness_probe();
    env_v1.operation().unwrap().seal_fonts().unwrap();
    env_v2.operation().unwrap().seal_fonts().unwrap();
    let reg_v1 = SealedTextVerifier::new(&env_v1).retain_fonts().unwrap();
    let reg_v2 = SealedTextVerifier::new(&env_v2).retain_fonts().unwrap();

    // Exact source registry validates; cross-registry (same family & pair_ordinal, different bytes) rejects.
    assert!(reg_v1.validate_frozen_plan(&plan_v1).is_ok());
    assert!(reg_v2.validate_frozen_plan(&plan_v2).is_ok());
    assert!(matches!(
        reg_v2.validate_frozen_plan(&plan_v1),
        Err(FontError::UnadmittedText { pair_ordinal: 0 })
    ));
    assert!(matches!(
        reg_v1.validate_frozen_plan(&plan_v2),
        Err(FontError::UnadmittedText { pair_ordinal: 0 })
    ));
    // Unfrozen destination verifier still rejects cross-environment plan.
    assert!(matches!(
        SealedTextVerifier::new(&env_v2).validate_measured(&plan_v1),
        Err(FontError::UnadmittedText { pair_ordinal: 0 })
    ));

    // Tampered source (uncovered scalar 'B'), tampered run face, tampered glyph face, and tampered metrics all reject.
    let mut bad_source = plan_v1.without_analysis();
    bad_source.payload_mut_for_test().source = "AB".to_owned();
    assert!(matches!(
        reg_v1.validate_frozen_plan(&bad_source),
        Err(FontError::UnadmittedText { pair_ordinal: 0 })
    ));

    let mut bad_run_face = plan_v1.without_analysis();
    bad_run_face.payload_mut_for_test().lines[0].runs[0].face = plan_v2.lines[0].runs[0].face;
    assert!(matches!(
        reg_v1.validate_frozen_plan(&bad_run_face),
        Err(FontError::UnadmittedText { pair_ordinal: 0 })
    ));

    let mut bad_glyph_face = plan_v1.without_analysis();
    bad_glyph_face.payload_mut_for_test().lines[0].runs[0].glyphs[0].face =
        plan_v2.lines[0].runs[0].face;
    assert!(matches!(
        reg_v1.validate_frozen_plan(&bad_glyph_face),
        Err(FontError::UnadmittedText { pair_ordinal: 0 })
    ));

    let mut bad_metrics = plan_v1.without_analysis();
    bad_metrics.payload_mut_for_test().lines[0].runs[0].units_per_em = 2048;
    assert!(matches!(
        reg_v1.validate_frozen_plan(&bad_metrics),
        Err(FontError::UnadmittedText { pair_ordinal: 0 })
    ));

    // DrawnElement drops operational TextAnalysis / PreparedFontEnvironment / OperationContext.
    let placement = PlannedTextPlacement::middle(Point2D::new(40.0, 40.0), TextAnchor::Middle, 0.0);
    let bounds = Some(Rect::new(20.0, 20.0, 40.0, 20.0).unwrap());
    let piece_v1 = DrawnElement::from_captured(
        PanelPath::root(),
        LayerSlot::Added(0),
        ElementRole::Text,
        None,
        bounds,
        vec![DrawOp::Text {
            capture: None,
            placed: PlacedText {
                plan: plan_v1.clone(),
                placement,
            },
            fonts: None,
        }],
        100.0,
        Some(&reg_v1),
    );
    let piece_v2 = DrawnElement::from_captured(
        PanelPath::root(),
        LayerSlot::Added(0),
        ElementRole::Text,
        None,
        bounds,
        vec![DrawOp::Text {
            capture: None,
            placed: PlacedText {
                plan: plan_v2.clone(),
                placement,
            },
            fonts: None,
        }],
        100.0,
        Some(&reg_v2),
    );
    // Same text, same family name, same advance/position, different font bytes must not compare equal.
    assert!(!piece_v1.content_eq(&piece_v2));

    // Missing retained registry on a frozen text fragment fails explicitly without fallback.
    let orphan = DrawnElement::from_captured(
        PanelPath::root(),
        LayerSlot::Added(0),
        ElementRole::Text,
        None,
        bounds,
        vec![DrawOp::Text {
            capture: None,
            placed: PlacedText {
                plan: plan_v1.without_analysis(),
                placement,
            },
            fonts: None,
        }],
        100.0,
        None,
    );
    let err_to_out = orphan.to_output().unwrap_err();
    assert!(
        err_to_out
            .to_string()
            .contains("missing its retained font registry"),
        "{err_to_out}"
    );
    let err_add = crate::Drawing::new()
        .size(100, 100)
        .add(Element::frozen(orphan))
        .unwrap()
        .render()
        .unwrap_err();
    assert!(
        err_add
            .to_string()
            .contains("missing its retained font registry"),
        "{err_add}"
    );

    drop((
        env_v1,
        plan_v1,
        bad_source,
        bad_run_face,
        bad_glyph_face,
        bad_metrics,
    ));
    assert!(
        !alive_v1() && !op_alive_v1() && !analysis_alive_v1(),
        "DrawnElement must retain only immutable sealed FrozenFontRegistry, not live operation state"
    );
    assert!(piece_v1.to_output().unwrap().is_some());
}

#[cfg(target_os = "linux")]
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one isolated child-process witness exercises deleted and replaced same-family synthetic fonts across add, Canvas, compose, re-extraction, and picking"
)]
fn linux_frozen_drawn_text_survives_deleted_and_replaced_same_family_font_files() {
    use crate::composition::Placement;
    use crate::coordinates::Transform2D;
    use crate::elements::{Element, Overlay};
    use crate::layout::PlacePoint;
    use crate::output::Format;
    use crate::text::TextWeight;
    use crate::theme::TextTheme;
    use crate::Text;

    const CHILD: &str = "LICHTUNG_FROZEN_TEXT_CHILD";
    const FAMILY: &str = "Frozen Ephemeral";
    const HOST_FAMILY: &str = "Host Fallback Sans";

    if let Some(root) = std::env::var_os(CHILD) {
        let root = PathBuf::from(root);
        let font_path = root.join("fonts/ephemeral.ttf");
        let host_bytes = fs::read(root.join("fonts/host_sans.ttf")).unwrap();
        let v1_bytes = fs::read(root.join("v1.ttf")).unwrap();
        let v2_bytes = fs::read(root.join("v2.ttf")).unwrap();
        let host_sha: [u8; 32] = sha2::Sha256::digest(&host_bytes).into();
        let v1_sha: [u8; 32] = sha2::Sha256::digest(&v1_bytes).into();
        let v2_sha: [u8; 32] = sha2::Sha256::digest(&v2_bytes).into();
        assert_ne!(v1_sha, v2_sha);
        assert_ne!(v1_sha, host_sha);
        assert_ne!(v2_sha, host_sha);

        let make_text_el = |label: &str, x: f64, y: f64| {
            let style = TextTheme::new(
                named_stack(&[FAMILY]),
                crate::Color::rgb(15, 30, 45),
                16.0,
                TextWeight::Normal,
                1.2,
            )
            .unwrap();
            Element::text(Text::new(label).style(style))
                .transform(Transform2D::figure_px())
                .offset(x, y)
                .unwrap()
        };

        // 1. Freeze piece_v1 from ephemeral.ttf (V1), then drop source Drawing and Output.
        fs::write(&font_path, &v1_bytes).unwrap();
        let (piece_v1, expected_svg, expected_png) = {
            let src = crate::Drawing::new()
                .size(200, 100)
                .add_with(
                    make_text_el("Frozen words", 80.0, 40.0),
                    Overlay::default().name("words"),
                )
                .unwrap();
            let eref = src.element_ref("words").unwrap();
            let out = src.render().unwrap();
            let piece = out.drawn_element(&eref).unwrap();
            let svg = out.encode(Format::svg()).unwrap();
            let png = out.encode(Format::png()).unwrap();
            (piece, svg, png)
        };

        // 2. Delete the source font file completely; confirm fresh text requesting the
        //    deleted family now fails admission while the frozen fragment replays intact.
        fs::remove_file(&font_path).unwrap();
        assert!(
            crate::Drawing::new()
                .size(200, 100)
                .add(make_text_el("Frozen words", 80.0, 40.0))
                .unwrap()
                .render()
                .is_err(),
            "fresh text must fail once ephemeral.ttf is deleted"
        );
        super::loading::reset_observations();
        FONT_OUTLINE_GLYPHS.with(|g| g.borrow_mut().clear());

        let q = crate::Drawing::new()
            .size(200, 100)
            .add_with(
                Element::frozen(piece_v1.clone()),
                Overlay::default().name("re"),
            )
            .unwrap();
        let q_out = q.render().unwrap();
        let after_add = super::loading::observations();
        assert!(
            after_add
                .materialized
                .iter()
                .all(|(p, _)| p.file_name().and_then(|n| n.to_str()) != Some("ephemeral.ttf")),
            "replaying frozen text must not reopen deleted ephemeral.ttf: {after_add:#?}"
        );
        let q_preserved = String::from_utf8(
            q_out
                .encode(Format::svg().preserve_text(true))
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(q_preserved.contains("<text") && q_preserved.contains("Frozen words"));
        assert!(q_preserved.contains(FAMILY));

        let q_outlined = q_out.encode(Format::svg()).unwrap();
        let q_outlined_str = std::str::from_utf8(&q_outlined).unwrap();
        let expected_svg_str = std::str::from_utf8(&expected_svg).unwrap();
        assert!(q_outlined_str.contains("<path") && !q_outlined_str.contains("<text"));
        let q_paths: Vec<&str> = q_outlined_str
            .lines()
            .filter(|l| l.starts_with("<path "))
            .collect();
        let expected_paths: Vec<&str> = expected_svg_str
            .lines()
            .filter(|l| l.starts_with("<path "))
            .collect();
        assert_eq!(q_paths, expected_paths);
        assert_eq!(
            q_out.encode(Format::png()).unwrap().as_ref(),
            expected_png.as_ref()
        );
        FONT_OUTLINE_GLYPHS.with(|glyphs| {
            let glyphs = glyphs.borrow();
            assert!(!glyphs.is_empty());
            assert!(glyphs.iter().all(|(id, _)| id.sha256 == v1_sha));
        });

        // Picking works without font file on disk using retained source bytes.
        let pick_frame = q.render_for_picking().unwrap();
        let picked = pick_frame
            .elements()
            .iter()
            .find(|el| el.visible_bounds().is_some())
            .expect("frozen text must expose visible glyph picking bounds");
        let vb = picked.visible_bounds().unwrap();
        assert!(vb.width() > 0.0 && vb.height() > 0.0);
        assert!(!pick_frame
            .hit_test_with_radius(
                (vb.left() + vb.width() * 0.5, vb.top() + vb.height() * 0.5),
                4.0,
            )
            .unwrap()
            .is_empty());

        // Re-extract while font file is still absent and replay again.
        let piece_v1_re = q_out.drawn_element(&q.element_ref("re").unwrap()).unwrap();
        let r_out = crate::Drawing::new()
            .size(200, 100)
            .add(Element::frozen(piece_v1_re))
            .unwrap()
            .render()
            .unwrap();
        assert_eq!(
            r_out.encode(Format::png()).unwrap().as_ref(),
            expected_png.as_ref()
        );

        // 3. Install V2 under the EXACT SAME family name with different glyph box & SHA-256.
        fs::write(&font_path, &v2_bytes).unwrap();
        let piece_v2 = {
            let src2 = crate::Drawing::new()
                .size(200, 100)
                .add_with(
                    make_text_el("Second V2", 80.0, 75.0),
                    Overlay::default().name("w2"),
                )
                .unwrap();
            let eref2 = src2.element_ref("w2").unwrap();
            src2.render().unwrap().drawn_element(&eref2).unwrap()
        };
        let mixed = crate::Drawing::new()
            .size(240, 140)
            .add_with(
                Element::group([
                    Element::frozen(piece_v1),
                    Element::frozen(piece_v2),
                    make_text_el("Fresh V2", 100.0, 110.0),
                ]),
                Overlay::default().name("mix"),
            )
            .unwrap();
        let mixed_out = mixed.render().unwrap();
        let mix_preserved = String::from_utf8(
            mixed_out
                .encode(Format::svg().preserve_text(true))
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        for label in ["Frozen words", "Second V2", "Fresh V2"] {
            assert!(mix_preserved.contains(label), "missing {label}");
        }
        FONT_OUTLINE_GLYPHS.with(|g| g.borrow_mut().clear());
        let mix_outlined = mixed_out.encode(Format::svg()).unwrap();
        assert!(!std::str::from_utf8(&mix_outlined)
            .unwrap()
            .contains("<text"));
        FONT_OUTLINE_GLYPHS.with(|glyphs| {
            let glyphs = glyphs.borrow();
            assert!(glyphs.iter().any(|(id, _)| id.sha256 == v1_sha));
            assert!(glyphs.iter().any(|(id, _)| id.sha256 == v2_sha));
        });

        // 4. Re-extract the mixed group combining V1 + V2(frozen) + V2(fresh), delete V2 on disk,
        // and replay via Drawing::add, Canvas::panel, and Output::compose (including wrapped in Group).
        let re_mix = mixed_out
            .drawn_element(&mixed.element_ref("mix").unwrap())
            .unwrap();
        fs::remove_file(&font_path).unwrap();
        super::loading::reset_observations();

        let replay_add = crate::Drawing::new()
            .size(240, 140)
            .add(Element::frozen(re_mix.clone()))
            .unwrap()
            .render()
            .unwrap();
        let replay_canvas = crate::Canvas::grid(1, 1)
            .unwrap()
            .size(240, 140)
            .panel(0, 0, re_mix.clone())
            .unwrap()
            .render()
            .unwrap();
        let base = crate::Drawing::new().size(240, 140).render().unwrap();
        let (ox, oy) = re_mix.origin();
        let replay_compose = base
            .compose([Placement::at(re_mix.clone(), PlacePoint::xy(ox, oy).unwrap()).unwrap()])
            .unwrap();
        let replay_compose_group = base
            .compose([Placement::at(
                Element::group([Element::frozen(re_mix)]),
                PlacePoint::xy(ox, oy).unwrap(),
            )
            .unwrap()])
            .unwrap();

        let post_delete = super::loading::observations();
        assert!(
            post_delete
                .materialized
                .iter()
                .all(|(p, _)| p.file_name().and_then(|n| n.to_str()) != Some("ephemeral.ttf")),
            "re-extracted mixed frozen group must not reopen ephemeral.ttf: {post_delete:#?}"
        );
        for (idx, out) in [
            &replay_add,
            &replay_canvas,
            replay_compose.output(),
            replay_compose_group.output(),
        ]
        .into_iter()
        .enumerate()
        {
            let preserved = String::from_utf8(
                out.encode(Format::svg().preserve_text(true))
                    .unwrap()
                    .to_vec(),
            )
            .unwrap();
            for label in ["Frozen words", "Second V2", "Fresh V2"] {
                assert!(preserved.contains(label), "missing {label}");
            }
            FONT_OUTLINE_GLYPHS.with(|g| g.borrow_mut().clear());
            let outlined = out.encode(Format::svg()).unwrap();
            let outlined_str = std::str::from_utf8(&outlined).unwrap();
            assert!(!outlined_str.contains("<text"));
            // Actual finalized outlined SVG contains V1 (500x700) and V2 (300x450)
            // glyph outlines, never host_sans (400x600).
            assert!(outlined_str.contains("M0 0L500 0L500 700L0 700L0 0Z"));
            assert!(outlined_str.contains("M0 0L300 0L300 450L0 450L0 0Z"));
            assert!(!outlined_str.contains("M0 0L400 0L400 600L0 600L0 0Z"));
            // replay_compose (idx == 2) shares re_mix's cached outlined Output OnceLock with replay_canvas.
            if idx != 2 {
                FONT_OUTLINE_GLYPHS.with(|glyphs| {
                    let glyphs = glyphs.borrow();
                    assert!(glyphs.iter().any(|(id, _)| id.sha256 == v1_sha));
                    assert!(glyphs.iter().any(|(id, _)| id.sha256 == v2_sha));
                    assert!(glyphs.iter().all(|(id, _)| id.sha256 != host_sha));
                });
            }
            assert!(!out.encode(Format::png()).unwrap().is_empty());
        }
        return;
    }

    let mut coverage: Vec<char> = "Frozen wordsSecond V2Fresh V20".chars().collect();
    coverage.sort_unstable();
    coverage.dedup();
    let mut host_cov: Vec<char> = " 0123456789-.+eE\u{2212}\u{00d7}\u{202f}".chars().collect();
    host_cov.sort_unstable();
    host_cov.dedup();
    let host_font = build_test_font_with_box_glyph(HOST_FAMILY, &host_cov, 400, 600);
    let v1 = build_test_font_with_box_glyph(FAMILY, &coverage, 500, 700);
    let v2 = build_test_font_with_box_glyph(FAMILY, &coverage, 300, 450);
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("fonts")).unwrap();
    fs::write(dir.path().join("fonts/host_sans.ttf"), host_font).unwrap();
    fs::write(dir.path().join("v1.ttf"), v1).unwrap();
    fs::write(dir.path().join("v2.ttf"), v2).unwrap();
    let config = dir.path().join("fonts.conf");
    fs::write(
        &config,
        format!(
            "<fontconfig><dir>{}</dir><alias><family>sans-serif</family><prefer><family>{HOST_FAMILY}</family></prefer></alias></fontconfig>",
            dir.path().join("fonts").display()
        ),
    )
    .unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "font::canonical::tests::admission::linux_frozen_drawn_text_survives_deleted_and_replaced_same_family_font_files",
            "--nocapture",
        ])
        .env(CHILD, dir.path())
        .env("FONTCONFIG_FILE", config)
        .status()
        .unwrap();
    assert!(status.success());
}

#[cfg(target_os = "linux")]
#[test]
#[expect(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "isolated subprocess verifies zero font discovery for frozen/geometry standalone compose, missing-font rejection, distinct family preparation, same-family V1/V2 byte isolation, and once-per-row custom callbacks"
)]
fn linux_standalone_compose_canonical_text_lifecycle_and_zero_discovery_for_frozen_or_geometry() {
    use crate::composition::Placement;
    use crate::coordinates::Transform2D;
    use crate::elements::{CustomElementCallback, CustomElementScope, Element, Layer, Overlay};
    use crate::layout::PlacePoint;
    use crate::output::Format;
    use crate::text::TextWeight;
    use crate::theme::TextTheme;
    use crate::Text;
    use std::fs;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    const CHILD: &str = "LICHTUNG_TEST_STANDALONE_FONT_CHILD";
    const HOST_FAMILY: &str = "LichtungHostSans";
    const FAMILY: &str = "LichtungComposeEphemeral";
    const ALT_FAMILY: &str = "LichtungComposeAltSerif";

    if let Ok(dir) = std::env::var(CHILD) {
        let dir = std::path::PathBuf::from(dir);
        let fonts_dir = dir.join("fonts");
        let font_path = fonts_dir.join("ephemeral.ttf");
        let v1_bytes = fs::read(dir.join("v1.ttf")).unwrap();
        let v2_bytes = fs::read(dir.join("v2.ttf")).unwrap();
        let alt_bytes = fs::read(fonts_dir.join("alt_serif.ttf")).unwrap();
        let host_bytes = fs::read(fonts_dir.join("host_sans.ttf")).unwrap();
        let v1_sha: [u8; 32] = sha2::Sha256::digest(&v1_bytes).into();
        let v2_sha: [u8; 32] = sha2::Sha256::digest(&v2_bytes).into();
        let alt_sha: [u8; 32] = sha2::Sha256::digest(&alt_bytes).into();
        let host_sha: [u8; 32] = sha2::Sha256::digest(&host_bytes).into();

        let make_styled = |family: &str, label: &str, x: f64, y: f64| {
            let style = TextTheme::new(
                named_stack(&[family]),
                crate::Color::rgb(20, 40, 60),
                14.0,
                TextWeight::Normal,
                1.2,
            )
            .unwrap();
            Element::text(Text::new(label).style(style))
                .transform(Transform2D::figure_px())
                .offset(x, y)
                .unwrap()
        };

        // 1. Freeze both a base Output and a DrawnElement backed by ephemeral.ttf V1, then delete V1.
        fs::write(&font_path, &v1_bytes).unwrap();
        let (base_v1, piece_v1) = {
            let src = crate::Drawing::new()
                .size(240, 140)
                .add_with(
                    make_styled(FAMILY, "Frozen V1", 80.0, 35.0),
                    Overlay::default().name("v1"),
                )
                .unwrap();
            let eref = src.element_ref("v1").unwrap();
            let out = src.render().unwrap();
            let piece = out.drawn_element(&eref).unwrap();
            (out, piece)
        };
        fs::remove_file(&font_path).unwrap();

        // 2. Pure geometry, frozen fragments, hidden/empty text, and geometry-only custom layers
        //    must perform ZERO font discovery and must never reopen ephemeral.ttf.
        super::loading::reset_observations();
        FONT_DISCOVERY_CALLS.with(|c| c.set(0));
        let geom_calls = Arc::new(AtomicUsize::new(0));
        let geom_calls_cb = Arc::clone(&geom_calls);
        let piece_for_cb = piece_v1.clone();
        let geom_custom = Layer::new([Element::custom(
            CustomElementScope::Row,
            CustomElementCallback::new(move |_ctx| {
                geom_calls_cb.fetch_add(1, Ordering::SeqCst);
                Ok(vec![
                    Element::rect(0.0, 0.0, 12.0, 8.0)?,
                    Element::frozen(piece_for_cb.clone()),
                ])
            }),
        )])
        .x(crate::NumericValues::new("x", [1.0, 2.0]))
        .unwrap()
        .y(crate::NumericValues::new("y", [3.0, 4.0]))
        .unwrap();
        let _ = base_v1
            .compose([
                Placement::at(
                    Element::rect(0.0, 0.0, 20.0, 10.0).unwrap(),
                    PlacePoint::xy(10.0, 10.0).unwrap(),
                )
                .unwrap(),
                Placement::at(piece_v1.clone(), PlacePoint::xy(20.0, 40.0).unwrap()).unwrap(),
                Placement::at(
                    Element::group([Element::frozen(piece_v1.clone())]),
                    PlacePoint::xy(20.0, 60.0).unwrap(),
                )
                .unwrap(),
                Placement::at(
                    make_styled(FAMILY, "Hidden V1", 50.0, 50.0).visible(false),
                    PlacePoint::xy(10.0, 10.0).unwrap(),
                )
                .unwrap(),
                Placement::at(Element::text(""), PlacePoint::xy(10.0, 10.0).unwrap()).unwrap(),
                Placement::at(geom_custom, PlacePoint::xy(0.0, 0.0).unwrap()).unwrap(),
            ])
            .unwrap();
        assert_eq!(geom_calls.load(Ordering::SeqCst), 2);
        assert_eq!(
            FONT_DISCOVERY_CALLS.with(std::cell::Cell::get),
            0,
            "purely frozen, hidden, empty, or geometry-only standalone compose must not discover fonts"
        );
        assert!(super::loading::observations()
            .materialized
            .iter()
            .all(|(p, _)| p.file_name().and_then(|n| n.to_str()) != Some("ephemeral.ttf")));

        // 3. Fresh authored text requesting deleted family must fail canonical font preflight,
        //    even alongside a valid frozen fragment, without invalidating base_v1.
        assert!(base_v1
            .compose([Placement::at(
                make_styled(FAMILY, "Missing V1", 80.0, 80.0),
                PlacePoint::xy(10.0, 10.0).unwrap(),
            )
            .unwrap()])
            .is_err());
        assert!(base_v1
            .compose([Placement::at(
                Element::group([
                    Element::frozen(piece_v1.clone()),
                    make_styled(FAMILY, "Missing V1", 80.0, 80.0),
                ]),
                PlacePoint::xy(10.0, 10.0).unwrap(),
            )
            .unwrap()])
            .is_err());

        // 4. Fresh text with a distinct installed family prepares once independently of base_v1
        //    and preserves both base V1 (500x700) and fresh alt_serif (250x550) glyph outlines.
        super::loading::reset_observations();
        FONT_DISCOVERY_CALLS.with(|c| c.set(0));
        let comp_alt = base_v1
            .compose([Placement::at(
                make_styled(ALT_FAMILY, "Fresh alt", 0.0, 0.0),
                PlacePoint::xy(100.0, 80.0).unwrap(),
            )
            .unwrap()])
            .unwrap();
        assert_eq!(FONT_DISCOVERY_CALLS.with(std::cell::Cell::get), 1);
        assert!(super::loading::observations()
            .materialized
            .iter()
            .all(|(p, _)| p.file_name().and_then(|n| n.to_str()) != Some("ephemeral.ttf")));
        let preserved = String::from_utf8(
            comp_alt
                .output()
                .encode(Format::svg().preserve_text(true))
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(preserved.contains("Frozen V1") && preserved.contains("Fresh alt"));
        FONT_OUTLINE_GLYPHS.with(|g| g.borrow_mut().clear());
        let outlined =
            String::from_utf8(comp_alt.output().encode(Format::svg()).unwrap().to_vec()).unwrap();
        assert!(!outlined.contains("<text"));
        assert!(outlined.contains("M0 0L500 0L500 700L0 700L0 0Z"));
        assert!(outlined.contains("M0 0L250 0L250 550L0 550L0 0Z"));
        FONT_OUTLINE_GLYPHS.with(|glyphs| {
            let glyphs = glyphs.borrow();
            assert!(glyphs.iter().any(|(id, _)| id.sha256 == v1_sha));
            assert!(glyphs.iter().any(|(id, _)| id.sha256 == alt_sha));
            assert!(glyphs.iter().all(|(id, _)| id.sha256 != host_sha));
        });
        assert!(!comp_alt.output().encode(Format::png()).unwrap().is_empty());
        assert_eq!(FONT_DISCOVERY_CALLS.with(std::cell::Cell::get), 1);

        // 5. Custom callback returning native text runs once per actual row (cached from census
        //    into measure/emission), discovers fonts once, and does zero work on subsequent encodes.
        let cb_calls = Arc::new(AtomicUsize::new(0));
        let cb_calls_inner = Arc::clone(&cb_calls);
        let alt_layer = Layer::new([Element::custom(
            CustomElementScope::Row,
            CustomElementCallback::new(move |ctx| {
                let slot = ctx.row_slots[0];
                cb_calls_inner.fetch_add(1, Ordering::SeqCst);
                let style = TextTheme::new(
                    named_stack(&[ALT_FAMILY]),
                    crate::Color::rgb(20, 40, 60),
                    14.0,
                    TextWeight::Normal,
                    1.2,
                )
                .unwrap();
                Ok(vec![Element::text(
                    Text::new(format!("Row {slot}")).style(style),
                )
                .transform(Transform2D::figure_px())
                .offset(40.0, 30.0 + 30.0 * slot as f64)?])
            }),
        )])
        .x(crate::NumericValues::new("x", [1.0, 2.0]))
        .unwrap()
        .y(crate::NumericValues::new("y", [3.0, 4.0]))
        .unwrap();
        FONT_DISCOVERY_CALLS.with(|c| c.set(0));
        let comp_cb = base_v1
            .compose([Placement::at(alt_layer, PlacePoint::xy(10.0, 10.0).unwrap()).unwrap()])
            .unwrap();
        assert_eq!(cb_calls.load(Ordering::SeqCst), 2);
        assert_eq!(FONT_DISCOVERY_CALLS.with(std::cell::Cell::get), 1);
        let cb_svg = String::from_utf8(
            comp_cb
                .output()
                .encode(Format::svg().preserve_text(true))
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(cb_svg.contains("Row 0") && cb_svg.contains("Row 1"));
        assert!(!comp_cb.output().encode(Format::svg()).unwrap().is_empty());
        assert!(!comp_cb.output().encode(Format::png()).unwrap().is_empty());
        assert_eq!(cb_calls.load(Ordering::SeqCst), 2);
        assert_eq!(FONT_DISCOVERY_CALLS.with(std::cell::Cell::get), 1);

        // 6. Install V2 under the exact same family name as deleted V1; compose a mixed Group of
        //    frozen V1 + fresh V2, delete V2 on disk, and verify both distinct glyph outlines survive.
        fs::write(&font_path, &v2_bytes).unwrap();
        let blank_base = crate::Drawing::new().size(240, 140).render().unwrap();
        let comp_same_family = blank_base
            .compose([Placement::at(
                Element::group([
                    Element::frozen(piece_v1),
                    make_styled(FAMILY, "Fresh V2", 80.0, 90.0),
                ]),
                PlacePoint::xy(10.0, 10.0).unwrap(),
            )
            .unwrap()])
            .unwrap();
        fs::remove_file(&font_path).unwrap();
        super::loading::reset_observations();
        FONT_DISCOVERY_CALLS.with(|c| c.set(0));
        FONT_OUTLINE_GLYPHS.with(|g| g.borrow_mut().clear());
        let same_preserved = String::from_utf8(
            comp_same_family
                .output()
                .encode(Format::svg().preserve_text(true))
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(same_preserved.contains("Frozen V1") && same_preserved.contains("Fresh V2"));
        let same_outlined = String::from_utf8(
            comp_same_family
                .output()
                .encode(Format::svg())
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(!same_outlined.contains("<text"));
        assert!(same_outlined.contains("M0 0L500 0L500 700L0 700L0 0Z"));
        assert!(same_outlined.contains("M0 0L300 0L300 450L0 450L0 0Z"));
        assert!(!same_outlined.contains("M0 0L400 0L400 600L0 600L0 0Z"));
        FONT_OUTLINE_GLYPHS.with(|glyphs| {
            let glyphs = glyphs.borrow();
            assert!(glyphs.iter().any(|(id, _)| id.sha256 == v1_sha));
            assert!(glyphs.iter().any(|(id, _)| id.sha256 == v2_sha));
            assert!(glyphs.iter().all(|(id, _)| id.sha256 != host_sha));
        });
        assert!(!comp_same_family
            .output()
            .encode(Format::png())
            .unwrap()
            .is_empty());
        assert_eq!(FONT_DISCOVERY_CALLS.with(std::cell::Cell::get), 0);
        assert!(super::loading::observations()
            .materialized
            .iter()
            .all(|(p, _)| p.file_name().and_then(|n| n.to_str()) != Some("ephemeral.ttf")));
        return;
    }

    let mut coverage: Vec<char> = "Frozen V1Fresh V2HiddenMissingaltRow 01".chars().collect();
    coverage.sort_unstable();
    coverage.dedup();
    let mut host_cov: Vec<char> = " 0123456789-.+eE\u{2212}\u{00d7}\u{202f}".chars().collect();
    host_cov.sort_unstable();
    host_cov.dedup();
    let host_font = build_test_font_with_box_glyph(HOST_FAMILY, &host_cov, 400, 600);
    let v1 = build_test_font_with_box_glyph(FAMILY, &coverage, 500, 700);
    let v2 = build_test_font_with_box_glyph(FAMILY, &coverage, 300, 450);
    let alt = build_test_font_with_box_glyph(ALT_FAMILY, &coverage, 250, 550);
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("fonts")).unwrap();
    fs::write(dir.path().join("fonts/host_sans.ttf"), host_font).unwrap();
    fs::write(dir.path().join("fonts/alt_serif.ttf"), alt).unwrap();
    fs::write(dir.path().join("v1.ttf"), v1).unwrap();
    fs::write(dir.path().join("v2.ttf"), v2).unwrap();
    let config = dir.path().join("fonts.conf");
    fs::write(
        &config,
        format!(
            "<fontconfig><dir>{}</dir><alias><family>sans-serif</family><prefer><family>{HOST_FAMILY}</family></prefer></alias></fontconfig>",
            dir.path().join("fonts").display()
        ),
    )
    .unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "font::canonical::tests::admission::linux_standalone_compose_canonical_text_lifecycle_and_zero_discovery_for_frozen_or_geometry",
            "--nocapture",
        ])
        .env(CHILD, dir.path())
        .env("FONTCONFIG_FILE", config)
        .status()
        .unwrap();
    assert!(status.success());
}
