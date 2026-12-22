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
    // Built-in shapes yield positive circumradii; custom Path blocks omission.
    for shape in [
        PointShape::Circle,
        PointShape::Square,
        PointShape::Diamond,
        PointShape::TriangleUp,
        PointShape::TriangleDown,
    ] {
        assert!(marker_outer_radius(&shape, 3.0, 0.3).is_some_and(|r| r >= 3.15));
    }
    for shape in [
        PointShape::Plus,
        PointShape::Cross,
        PointShape::Asterisk,
        PointShape::HollowCircle,
        PointShape::HollowSquare,
        PointShape::HollowTriangleUp,
        PointShape::HollowDiamond,
    ] {
        assert!(
            marker_outer_radius(&shape, 3.0, 0.3).is_some_and(|r| r >= 3.0),
            "{shape:?}"
        );
    }
    assert!(marker_outer_radius(
        &PointShape::Path(Box::new(crate::elements::Path2D::new())),
        3.0,
        0.3,
    )
    .is_none());
    Ok(())
}

#[test]
fn eleven_orthogonal_shapes_render_svg_pdf_png_pgf_ps_recipe_and_fast_path() -> crate::Result<()> {
    use crate::elements::picking_scene::PickSceneBuilder;
    use crate::output::audit::{PublicationCheck, PublicationSpec};
    use crate::output::Format;
    use crate::render::backend::{Backend, Point2D, PointStyle};
    use crate::render::coordinates::QuantumPoint;
    use crate::render::primitives::{CanonicalMarkers, CanonicalScatter};
    use crate::style::PointShape;
    use crate::{NumericValues, Plot, Theme};

    assert_eq!(std::mem::size_of::<QuantumPoint>(), 16);

    let shapes = [
        PointShape::Circle,
        PointShape::Plus,
        PointShape::Square,
        PointShape::Cross,
        PointShape::TriangleUp,
        PointShape::HollowCircle,
        PointShape::Diamond,
        PointShape::Asterisk,
        PointShape::HollowSquare,
        PointShape::HollowTriangleUp,
        PointShape::HollowDiamond,
        PointShape::TriangleDown,
    ];
    let sample_pts = [
        Point2D::new(10.25, 20.5),
        Point2D::new(45.75, 60.125),
        Point2D::new(80.0, 35.0),
    ];
    let x = NumericValues::new("x", [1.0, 2.0, 3.0]);
    let y = NumericValues::new("y", [1.0, 2.5, 1.5]);
    let spec = PublicationSpec::custom(89.0)?.without_sampling();

    for shape in shapes {
        // 1. CanonicalMarkers compact center-indexed fast path (16 B/pt) and no halo on stroke-only shapes.
        let style = PointStyle::new((32, 110, 140), 4).with_shape(shape.clone());
        let scatter = CanonicalScatter::new(&sample_pts, &style, 100.0, None)?;
        match (&shape, &scatter.markers) {
            (PointShape::Circle, CanonicalMarkers::Circles { points, .. })
            | (PointShape::HollowCircle, CanonicalMarkers::HollowCircles { points, .. })
            | (
                PointShape::Square
                | PointShape::Diamond
                | PointShape::TriangleUp
                | PointShape::TriangleDown,
                CanonicalMarkers::Polygons { points, .. },
            )
            | (
                PointShape::HollowSquare | PointShape::HollowDiamond | PointShape::HollowTriangleUp,
                CanonicalMarkers::HollowPolygons { points, .. },
            )
            | (
                PointShape::Plus | PointShape::Cross | PointShape::Asterisk,
                CanonicalMarkers::OpenStrokes { points, .. },
            ) => assert_eq!(points.len(), 3, "{shape:?}"),
            other => panic!("unexpected CanonicalMarkers variant: {other:?}"),
        }
        if shape.is_stroke_only() {
            assert!(
                scatter.outline.is_none(),
                "stroke-only {shape:?} must suppress backdrop PointOutline halo"
            );
        } else {
            assert!(
                scatter.outline.is_some(),
                "filled {shape:?} must retain PointOutline"
            );
        }

        // 2. Theme-level Recipe round-trip preserves exact PointShape variant.
        let mut theme = Theme::publication();
        let primary = theme
            .marks
            .get_points()
            .get_primary()
            .clone()
            .shape(shape.clone())?;
        let points_theme = theme.marks.get_points().clone().primary(primary)?;
        theme.marks = theme.marks.clone().points(points_theme)?;
        let decoded_theme = theme.get_recipe()?.theme()?;
        assert_eq!(
            decoded_theme.marks.get_points().get_primary().get_shape(),
            shape
        );

        // 3. End-to-end scatter render (exercises CountBuffer == WriteBuffer exact byte count)
        //    + SVG / PDF / PNG / PGF / EPS + publication audit.
        let plot = Plot::scatter(x.clone(), y.clone()).point_shape(shape.clone());
        let out = plot.render()?;
        let svg_bytes = out.encode(Format::svg())?;
        let svg = std::str::from_utf8(&svg_bytes).expect("valid utf8 svg");
        if shape.is_open_stroke() {
            assert!(
                svg.contains("fill=\"none\"") && svg.contains("stroke-linecap=\"round\""),
                "open stroke {shape:?} SVG missing expected stroke attrs"
            );
            assert!(
                svg.contains("<path d=\"M"),
                "open stroke {shape:?} SVG missing center-indexed <path d=\"M...\">"
            );
        } else if matches!(shape, PointShape::HollowCircle) {
            assert!(
                svg.contains("<circle") && svg.contains("fill=\"none\""),
                "HollowCircle SVG missing hollow <circle>"
            );
        } else if shape.is_stroke_only() {
            assert!(
                svg.contains("<polygon")
                    && svg.contains("fill=\"none\"")
                    && svg.contains("stroke-linejoin=\"miter\""),
                "hollow polygon {shape:?} SVG missing hollow <polygon>"
            );
        }

        let pdf = out.encode(Format::pdf())?;
        assert!(pdf.starts_with(b"%PDF-"), "invalid PDF for {shape:?}");
        let png = out.encode(Format::png())?;
        assert!(
            png.starts_with(b"\x89PNG\r\n\x1a\n"),
            "invalid PNG for {shape:?}"
        );
        let pgf = out.encode(Format::pgf())?;
        assert!(!pgf.is_empty(), "empty PGF for {shape:?}");
        let eps = out.encode(Format::eps())?;
        assert!(eps.starts_with(b"%!PS-Adobe-"), "invalid EPS for {shape:?}");

        // Publication audit recognizes all stroke-only markers as real markers, never HOLLOW_STROKE_PATH.
        let report = out.publication_report(spec)?;
        assert_eq!(report.marker_count(), 3, "marker_count for {shape:?}");
        assert!(
            report.min_marker_pt().is_some_and(|pt| pt > 0.0),
            "min_marker_pt for {shape:?}"
        );
        assert!(
            !report
                .findings()
                .iter()
                .any(|f| f.check() == PublicationCheck::PathClassification),
            "unexpected PathClassification limitation for {shape:?}"
        );
    }

    // 4. Picking geometry: hollow markers miss their hollow interior center and hit their stroked rim;
    //    open stroke markers hit their center/arms and miss open quadrants. Also verify filled vs hollow
    //    outer extents match for equal optical weight and hollow interiors stay open at r = 3 px.
    for radius in [3.0_f64, 4.0, 6.0] {
        assert!(
            (marker_outer_radius(&PointShape::Circle, radius, 0.0).unwrap()
                - marker_outer_radius(&PointShape::HollowCircle, radius, 0.0).unwrap())
            .abs()
                < 1e-9
        );
        assert!(
            (marker_outer_radius(&PointShape::Square, radius, 0.0).unwrap()
                - marker_outer_radius(&PointShape::HollowSquare, radius, 0.0).unwrap())
            .abs()
                < 1e-9
        );
        assert!(
            (marker_outer_radius(&PointShape::Diamond, radius, 0.0).unwrap()
                - marker_outer_radius(&PointShape::HollowDiamond, radius, 0.0).unwrap())
            .abs()
                < 1e-9
        );
        assert!(
            (marker_outer_radius(&PointShape::TriangleUp, radius, 0.0).unwrap()
                - marker_outer_radius(&PointShape::HollowTriangleUp, radius, 0.0).unwrap())
            .abs()
                < 1e-9
        );
        let w = PointShape::builtin_stroke_width(radius);
        assert!(PointShape::hollow_square_half_side(radius) - 0.5 * w >= 1.0);
        assert!(PointShape::hollow_triangle_up_circumradius(radius) - w >= 1.0);
    }
    let center = [Point2D::new(50.0, 50.0)];
    for (shape, rim_pt) in [
        (PointShape::HollowCircle, (50.0, 50.0 - 3.25)),
        (PointShape::HollowSquare, (50.0, 50.0 - 2.85)),
        (PointShape::HollowDiamond, (50.0, 50.0 - 3.74)),
        (PointShape::HollowTriangleUp, (50.0, 50.0 - 3.90)),
    ] {
        let style = PointStyle::new((20, 80, 120), 4).with_shape(shape.clone());
        let scatter = CanonicalScatter::new(&center, &style, 100.0, None)?;
        let mut builder = PickSceneBuilder::new(None);
        builder.begin(100.0, 100.0)?;
        builder.draw_canonical_scatter_with_pick_owners(&scatter, &[7])?;
        builder.end()?;
        let pick = builder.finish()?;
        assert!(
            pick.hit_owners((50.0, 50.0), 0.0)?.is_empty(),
            "hollow {shape:?} must not hit hollow center"
        );
        assert_eq!(
            pick.hit_owners(rim_pt, 0.0)?,
            vec![7],
            "hollow {shape:?} must hit stroked rim at {rim_pt:?}"
        );
    }
    for (shape, arm_pt, miss_pt) in [
        (PointShape::Plus, (53.5, 50.0), (53.0, 53.0)),
        (PointShape::Cross, (52.5, 52.5), (53.5, 50.0)),
        (PointShape::Asterisk, (50.0, 53.5), (53.5, 50.0)),
    ] {
        let style = PointStyle::new((20, 80, 120), 4).with_shape(shape.clone());
        let scatter = CanonicalScatter::new(&center, &style, 100.0, None)?;
        let mut builder = PickSceneBuilder::new(None);
        builder.begin(100.0, 100.0)?;
        builder.draw_canonical_scatter_with_pick_owners(&scatter, &[9])?;
        builder.end()?;
        let pick = builder.finish()?;
        assert_eq!(
            pick.hit_owners((50.0, 50.0), 0.0)?,
            vec![9],
            "open {shape:?} must hit center"
        );
        assert_eq!(
            pick.hit_owners(arm_pt, 0.0)?,
            vec![9],
            "open {shape:?} must hit arm at {arm_pt:?}"
        );
        assert!(
            pick.hit_owners(miss_pt, 0.0)?.is_empty(),
            "open {shape:?} must miss open quadrant at {miss_pt:?}"
        );
    }
    Ok(())
}
