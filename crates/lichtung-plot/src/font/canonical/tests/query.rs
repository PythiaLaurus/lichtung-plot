use super::super::query::check_catalog;
use super::*;

fn catalog(directory: &Path, generics: &HostGenericNames) -> CanonicalFontCore {
    let roots = ordinal_roots(vec![directory.to_path_buf()], None).unwrap();
    let index = discover_indexed_files_for(&roots, None, true).unwrap();
    CanonicalFontCore::from_index(
        index,
        generics,
        FontPreparation::new(),
        scalar_presence_map(),
    )
    .unwrap()
}

fn variant(family: &str, weight: u16, broken: bool) -> Vec<u8> {
    let mut tables = super::admission::tables(&build_test_font_with_coverage(family, &['A']));
    let os2 = &mut tables.iter_mut().find(|(tag, _)| tag == b"OS/2").unwrap().1;
    set_u16(os2, 4, weight);
    if broken {
        tables.retain(|(tag, _)| tag != b"head");
    }
    build_sfnt(tables)
}

#[test]
fn quoted_generic_name_round_trips_as_a_literal_family() {
    let literal = FontFamily::named("serif").unwrap();
    let parsed = FontFamily::parse_selection(&literal.selection()).unwrap();
    assert_eq!(parsed, literal);
    assert_ne!(parsed, FontFamily::generic(GenericFontFamily::Serif));
}

#[test]
fn rejected_bold_face_does_not_disqualify_the_regular_variant() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("regular.ttf"),
        variant("Partial", 400, false),
    )
    .unwrap();
    fs::write(root.path().join("bold.ttf"), variant("Partial", 700, true)).unwrap();
    let mut core = catalog(root.path(), &HostGenericNames::default());
    let reports = check_catalog(&mut core, FontScope::try_from("Partial").unwrap()).unwrap();
    let report = &reports[0];
    assert_eq!(report.support, FontSupport::Partial);
    let [regular, bold] = report.variants.as_slice() else {
        panic!("the two weights must stay distinct")
    };
    assert_eq!((regular.weight, regular.supported), (400, true));
    assert_eq!((bold.weight, bold.supported), (700, false));
}

#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "android", target_os = "redox"))
))]
#[test]
fn configured_generics_keep_complete_preference_lists() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fonts.conf");
    fs::write(&path, r"<fontconfig>
      <alias><family>sans-serif</family><prefer><family>missing</family><family>first</family></prefer><accept><family>acceptable</family></accept></alias>
      <alias><family>serif</family><prefer><family>unrelated</family></prefer></alias>
      <alias><family>sans serif</family><prefer><family>second</family></prefer><default><family>default</family></default></alias>
    </fontconfig>").unwrap();
    let mut config = BoundedFontConfig::default();
    assert!(merge_fontconfig_root(&mut config, &path, None).unwrap());
    let names =
        configured_generic_names(&config.aliases, &["sans-serif", "sans serif"], None).unwrap();
    assert_eq!(
        names,
        ["missing", "first", "second", "acceptable", "default"]
    );
}

#[cfg(unix)]
#[test]
fn local_read_failure_is_one_source_not_a_second_variant() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let a = root.path().join("a.ttf");
    let b = root.path().join("b.ttf");
    fs::write(&a, variant("Duplicate", 400, false)).unwrap();
    fs::write(&b, variant("Duplicate", 400, false)).unwrap();
    // Discovery reports the canonical source, even when the operating
    // system's temporary directory itself has an aliased path.
    let canonical_b = fs::canonicalize(&b).unwrap();

    for deny_both in [false, true] {
        fs::set_permissions(&a, fs::Permissions::from_mode(0o600)).unwrap();
        fs::set_permissions(&b, fs::Permissions::from_mode(0o600)).unwrap();
        let mut core = catalog(root.path(), &HostGenericNames::default());
        fs::set_permissions(&b, fs::Permissions::from_mode(0o000)).unwrap();
        if File::open(&b).is_ok() {
            // Privileged test runners can read mode-000 files.
            return;
        }
        if deny_both {
            fs::set_permissions(&a, fs::Permissions::from_mode(0o000)).unwrap();
        }
        let report = check_catalog(&mut core, FontScope::try_from("Duplicate").unwrap())
            .unwrap()
            .remove(0);
        assert_eq!(report.discovery, FontDiscovery::Found);
        assert_eq!(report.variants.len(), 1);
        assert_eq!(report.variants[0].supported, !deny_both);
        assert_eq!(
            report.support,
            if deny_both {
                FontSupport::None
            } else {
                FontSupport::Full
            }
        );
        assert_eq!(report.source_issues.len(), if deny_both { 2 } else { 1 });
        assert!(
            report.source_issues.iter().any(|issue| {
                issue.path == canonical_b && issue.reason.contains("open font source")
            }),
            "{:?}",
            report.source_issues
        );
        let environment = PreparedFontEnvironment::for_core(core).unwrap();
        let result = environment.resolve_pair(
            0,
            &named_stack(&["Duplicate"]),
            RequestedWeight::Normal,
            &['A'],
        );
        if deny_both {
            let error = result.unwrap_err().to_string();
            assert!(
                error.contains("a.ttf") && error.contains("b.ttf"),
                "{error}"
            );
        } else {
            assert!(result.is_ok());
        }
    }
}
