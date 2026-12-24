use super::*;
use crate::alpha::{AlphaEncoding, AlphaValues};

#[test]
fn alpha_preserves_original_filtered_slots_coincident_points_paint_order_and_outlines() {
    let configured = Plot::scatter(
        crate::NumericValues::new("x", [1.0, f64::NAN, 1.0, 1.0]),
        crate::NumericValues::new("y", [1.0, 2.0, 1.0, 1.0]),
    )
    .source_rows(crate::data::SourceRows::new([100, 200, 300, 400]).unwrap())
    .with_alpha(
        AlphaTarget::Point,
        AlphaEncoding::observations(
            AlphaValues::categorical(
                crate::CategoryValues::new("confidence", ["low", "\u{10ffff}", "mid", "low"])
                    .unwrap(),
                |level| match level {
                    "low" => 0.0,
                    "mid" => 128.0 / 255.0,
                    _ => 42.0 / 255.0,
                },
            )
            .unwrap(),
        ),
    )
    .x_limits(0.0, 2.0)
    .y_limits(0.0, 2.0)
    .legend(crate::guides::LegendPolicy::Hidden);
    let source = configured.clone().erase();
    let operation = crate::font::canonical::OperationContext::new();
    let (prepared, ranges) = crate::data::with_source_data_for_test(
        &source,
        &operation,
        crate::orchestrator::registration::RowSelection::Full,
        |data| PreparedScatter::new(source.description(), data).unwrap(),
    )
    .unwrap();
    assert_eq!(prepared.checked_primary_mark_count().unwrap(), 3);
    assert_eq!(
        prepared.groups[0]
            .points
            .iter()
            .map(|point| (point.alpha.slot, point.alpha.source_row))
            .collect::<Vec<_>>(),
        [(0, 100), (2, 300), (3, 400)]
    );
    assert_eq!(ranges, [(1.0, 1.0); 2]);
    let theme = crate::Theme::publication().resolve().unwrap();
    let text = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&theme, &text);
    crate::orchestrator::with_prepared_plot_for_test(
        &source,
        &theme,
        |_| Ok(()),
        |chart, inputs, theme, _operation, round| {
            let hidden_alpha = &inputs.plots[0].guide.alpha;
            assert!(inputs.plots[0].guide.descriptor.is_none());
            assert_eq!(hidden_alpha.inputs, *source.description().alpha_inputs());
            assert_eq!(hidden_alpha.sources[0].glyphs[0].members.len(), 3);
            let measurement = inputs.assignment_factory().assign(
                chart
                    .sizing_request()
                    .assigned_size()
                    .unwrap_or(crate::layout::RootSize::new(1, 1)),
            );
            let registered = &inputs.plots[0];
            let factory = inputs
                .plot_assignment_factory(&measurement, &registered.scope.id)
                .unwrap();
            let entry = factory
                .assign(
                    crate::orchestrator::assignment::PlotAllocationInputs::for_test(
                        measurement.measurement_size,
                        crate::layout::PixelRect::new(10.0, 600.0, 20.0, 420.0),
                        round,
                        &registered.scope.address,
                    ),
                    round,
                    None,
                )
                .unwrap();
            let selected = crate::orchestrator::measure_plot(
                &factory,
                entry,
                crate::decorations::legend::discrete::scoped::GuideConsumption {
                    use_kind: crate::decorations::legend::discrete::scoped::GuideUse::Hidden,
                    ..crate::decorations::legend::discrete::scoped::SUPPRESSED_GUIDES
                },
                &crate::layout::fit::FitScope::root(),
            )
            .unwrap()
            .1;
            let crate::layout::interior::MarkPayload::Scatter(payload) =
                &selected.marks.as_ref().unwrap().payload
            else {
                panic!("Scatter payload")
            };
            assert_eq!(
                payload
                    .groups
                    .iter()
                    .map(|(points, style)| (points.len(), style.color.get_alpha()))
                    .collect::<Vec<_>>(),
                [(1, 0.0), (1, 128.0 / 255.0), (1, 0.0)]
            );
            let outline = chart
                .point_style(
                    theme,
                    (0, 0, 0),
                    theme.marks.get_points().get_radii().get_scatter(),
                )
                .outline;
            assert!(payload
                .groups
                .iter()
                .all(|(_, style)| style.outline == outline));
            let first = payload.groups[0].0[0];
            assert!(payload.groups.iter().all(|(points, _)| points[0] == first));
            let visible = configured
                .clone()
                .legend(crate::guides::LegendPolicy::Visible(
                    crate::guides::LegendPosition::OutsideRight,
                ))
                .labels(crate::formatting::Labels::raw())
                .erase();
            let descriptor = crate::decorations::legend::discrete::PreparedGuide::prepare_for_test(
                &visible,
                theme,
                crate::guides::LegendComposition::Combined,
            )
            .unwrap()
            .unwrap();
            let section = &descriptor.sections[0];
            assert_eq!(
                section
                    .entries()
                    .iter()
                    .map(|entry| entry.display_label.as_str())
                    .collect::<Vec<_>>(),
                ["low", "mid"]
            );
            let crate::decorations::legend::discrete::GuideSectionBody::Alpha(alpha) =
                &section.body
            else {
                panic!("declared point alpha body")
            };
            assert_eq!(
                alpha.sources()[0].glyphs[0]
                    .members
                    .iter()
                    .map(|member| member.value.alpha)
                    .collect::<Vec<_>>(),
                [0.0, 128.0 / 255.0, 0.0]
            );
            assert_eq!(alpha.sources()[0].input.values().unwrap().len(), 4);
            assert_eq!(hidden_alpha.sources[0].glyphs, alpha.sources()[0].glyphs);
            assert_eq!(hidden_alpha.sources[0].input, alpha.sources()[0].input);
            let calls = crate::font::canonical::FONT_DISCOVERY_CALLS.with(std::cell::Cell::get);
            let error = source
                .clone()
                .with_alpha(
                    AlphaTarget::Point,
                    AlphaEncoding::observations(AlphaValues::new("confidence", [0.0; 3]).unwrap()),
                )
                .preflight()
                .unwrap_err();
            assert!(matches!(error, Error::Data(_)));
            assert_eq!(
                crate::font::canonical::FONT_DISCOVERY_CALLS.with(std::cell::Cell::get),
                calls
            );
        },
    )
    .unwrap();
}

#[test]
fn reversed_auto_axis_preserves_the_outer_stroke_of_a_mapped_point() -> crate::Result<()> {
    use crate::{layout::PanelPath, scales::SizeScale, NumericValues as N};

    let frame = Plot::scatter(N::new("x", [0., 1., 2.]), N::new("y", [0.; 3]))
        .size(600, 600)
        .point_size(N::new("s", [1., 2., 3.]), SizeScale::area(2., 36.)?)
        .point_size_legend(false)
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
