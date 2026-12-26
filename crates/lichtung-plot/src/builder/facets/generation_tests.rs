use super::*;
use crate::coordinates::TickGeneration;
use crate::decorations::legend::discrete::scoped::SUPPRESSED_GUIDES;
use crate::layout::fit::FitScope;
use crate::orchestrator::assignment::PlotAllocationInputs;
use crate::orchestrator::root::{Root, RootSource};

#[test]
fn equal_composed_endpoints_do_not_erase_range_provenance() -> crate::Result<()> {
    let plot = Plot::scatter(
        crate::NumericValues::new("x", [0., 10.]),
        crate::NumericValues::new("y", [0., 4.]),
    )
    .facet(FacetSpec::column(crate::CategoryValues::new(
        "panel", ["one"; 2],
    )?))
    .erase();
    crate::layout::plan_root(
        crate::layout::RootRequest::size(800., 600.),
        |stage| Root::prepare(RootSource::Plot(plot.description()), stage),
        |root, assigned, round| {
            let panel = &root.plots[0].scope;
            let measurement = root.assignment_factory().assign(assigned.assigned_size()?);
            let factory = root.plot_assignment_factory(&measurement, &panel.id)?;
            let entry = factory.assign(
                PlotAllocationInputs::for_test(
                    measurement.measurement_size,
                    crate::layout::PixelRect::new(20., 700., 20., 500.),
                    round,
                    &panel.address,
                ),
                round,
                None,
            )?;
            let scope = FitScope::new(&panel.address, 0);
            let context = factory.context(&entry, SUPPRESSED_GUIDES, &scope)?;
            let guides = ScopedGuideInputs::capture(&context)?;
            let mut retained = ComposedInputs::retain(&context, round, guides, None)?;
            assert_eq!(retained.x_axis_spec.1, RangeProvenance::Shared);
            assert!(retained.matches(&context, round, &retained.guides, None));
            // Change only the origin. A second configuration may differ in other keys too.
            retained.x_axis_spec.1 = RangeProvenance::Configured;
            assert!(!retained.matches(&context, round, &retained.guides, None));
            Ok(crate::layout::MeasuredLayout::new(
                measurement.measurement_size,
                (),
            ))
        },
        |_, _, (), _| Ok(()),
    )?;
    Ok(())
}

#[test]
fn categorical_trajectory_generation_refuses_before_fonts_in_standalone_and_canvas(
) -> crate::Result<()> {
    let trajectory = Plot::trajectory(
        crate::CategoryValues::new("condition", ["first", "second"])?,
        crate::NumericValues::new("value", [1., 2.]),
        crate::CategoryValues::new("group", ["a"; 2])?,
    )
    .x_tick_generation(TickGeneration::additive(1.)?);
    let canvas = crate::Canvas::grid(1, 1)?.panel(0, 0, &trajectory)?;
    let before = crate::font::canonical::planning_counts();
    for error in [
        trajectory.preflight().unwrap_err(),
        canvas.preflight().unwrap_err(),
    ] {
        assert!(matches!(error, crate::Error::Data(_)), "{error}");
        assert!(error.to_string().contains("x-axis categories"));
    }
    assert_eq!(crate::font::canonical::planning_counts(), before);
    Ok(())
}

fn training_panels(
    plot: &Plot,
) -> crate::Result<Vec<crate::orchestrator::registration::PlotRegistrationBuild<'_>>> {
    let (registry, _) = crate::plots::shared_x::prepare_plot(
        plot.description(),
        &crate::font::canonical::OperationContext::new(),
        &plot.description().resolve_theme()?,
    )?;
    Ok(registry.panels)
}

#[test]
fn facet_shrink_trains_on_selected_bar_samples_before_sharing() -> crate::Result<()> {
    use crate::orchestrator::registration::PreparedFamily;
    use crate::{plots::BarInput, stats::ErrorBar, CategoryValues, NumericValues};
    let bars = Plot::bar(
        CategoryValues::new("category", ["A"; 4])?,
        BarInput::samples(NumericValues::new("v", [0., -14., 2., 16.]))
            .error_bar(ErrorBar::hidden()),
    )
    .facet(FacetSpec::column(CategoryValues::new(
        "site",
        ["N", "S", "N", "S"],
    )?));
    assert_eq!(bars.get_facet_shrink(), None);
    let inspect = |plot: Plot| -> crate::Result<_> {
        Ok(training_panels(&plot)?
            .iter()
            .map(|panel| {
                let Some(PreparedFamily::Bars { marks, .. }) = &panel.family else {
                    panic!("bars")
                };
                assert_eq!(marks.value_range, (0., 1.));
                (
                    marks.training_range(),
                    panel.axes.as_ref().unwrap().ranges()[1],
                )
            })
            .collect::<Vec<_>>())
    };
    let outputs = inspect(bars.clone().facet_shrink(true).erase())?;
    assert_eq!(outputs, inspect(bars.clone().erase())?);
    assert_eq!(outputs[0].0, (0., 1.));
    let raw = bars.facet_shrink(false);
    let shared = inspect(raw.clone().erase())?;
    assert_eq!(shared[0].0, (0., 2.));
    assert_eq!(shared[1].0, (-14., 16.));
    assert_eq!(shared[0].1, shared[1].1);
    let (lo, hi) = shared[0].1;
    assert!(lo <= -14. && hi >= 16.);
    assert_eq!(
        inspect(raw.y_limits(0., 1.).erase())?[1],
        ((-14., 16.), (0., 1.))
    );
    Ok(())
}

#[test]
fn facet_shrink_keeps_measurements_off_the_histogram_count_axis() -> crate::Result<()> {
    use crate::{plots::HistogramInput, stats::HistogramBins, NumericValues};
    let plot = Plot::histogram(HistogramInput::samples(NumericValues::new(
        "count",
        [1000., 1001., 1002.],
    )))
    .bins(HistogramBins::Count(1))
    .facet_shrink(false)
    .erase();
    let panels = training_panels(&plot)?;
    let panel = &panels[0];
    let Some(crate::orchestrator::registration::PreparedFamily::Histogram(marks)) = &panel.family
    else {
        panic!("histogram")
    };
    assert_eq!(marks.source_ranges, [(1000., 1002.), (0., 3.)]);
    assert!(panel.axes.as_ref().unwrap().ranges()[1].1 < 1000.);
    Ok(())
}

#[test]
fn facet_shrink_pads_observed_qq_values_in_log_space() -> crate::Result<()> {
    let plot = Plot::qq(crate::NumericValues::new("theoretical", [1., 2., 3., 100.]))
        .y_scale(crate::coordinates::AxisScale::Log10)
        .facet_shrink(false)
        .erase();
    let panels = training_panels(&plot)?;
    let [(left, right), (low, high)] = panels[0].axes.as_ref().unwrap().ranges();
    assert!(left < 0. && right < 100.);
    assert!(0. < low && low <= 1. && high >= 100.);
    Ok(())
}
