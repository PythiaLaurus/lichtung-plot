use super::*;

#[test]
fn projected_span_validation_preserves_source_intent_without_reprojection_or_requantization() {
    let projection = Projection::new((0., 1.), (2., 3.), (0., 100., 0., 100.));
    // The aggregate may be nonzero even when cumulative addition lost it.
    let check = |axis, source: (f64, f64), nonzero| {
        let project = |value| match axis {
            AxisSide::Bottom => projection.project(value, 2.).0,
            AxisSide::Left => projection.project(0., value).1,
        };
        let projected = (project(source.0), project(source.1));
        let calls = Projection::test_projection_calls();
        let conversions =
            crate::render::coordinates::SPATIAL_CONVERSIONS.with(std::cell::Cell::get);
        let result = projection.validate_span(axis, source, projected, nonzero, "test polygon");
        assert_eq!(calls, Projection::test_projection_calls());
        assert_eq!(
            conversions,
            crate::render::coordinates::SPATIAL_CONVERSIONS.with(std::cell::Cell::get)
        );
        result
    };
    let error = check(AxisSide::Left, (2.5, 2.5), true).unwrap_err();
    assert!(matches!(error, crate::Error::Render(_)));
    assert!(error.to_string().contains("test polygon"));
    check(AxisSide::Left, (2.5, 2.5), false).unwrap();
    assert!(check(AxisSide::Bottom, (1e-9, 0.), true).is_err());
    check(AxisSide::Bottom, (0., 1. / (100. * 1024.)), true).unwrap();

    let outside = (2.0, 2.0 + 1e-9);
    let projected = (
        projection.project(outside.0, 2.5).0,
        projection.project(outside.1, 2.5).0,
    );
    projection
        .validate_span(
            AxisSide::Bottom,
            outside,
            projected,
            true,
            "outside interval",
        )
        .unwrap();
    let error = crate::render::backend::validate_line_points(&[
        crate::render::backend::Point2D::new(projected.0, 50.0),
        crate::render::backend::Point2D::new(projected.1, 50.0),
    ])
    .unwrap_err();
    assert!(error.to_string().contains("collapse"), "{error}");
}
