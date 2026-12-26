use super::*;
use crate::alpha::{AlphaEncoding, AlphaValues};

#[test]
fn filtering_keeps_the_original_alpha_slots_for_coincident_points() {
    let source = Plot::scatter(
        crate::NumericValues::new("x", [1.0, f64::NAN, 1.0, 1.0]),
        crate::NumericValues::new("y", [1.0, 2.0, 1.0, 1.0]),
    )
    .source_rows(crate::data::SourceRows::new([100, 200, 300, 400]).unwrap())
    .with_alpha(
        AlphaTarget::Point,
        AlphaEncoding::observations(AlphaValues::new("confidence", [0., 0.25, 0.5, 0.]).unwrap()),
    )
    .erase();
    let operation = crate::font::canonical::OperationContext::new();
    let (prepared, _, _) = crate::data::with_source_data_for_test(
        &source,
        &operation,
        crate::orchestrator::registration::RowSelection::Full,
        |data| PreparedScatter::new(source.description(), data).unwrap(),
    )
    .unwrap();
    assert_eq!(
        prepared.groups[0]
            .points
            .iter()
            .map(|point| (point.alpha.slot, point.alpha.source_row))
            .collect::<Vec<_>>(),
        [(0, 100), (2, 300), (3, 400)]
    );
}

#[test]
fn reversed_auto_axis_preserves_the_outer_stroke_of_a_mapped_point() -> crate::Result<()> {
    use crate::{layout::PanelPath, scales::SizeScale, NumericValues as N};

    let frame = Plot::scatter(N::new("x", [0., 1., 2.]), N::new("y", [0.; 3]))
        .size(600, 600)
        .point_size(N::new("s", [1., 2., 3.]), SizeScale::area(2., 36.)?)
        .show_point_size_legend(false)
        .x_reversed(true)
        .render_for_picking()?;
    let path = PanelPath::root();
    let (x, y) = frame.project_in(&path, (2., 0.))?.unwrap();
    // One pixel beyond the fill is still inside the publication outline.
    let hits = frame.hit_test((x - 37., y))?;
    assert!(hits.iter().any(|hit| hit.panel() == &path));
    Ok(())
}

#[test]
fn disjoint_marker_bounds_detect_overlap_and_preserve_isolated_sets() -> crate::Result<()> {
    use crate::style::PointShape;

    assert!(all_marker_bounds_disjoint(&[])?);
    assert!(all_marker_bounds_disjoint(&[(10.0, 20.0, 3.15)])?);
    // Disjoint across mixed sizes and vertical alignment.
    assert!(all_marker_bounds_disjoint(&[
        (10.0, 0.0, 3.15),
        (10.0, 20.0, 12.6),
        (40.0, 20.0, 3.15),
    ])?);
    // Touching or overlapping (including coincident) must return false.
    assert!(!all_marker_bounds_disjoint(&[
        (10.0, 10.0, 3.15),
        (16.3, 10.0, 3.15),
    ])?);
    assert!(!all_marker_bounds_disjoint(&[
        (10.0, 10.0, 3.15),
        (13.0, 10.0, 3.15),
    ])?);
    assert!(!all_marker_bounds_disjoint(&[
        (10.0, 10.0, 3.15),
        (10.0, 10.0, 3.15),
    ])?);
    assert!(!all_marker_bounds_disjoint(&[
        (0.0, 0.0, 3.15),
        (10.0, 0.0, 12.6),
    ])?);
    // Intersecting bounds do not prove separation even when the disks miss.
    assert!(!all_marker_bounds_disjoint(&[
        (0.0, 0.0, 3.15),
        (5.25, 5.25, 3.15),
    ])?);
    assert!(marker_outer_radius(&PointShape::Circle, 3.0, 0.3).is_some_and(|r| r >= 3.15));
    assert!(marker_outer_radius(
        &PointShape::Path(Box::new(crate::elements::Path2D::new())),
        3.0,
        0.3,
    )
    .is_none());
    Ok(())
}

#[test]
fn hollow_marker_picks_the_rim_and_leaves_the_center_open() -> crate::Result<()> {
    use crate::elements::picking_scene::PickSceneBuilder;
    use crate::render::backend::{Backend, Point2D, PointStyle};
    use crate::render::primitives::CanonicalScatter;
    use crate::style::PointShape;

    let center = [Point2D::new(50.0, 50.0)];
    let style = PointStyle::new((20, 80, 120), 4).with_shape(PointShape::HollowCircle);
    let scatter = CanonicalScatter::new(&center, &style, 100.0, None)?;
    let mut builder = PickSceneBuilder::new(None);
    builder.begin(100., 100.)?;
    builder.draw_canonical_scatter_with_pick_owners(&scatter, &[7])?;
    builder.end()?;
    let pick = builder.finish()?;
    assert!(pick.hit_owners((50., 50.), 0.)?.is_empty());
    assert_eq!(pick.hit_owners((50., 46.75), 0.)?, [7]);
    Ok(())
}
