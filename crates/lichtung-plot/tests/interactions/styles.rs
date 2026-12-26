use super::*;

#[test]
fn interaction_duplicate_identity_includes_condition_group_and_hue() {
    // Each of rows 1–3 differs from row 0 in exactly one key.
    let condition = CategoryValues::new(
        "condition",
        ["Before", "After", "Before", "Before", "Before"],
    )
    .unwrap();
    let group = CategoryValues::new("group", ["g1", "g1", "g2", "g1", "g1"]).unwrap();
    let hue = CategoryValues::new("hue", ["h1", "h1", "h1", "h2", "h1"]).unwrap();
    let estimate = NumericValues::new("estimate", [1., 2., 3., 4., 5.]);
    let lower = NumericValues::new("lower", [0.; 5]);
    let upper = NumericValues::new("upper", [6.; 5]);
    let error = Plot::interaction(condition, estimate, group, Bounds::new(lower, upper))
        .hue(hue)
        .preflight()
        .unwrap_err()
        .to_string();

    assert!(error.contains("duplicate (condition, group, hue)") && error.contains("source row 4"));
}
