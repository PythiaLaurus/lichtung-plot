//! Bounded generated-input witnesses of the real file-backed B2 lifecycle.
use super::*;

pub(super) fn reset_observations() {
    LOAD_OBSERVATIONS.with_borrow_mut(|observed| *observed = LoadObservations::default());
}

pub(super) fn observations() -> LoadObservations {
    LOAD_OBSERVATIONS.with_borrow(Clone::clone)
}

pub(super) fn print_observations(label: &str, observed: &LoadObservations) {
    eprintln!(
        "{label}: metadata_bytes={} full_bytes={} hash_bytes={} materializations={} capability_faces={} frozen_bytes={} frozen_files={}",
        observed.metadata_bytes.values().sum::<usize>(),
        observed.full_bytes,
        observed.hash_bytes,
        observed.materialized.len(),
        observed.face_checks.len(),
        observed.frozen_files.iter().map(|(_, length)| length).sum::<usize>(),
        observed.frozen_files.len(),
    );
    eprintln!("{observed:#?}");
}

pub(super) fn assert_two_operations(first: &LoadObservations, total: &LoadObservations) {
    assert!(!first.metadata_bytes.is_empty());
    assert!(first.full_bytes > 0);
    assert_eq!(total.full_bytes, first.full_bytes * 2);
    assert_eq!(total.hash_bytes, first.hash_bytes * 2);
    assert_eq!(first.hash_bytes, first.full_bytes);
    assert_eq!(total.metadata_bytes.len(), first.metadata_bytes.len());
    for (path, count) in &first.metadata_bytes {
        assert_eq!(total.metadata_bytes[path], count * 2);
    }
    assert_eq!(
        total.materialized,
        [&first.materialized[..], &first.materialized[..]].concat()
    );
    assert_eq!(
        total.face_checks,
        [&first.face_checks[..], &first.face_checks[..]].concat()
    );
    assert_eq!(total.frozen_files, first.frozen_files);
}

pub(super) fn indexed_environment(root: &Path, generic: &str) -> PreparedFontEnvironment {
    let roots = ordinal_roots(vec![root.to_path_buf()], None).unwrap();
    let index = discover_indexed_files(&roots, None).unwrap();
    PreparedFontEnvironment::for_core(
        CanonicalFontCore::from_index(
            index,
            &HostGenericNames {
                sans_serif: vec![generic.into()],
                ..HostGenericNames::default()
            },
            FontPreparation::new(),
            scalar_presence_map(),
        )
        .unwrap(),
    )
    .unwrap()
}

pub(super) fn name_only(family: &str, payload: usize) -> Vec<u8> {
    let font = build_test_font_with_coverage(family, &['A']);
    let raw = ttf_parser::RawFace::parse(&font, 0).unwrap();
    build_sfnt(vec![
        (
            *b"name",
            raw.table(ttf_parser::Tag::from_bytes(b"name"))
                .unwrap()
                .to_vec(),
        ),
        (*b"zzzz", vec![0x56; payload]),
    ])
}

fn collection(faces: &[Option<Vec<u8>>]) -> Vec<u8> {
    let mut bytes = b"ttcf\0\x01\0\0".to_vec();
    push_u32(&mut bytes, u32::try_from(faces.len()).unwrap());
    for _ in faces {
        push_u32(&mut bytes, u32::MAX);
    }
    for (index, face) in faces.iter().enumerate() {
        let Some(face) = face else { continue };
        let offset = u32::try_from(bytes.len()).unwrap();
        set_u32(&mut bytes, 12 + index * 4, offset);
        let mut face = face.clone();
        for record in 0..usize::from(u16::from_be_bytes([face[4], face[5]])) {
            let position = 12 + record * 16 + 8;
            let old = u32::from_be_bytes(face[position..position + 4].try_into().unwrap());
            set_u32(&mut face, position, old + offset);
        }
        bytes.extend(face);
    }
    bytes
}

#[test]
fn projected_family_names_match_the_locked_parser_across_supported_name_layouts() {
    let base = build_test_font_with_coverage("Projection", &['A']);
    let tables = super::admission::tables(&base);
    let original = &tables.iter().find(|(tag, _)| tag == b"name").unwrap().1;
    let storage = usize::from(u16::from_be_bytes([original[4], original[5]]));

    let mut padded = original[..storage].to_vec();
    padded.extend([0; 16]);
    padded.extend_from_slice(&original[storage..]);
    set_u16(&mut padded, 4, u16::try_from(storage + 16).unwrap());

    // Exercise the locked parser's version-1 language-record layout, not a
    // separate interpretation of OpenType conformance. Matching ignores these
    // language tags, but must preserve original family record ordinals.
    let mut version_one = padded[..6].to_vec();
    push_u16(&mut version_one, 1);
    version_one.extend([0; 4]);
    version_one.extend_from_slice(&padded[6..]);
    set_u16(&mut version_one, 0, 1);
    set_u16(&mut version_one, 4, u16::try_from(storage + 22).unwrap());

    for names in [original.clone(), padded, version_one] {
        let mut edited = tables.clone();
        edited.iter_mut().find(|(tag, _)| tag == b"name").unwrap().1 = names;
        let bytes = build_sfnt(edited);
        let face = ttf_parser::Face::parse(&bytes, 0).unwrap();
        let expected = decode_family_names(face.names(), None).unwrap();
        assert!(expected.iter().any(|name| name.value == "Projection"));
        reset_observations();
        let indexed = index::generated(bytes).unwrap();
        assert_eq!(indexed.faces.len(), 1);
        assert_eq!(indexed.faces[0].index, 0);
        assert_eq!(indexed.faces[0].names, expected);
        assert!(indexed.issues.is_empty());
        let observed = observations();
        assert_eq!(observed.full_bytes, 0);
        assert_eq!(observed.hash_bytes, 0);
        assert!(observed.face_checks.is_empty());
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one shared TTC witness exercises late admission, fixed generics, seal and visitation order"
)]
fn collection_indices_late_pairs_fixed_generic_and_seal_have_one_materialization_boundary() {
    let directory = tempfile::tempdir().unwrap();
    let ttc = collection(&[
        None,
        Some(build_test_font_with_coverage("One", &['A', 'B'])),
        Some(build_test_font_with_coverage("Two", &['A'])),
    ]);
    let later = build_test_font_with_coverage("Later", &['A']);
    fs::write(directory.path().join("shared.ttc"), &ttc).unwrap();
    fs::write(directory.path().join("later.ttf"), &later).unwrap();
    fs::write(
        directory.path().join("never.ttf"),
        build_test_font_with_coverage("Never", &['A']),
    )
    .unwrap();
    fs::write(
        directory.path().join("truncated.ttc"),
        b"ttcf\0\x01\0\0\xff\xff\xff\xff",
    )
    .unwrap();
    reset_observations();
    let environment = indexed_environment(directory.path(), "One");
    let one = named_stack(&["One"]);
    let two = named_stack(&["Two"]);
    environment
        .admit_text(&one, RequestedWeight::Normal, "A", None)
        .unwrap();
    let original = environment
        .prepared_pair(&one, RequestedWeight::Normal)
        .unwrap()
        .unwrap();
    assert_eq!(original.primary.face_index, 1);
    assert_eq!(
        original.primary.sha256.as_slice(),
        Sha256::digest(&ttc).as_slice()
    );
    let first = observations();
    assert_eq!(first.full_bytes, ttc.len());
    assert_eq!(
        first
            .face_checks
            .iter()
            .map(|(_, index)| *index)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
    environment
        .admit_text(&two, RequestedWeight::Bold, "A", None)
        .unwrap();
    assert_eq!(
        environment
            .prepared_pair(&two, RequestedWeight::Bold)
            .unwrap()
            .unwrap()
            .primary
            .face_index,
        2
    );
    assert_eq!(observations(), first);
    environment
        .admit_text(&named_stack(&["Later"]), RequestedWeight::Normal, "A", None)
        .unwrap();
    assert_eq!(observations().full_bytes, ttc.len() + later.len());
    let generic = FontStack::new([FontFamily::generic(GenericFontFamily::SansSerif)]).unwrap();
    environment
        .admit_text(&generic, RequestedWeight::Normal, "A", None)
        .unwrap();
    assert_eq!(
        environment
            .prepared_pair(&generic, RequestedWeight::Normal)
            .unwrap()
            .unwrap()
            .primary,
        original.primary
    );
    assert_eq!(
        environment
            .prepared_pair(&one, RequestedWeight::Normal)
            .unwrap()
            .unwrap(),
        original
    );
    assert_eq!(observations().materialized.len(), 2);
    environment.operation().unwrap().seal_fonts().unwrap();
    let before = observations();
    assert!(environment
        .admit_text(&named_stack(&["Never"]), RequestedWeight::Normal, "A", None)
        .is_err());
    assert!(environment
        .admit_text(&one, RequestedWeight::Normal, "B", None)
        .is_err());
    assert_eq!(observations(), before);
    let registry = SealedTextVerifier::new(&environment)
        .retain_fonts()
        .unwrap();
    assert_eq!(registry.files.len(), 2);
    assert_eq!(
        registry
            .files
            .iter()
            .map(|file| file.bytes.len())
            .sum::<usize>(),
        ttc.len() + later.len()
    );

    // Different file/pair visitation order changes storage ordinals, not SHA
    // ranking or selections. First-use pair ordinals deliberately differ.
    let reordered = indexed_environment(directory.path(), "One");
    reordered
        .admit_text(&named_stack(&["Later"]), RequestedWeight::Normal, "A", None)
        .unwrap();
    reordered
        .admit_text(&two, RequestedWeight::Bold, "A", None)
        .unwrap();
    reordered
        .admit_text(&one, RequestedWeight::Normal, "A", None)
        .unwrap();
    let selected = reordered
        .prepared_pair(&one, RequestedWeight::Normal)
        .unwrap()
        .unwrap();
    assert_eq!(
        selected.provenance.candidates,
        original.provenance.candidates
    );
    assert_eq!(selected.primary, original.primary);
    assert_eq!(selected.selected_scalars, original.selected_scalars);
}

#[test]
fn consumed_metadata_changes_fail_even_with_restored_mtime_and_do_not_publish_a_pair() {
    let foo = build_test_font_with_coverage("Foo", &['A']);
    let mut directory_change = foo.clone();
    directory_change[16] ^= 1; // A directory checksum, not a changed family string.
    for changed in [
        build_test_font_with_coverage("Bar", &['A']),
        directory_change,
    ] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("font.ttf");
        fs::write(&path, &foo).unwrap();
        let canonical_path = fs::canonicalize(&path).unwrap();
        let environment = indexed_environment(directory.path(), "Foo");
        let old_modified = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(foo.len(), changed.len());
        fs::write(&path, &changed).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(old_modified))
            .unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().modified().unwrap(),
            old_modified
        );
        let stack = named_stack(&["Foo"]);
        reset_observations();
        let result = environment.admit_text(&stack, RequestedWeight::Normal, "A", None);
        assert!(
            matches!(&result, Err(FontError::ChangedFile(changed)) if changed == &canonical_path),
            "{result:?}; supplied={path:?}"
        );
        assert_eq!(observations().full_bytes, changed.len());
        assert!(observations().face_checks.is_empty());
        assert!(environment
            .prepared_pair(&stack, RequestedWeight::Normal)
            .unwrap()
            .is_none());
    }
}

#[test]
fn indexed_source_replacement_and_materialization_io_are_not_content_rejections() {
    for replacement in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("font.ttf");
        let bytes = build_test_font_with_coverage("Foo", &['A']);
        fs::write(&path, &bytes).unwrap();
        let environment = indexed_environment(directory.path(), "Foo");
        if replacement {
            fs::rename(&path, directory.path().join("original-kept-for-identity")).unwrap();
            fs::write(&path, &bytes).unwrap();
        } else {
            fs::remove_file(&path).unwrap();
        }
        let result =
            environment.admit_text(&named_stack(&["Foo"]), RequestedWeight::Normal, "A", None);
        if replacement {
            assert!(matches!(result, Err(FontError::ChangedFile(_))));
        } else {
            assert!(matches!(result, Err(FontError::Io { .. })));
        }
        assert!(environment.core.read().unwrap().prepared_pairs.is_empty());
    }
}
