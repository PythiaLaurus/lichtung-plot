use super::super::query::{check_catalog, families};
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
fn family_selections_roundtrip_without_changing_native_identity() {
    let serif = FontFamily::parse_selection("SERIF").unwrap();
    assert_eq!(serif, FontFamily::generic(GenericFontFamily::Serif));
    assert_eq!(serif.selection(), "SERIF");
    let literal = FontFamily::named("serif").unwrap();
    assert_ne!(serif, literal);
    assert_eq!(literal.selection(), r#""serif""#);
    for name in ["A family with spaces", "A,B", r#"A "quoted" \ family"#] {
        let family = FontFamily::named(name).unwrap();
        let parsed = FontFamily::parse_selection(&family.selection()).unwrap();
        assert_eq!(parsed, family);
        assert_eq!(parsed.name(), Some(name));
    }
    for invalid in [
        "",
        " leading",
        "\"unterminated",
        "\"bad\\z\"",
        "\"bad\"quote\"",
    ] {
        assert!(FontFamily::parse_selection(invalid).is_err(), "{invalid:?}");
    }
    let quoted = FontFamily::parse_selection(r#""A family""#).unwrap();
    let stack = FontStack::new([quoted.clone(), serif.clone(), quoted]).unwrap();
    let copied = stack.try_copy().unwrap();
    assert_eq!(
        copied
            .families()
            .iter()
            .map(FontFamily::selection)
            .collect::<Vec<_>>(),
        [r#""A family""#, "SERIF", r#""A family""#]
    );
}

#[test]
fn font_reports_group_real_variants_and_keep_unknown_source_issues() {
    let root = tempfile::tempdir().unwrap();
    for (file, family, weight, broken) in [
        ("regular.ttf", "Actual Serif", 400, false),
        ("duplicate-bad.ttf", "Actual Serif", 400, true),
        ("bold-bad.ttf", "Partial Family", 700, true),
        ("partial-regular.ttf", "Partial Family", 400, false),
        ("none.ttf", "None Family", 400, true),
        ("literal.ttf", "serif", 400, false),
    ] {
        fs::write(root.path().join(file), variant(family, weight, broken)).unwrap();
    }
    fs::write(
        root.path().join("name-only.ttf"),
        super::loading::name_only("Unverified Family", 0),
    )
    .unwrap();
    fs::write(root.path().join("unknown.ttf"), [0; 16]).unwrap();
    let mut core = catalog(
        root.path(),
        &HostGenericNames {
            serif: vec![
                "Missing Preferred".into(),
                "Actual Serif".into(),
                "None Family".into(),
            ],
            monospace: vec!["None Family".into(), "Actual Serif".into()],
            ..HostGenericNames::default()
        },
    );
    let list = families(&core)
        .unwrap()
        .into_values()
        .map(|family| family.selection())
        .collect::<Vec<_>>();
    assert!(list.contains(&r#""serif""#.to_owned()));
    assert!(!list.contains(&"serif".into()));
    assert!(core.fonts.files.is_empty());
    let before = FONT_SELECTION_PROBES.with(std::cell::Cell::get);
    let reports = check_catalog(
        &mut core,
        FontScope::try_from(&[
            "SERIF",
            r#""serif""#,
            "Partial Family",
            "None Family",
            "Unverified Family",
            "Missing",
            "monospace",
        ])
        .unwrap(),
    )
    .unwrap();
    assert_eq!(reports[0].requested, "SERIF");
    assert_eq!(reports[0].family.as_deref(), Some("Actual Serif"));
    assert_eq!(reports[1].family.as_deref(), Some(r#""serif""#));
    assert_eq!(reports[0].support, FontSupport::Full);
    assert_eq!(reports[0].variants.len(), 1);
    assert!(reports[0].variants[0].supported);
    assert_eq!(reports[0].variants[0].weight, 400);
    assert_eq!(reports[0].variants[0].name, None);
    assert!(reports[0]
        .source_issues
        .iter()
        .any(|issue| issue.path.ends_with("duplicate-bad.ttf")));
    assert!(!reports[0]
        .source_issues
        .iter()
        .any(|issue| issue.path.ends_with("unknown.ttf")));
    assert_eq!(reports[2].support, FontSupport::Partial);
    assert_eq!(reports[2].variants.len(), 2);
    assert_eq!(
        (
            reports[2].variants[1].weight,
            reports[2].variants[1].supported
        ),
        (700, false)
    );
    assert!(reports[2].variants[1].reason.is_some());
    assert_eq!(reports[3].support, FontSupport::None);
    assert_eq!(reports[4].discovery, FontDiscovery::Found);
    assert_eq!(reports[4].support, FontSupport::NotChecked);
    assert!(reports[4].variants.is_empty());
    assert_eq!(reports[5].discovery, FontDiscovery::Undetermined);
    assert_eq!(reports[5].support, FontSupport::NotChecked);
    assert!(reports[5]
        .source_issues
        .iter()
        .any(|issue| issue.path.ends_with("unknown.ttf")));
    // Discovery fixes the generic before candidate admission. A confirmed
    // but rejected first family must not move to a later usable family.
    assert_eq!(reports[6].family.as_deref(), Some("None Family"));
    assert_eq!(reports[6].support, FontSupport::None);
    assert_eq!(FONT_SELECTION_PROBES.with(std::cell::Cell::get), before);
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
