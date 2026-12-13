use super::*;

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one real builder and measurement operation checks local identity, sorted source alpha and the independent parent palette"
)]
fn trajectory_row_hue_identity_survives_parent_palette_order_and_condition_sort() {
    let source = Plot::trajectory(
        crate::NumericValues::new("condition", [3.0, 1.0, 2.0, 0.0]),
        crate::NumericValues::new("value", [3.0, 1.0, 2.0, 0.0]),
        crate::CategoryValues::new("path", ["A"; 4]).unwrap(),
    )
    .hue(crate::CategoryValues::new("cohort", ["second", "first", "first", "second"]).unwrap())
    .with_alpha(
        crate::alpha::AlphaTarget::Point,
        crate::alpha::AlphaEncoding::observations(
            crate::alpha::AlphaValues::new(
                "confidence",
                [11.0 / 255.0, 23.0 / 255.0, 37.0 / 255.0, 41.0 / 255.0],
            )
            .unwrap(),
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
            let crate::orchestrator::registration::PreparedFamily::Line {
                marks: prepared, ..
            } = &registered.family
            else {
                panic!("prepared Trajectory")
            };
            assert_eq!(
                registered
                    .categorical
                    .as_ref()
                    .unwrap()
                    .local_values()
                    .collect::<Vec<_>>(),
                ["second", "first"]
            );
            let points = &prepared.groups[0].points;
            assert_eq!(
                points
                    .iter()
                    .map(|point| point.alpha.slot)
                    .collect::<Vec<_>>(),
                [3, 1, 2, 0]
            );
            assert_eq!(
                points
                    .iter()
                    .map(|point| point.hue_key.as_ref().unwrap().as_ref())
                    .collect::<Vec<_>>(),
                ["second", "first", "first", "second"].map(|value| {
                    crate::data::category::CategoryRef {
                        field: "cohort",
                        value,
                    }
                })
            );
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
        [
            paint(second, 41.0 / 255.0),
            paint(first, 23.0 / 255.0),
            paint(first, 37.0 / 255.0),
            paint(second, 11.0 / 255.0)
        ]
    );
}

#[test]
fn adaptive_custom_segment_refines_curvature_and_splits_non_finite_gaps() {
    // Semi-circle of radius 200 px requires well over 16 segments to keep chord error <= 0.25 px.
    let arc = subdivide_custom_segment((0.0, 1.0), (std::f64::consts::PI, 1.0), &|theta, r| {
        crate::render::backend::Point2D::new(200.0 * r * theta.cos(), 200.0 * r * theta.sin())
    });
    assert_eq!(arc.len(), 1);
    assert!(
        arc[0].points.len() > 25,
        "expected adaptive subdivision to exceed legacy 16 steps on r=200px semicircle, got {}",
        arc[0].points.len()
    );
    for pair in arc[0].points.windows(2) {
        let mid_x = 0.5 * (pair[0].x + pair[1].x);
        let mid_y = 0.5 * (pair[0].y + pair[1].y);
        let sagitta = (200.0 - mid_x.hypot(mid_y)).abs();
        assert!(
            sagitta <= 0.3,
            "chord deviation {sagitta} exceeded tolerance"
        );
    }

    // Singularity gap in the middle must split into two separate finite runs instead of bridging.
    let split = subdivide_custom_segment((0.0, 0.0), (1.0, 0.0), &|t, _| {
        if (0.4..=0.6).contains(&t) {
            crate::render::backend::Point2D::new(f64::NAN, f64::NAN)
        } else {
            crate::render::backend::Point2D::new(t * 100.0, 0.0)
        }
    });
    assert_eq!(split.len(), 2, "expected gap to split into two finite runs");
    assert!(split[0].points.last().unwrap().x < 40.1);
    assert!(split[1].points.first().unwrap().x > 59.9);
}
