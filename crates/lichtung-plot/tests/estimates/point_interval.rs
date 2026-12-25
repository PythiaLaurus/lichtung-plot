use super::*;
use lichtung_plot::{coordinates::DataCoordinate, elements::ElementRole, Result};

#[test]
fn point_interval_keeps_the_supplied_center_and_both_asymmetric_caps() -> Result<()> {
    let frame = Plot::point_interval(
        CategoryValues::new("group", ["a"])?,
        NumericValues::new("estimate", [1.]),
        Bounds::new(
            NumericValues::new("lo", [-1.]),
            NumericValues::new("hi", [5.]),
        ),
    )
    .render_for_picking()?;
    for (x, role) in [
        (-1., ElementRole::ErrorCap),
        (1., ElementRole::Point),
        (5., ElementRole::ErrorCap),
    ] {
        let position = frame.project((x, DataCoordinate::category("a")))?.unwrap();
        assert!(frame
            .hit_test(position)?
            .iter()
            .any(|hit| hit.element().is_some_and(|e| e.role() == role)));
    }
    Ok(())
}

#[test]
fn point_interval_clips_extreme_bounds_before_projection_without_adding_caps() -> Result<()> {
    let frame = Plot::point_interval(
        CategoryValues::new("group", ["a"])?,
        NumericValues::new("estimate", [0.]),
        Bounds::new(
            NumericValues::new("lo", [-f64::MAX]),
            NumericValues::new("hi", [f64::MAX]),
        ),
    )
    .x_limits(-1., 1.)
    .render_for_picking()?;
    for x in [-0.99, 0.99] {
        let position = frame.project((x, DataCoordinate::category("a")))?.unwrap();
        assert!(frame.hit_test(position)?.iter().any(|hit| hit
            .element()
            .is_some_and(|e| e.role() == ElementRole::ErrorBar)));
    }
    assert!(!frame
        .elements()
        .iter()
        .any(|e| e.role() == ElementRole::ErrorCap));
    Ok(())
}
