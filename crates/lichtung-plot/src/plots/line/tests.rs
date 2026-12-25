use super::*;

#[test]
fn trajectory_row_hue_identity_survives_parent_palette_order_and_condition_sort() {
    let source = Plot::trajectory(
        crate::NumericValues::new("condition", [2., 1.]),
        crate::NumericValues::new("value", [2., 1.]),
        crate::CategoryValues::new("path", ["A"; 2]).unwrap(),
    )
    .hue(crate::CategoryValues::new("cohort", ["second", "first"]).unwrap())
    .with_alpha(
        crate::alpha::AlphaTarget::Point,
        crate::alpha::AlphaEncoding::observations(
            crate::alpha::AlphaValues::new("confidence", [0.25, 0.75]).unwrap(),
        ),
    )
    .erase();
    let theme = crate::Theme::publication().resolve().unwrap();
    let text = crate::text::TextService::default();
    let selected = crate::orchestrator::with_prepared_plot_for_test(
        &source,
        &crate::text::TextRequestContext::new(&theme, &text),
        |registry| {
            let parent = crate::data::source::source_arc(
                crate::data::category::CategoryDomain::from_values(
                    source.description().hue_field().as_ref(),
                    vec!["first".into(), "second".into()],
                )?,
            )?;
            registry.panels[0].set_parent_colors(parent);
            Ok(())
        },
        |plot, inputs, _request, _, round| {
            let registered = &inputs.plots[0];
            let measurement = inputs.assignment_factory().assign(
                plot.sizing_request()
                    .assigned_size()
                    .unwrap_or(crate::layout::RootSize::new(1, 1)),
            );
            let factory = inputs
                .plot_assignment_factory(&measurement, &registered.scope.id)
                .unwrap();
            let entry = factory
                .assign(
                    crate::orchestrator::assignment::PlotAllocationInputs::for_test(
                        measurement.measurement_size,
                        crate::layout::PixelRect::new(20.0, 600.0, 20.0, 420.0),
                        round,
                        &registered.scope.address,
                    ),
                    round,
                    None,
                )
                .unwrap();
            let scope = crate::layout::fit::FitScope::root();
            crate::orchestrator::measure_probe(
                &factory,
                entry,
                crate::decorations::legend::discrete::scoped::GuideConsumption {
                    use_kind: crate::decorations::legend::discrete::scoped::GuideUse::Local,
                    ..crate::decorations::legend::discrete::scoped::SUPPRESSED_GUIDES
                },
                &scope,
            )
            .unwrap()
            .1
        },
    )
    .unwrap();
    let crate::layout::interior::MarkPayload::Line(payload) =
        &selected.marks.as_ref().unwrap().payload
    else {
        panic!("Trajectory payload")
    };
    let palette = theme.color_scales.get_qualitative().colors();
    let first = palette[0].as_rgb();
    let second = palette[1].as_rgb();
    let paint = |rgb: (u8, u8, u8), alpha| crate::Color::rgba(rgb.0, rgb.1, rgb.2, alpha).unwrap();
    assert_eq!(
        payload
            .marks
            .iter()
            .filter_map(|mark| match mark {
                LineMark::Points(_, style, _, _) => Some(style.color),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [paint(first, 0.75), paint(second, 0.25),]
    );
}

#[test]
fn adaptive_custom_segment_refines_curvature_and_splits_non_finite_gaps() {
    // A hole in the transform must cut the semicircle without flattening either arc.
    let arcs = subdivide_custom_segment((0., 1.), (1., 1.), &|t, r| {
        if t > 0.375 && t < 0.625 {
            return crate::render::backend::Point2D::new(f64::NAN, f64::NAN);
        }
        let theta = t * std::f64::consts::PI;
        crate::render::backend::Point2D::new(200. * r * theta.cos(), 200. * r * theta.sin())
    });
    assert_eq!(arcs.len(), 2);
    assert!((arcs[0].points.first().unwrap().x - 200.).abs() < 1e-10);
    assert!((arcs[1].points.last().unwrap().x + 200.).abs() < 1e-10);
    let edge = 200. * (0.375 * std::f64::consts::PI).cos();
    assert!((arcs[0].points.last().unwrap().x - edge).abs() < 1e-10);
    assert!((arcs[1].points.first().unwrap().x + edge).abs() < 1e-10);
    for pair in arcs.iter().flat_map(|arc| arc.points.windows(2)) {
        let mid_x = 0.5 * (pair[0].x + pair[1].x);
        let mid_y = 0.5 * (pair[0].y + pair[1].y);
        assert!((200. - mid_x.hypot(mid_y)).abs() <= 0.25);
    }
}
