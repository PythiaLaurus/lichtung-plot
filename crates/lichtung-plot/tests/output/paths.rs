use super::*;
use std::fs;

#[test]
fn completed_destination_replaces_existing_file_without_touching_base() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path();
    let base = directory.join("report");
    let completed = directory.join("report.svg");
    fs::write(&base, "unsuffixed source artifact").unwrap();
    fs::write(&completed, "old completed artifact").unwrap();

    Plot::drawing()
        .size(80, 60)
        .svg_preserve_text(&base)
        .unwrap();

    assert_eq!(
        fs::read_to_string(&base).unwrap(),
        "unsuffixed source artifact"
    );
    assert!(fs::read_to_string(completed).unwrap().starts_with("<svg"));
    assert_eq!(fs::read_dir(directory).unwrap().count(), 2);
}
