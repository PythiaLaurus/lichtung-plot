use super::*;
use crate::coordinates::TickGeneration;
use crate::decorations::legend::discrete::scoped::SUPPRESSED_GUIDES;
use crate::decorations::plan::children::MeasurementPhase;
use crate::layout::fit::FitScope;
use crate::orchestrator::assignment::{
    GuideTrialAssignment, ParentInsets, PlotAllocationInputs, PlotMeasureDimensions,
};
use crate::orchestrator::root::{Root, RootSource};

fn with_composed<T>(
    source: &Plot,
    slot: usize,
    full: bool,
    edit: impl FnOnce(&mut Root<'_>),
    inspect: impl FnOnce(&PlotMeasureContext<'_, '_>, &FeedbackRound) -> T,
) -> T {
    let mut result = None;
    let mut inspect = Some(inspect);
    crate::layout::plan_root(
        crate::layout::RootRequest::size(800., 600.),
        |stage| {
            let mut root = Root::prepare(RootSource::Plot(source.description()), stage)?;
            edit(&mut root);
            Ok(root)
        },
        |root, assigned, round| {
            let registered = &root.plots[slot];
            let measurement = root.assignment_factory().assign(assigned.assigned_size()?);
            let factory = root.plot_assignment_factory(&measurement, &registered.scope.id)?;
            let panel = crate::layout::PixelRect::new(20.0, 700.0, 20.0, 500.0);
            let entry = factory.assign(
                PlotAllocationInputs {
                    dimensions: PlotMeasureDimensions {
                        canvas: measurement.measurement_size,
                        output_override: None,
                    },
                    cell: panel,
                    frame: panel,
                    body: panel,
                    axis_label_width: panel.width(),
                    content_height: false,
                    fill_content_height: false,
                    content_preference: None,
                    insets: ParentInsets::consumed(round, &registered.scope.address),
                    guide: GuideTrialAssignment {
                        edge: crate::guides::LegendPosition::Auto,
                        compact: false,
                        allocation: None,
                    },
                },
                round,
                (!full).then_some(MeasurementPhase::Probe),
            )?;
            let scope = if full {
                FitScope::new(&registered.scope.address, 0)
            } else {
                FitScope::root()
            };
            let context = factory.context(&entry, SUPPRESSED_GUIDES, &scope)?;
            result = Some(inspect.take().unwrap()(&context, round));
            Ok(crate::layout::MeasuredLayout::new(
                measurement.measurement_size,
                (),
            ))
        },
        |_, _, (), _| Ok(()),
    )
    .unwrap();
    result.unwrap()
}

fn retain_key(source: &Plot) -> ComposedInputs {
    with_composed(
        source,
        0,
        true,
        |_| {},
        |context, round| {
            ComposedInputs::retain(
                context,
                round,
                ScopedGuideInputs::capture(context).unwrap(),
                None,
            )
            .unwrap()
        },
    )
}

fn key_matches(source: &Plot, retained: &ComposedInputs) -> bool {
    with_composed(
        source,
        0,
        true,
        |_| {},
        |context, round| retained.matches(context, round, &retained.guides, None),
    )
}

#[test]
fn equal_composed_endpoints_do_not_erase_range_provenance() {
    let make = || {
        Plot::scatter(
            crate::NumericValues::new("x", [0.0, 10.0]),
            crate::NumericValues::new("y", [0.0, 4.0]),
        )
        .facet(FacetSpec::column(
            crate::CategoryValues::new("panel", ["one"; 2]).unwrap(),
        ))
    };
    let source = make().erase();
    let retained = retain_key(&source);
    assert_eq!(retained.x_axis_spec.1, RangeProvenance::Shared);
    assert!(key_matches(&source, &retained));
    let x = retained.x_axis_spec.0.unwrap();
    let y = retained.y_axis_spec.0.unwrap();
    let configured = make().x_limits(x.0, x.1).y_limits(y.0, y.1).erase();
    let configured_key = retain_key(&configured);
    assert_eq!(configured_key.x_axis_spec.0, retained.x_axis_spec.0);
    assert_eq!(configured_key.x_axis_spec.1, RangeProvenance::Configured);
    assert!(!key_matches(&configured, &retained));
    with_composed(
        &source,
        0,
        false,
        |_| {},
        |context, round| {
            let preflight = ComposedInputs::retain(
                context,
                round,
                ScopedGuideInputs::capture(context).unwrap(),
                Some(MeasurementPhase::Probe),
            )
            .unwrap();
            assert_eq!(preflight.x_axis_spec.1, RangeProvenance::Automatic);
            assert!(preflight.x_axis_spec.0.is_none());
            assert!(!retained.matches(
                context,
                round,
                &retained.guides,
                Some(MeasurementPhase::Probe),
            ));
        },
    );
}

#[test]
fn categorical_trajectory_generation_refuses_before_fonts_in_standalone_and_canvas() {
    let theme = crate::Theme::publication()
        .customize()
        .font_stack(
            crate::text::FontStack::new([crate::text::FontFamily::named(
                "Absent categorical interval font",
            )
            .unwrap()])
            .unwrap(),
        )
        .unwrap()
        .build()
        .unwrap();
    let trajectory = Plot::trajectory(
        crate::CategoryValues::new("condition", ["first", "second"]).unwrap(),
        crate::NumericValues::new("value", [1.0, 2.0]),
        crate::CategoryValues::new("group", ["a", "a"]).unwrap(),
    )
    .theme(theme);
    let discoveries = crate::font::canonical::FONT_DISCOVERY_CALLS.with(std::cell::Cell::get);
    let numeric = Plot::trajectory(
        crate::NumericValues::new("time", [0.0, 1.0]),
        crate::NumericValues::new("value", [1.0, 2.0]),
        crate::CategoryValues::new("group", ["a", "a"]).unwrap(),
    )
    .x_category_labels(crate::coordinates::CategoryLabelSelection::every(2).unwrap());
    assert!(matches!(numeric.preflight(), Err(crate::Error::Data(_))));
    for generation in [
        TickGeneration::additive(1.0).unwrap(),
        TickGeneration::target(4).unwrap(),
        TickGeneration::maximum(4).unwrap(),
    ] {
        let trajectory = trajectory.clone().x_tick_generation(generation);
        let error = trajectory.preflight().unwrap_err();
        assert!(matches!(error, crate::Error::Data(_)), "{error}");
        assert!(error
            .to_string()
            .contains("x-axis categories do not support numeric tick generation"));
        let error = crate::Canvas::grid(1, 1)
            .unwrap()
            .panel(0, 0, trajectory)
            .unwrap()
            .preflight()
            .unwrap_err();
        assert!(matches!(error, crate::Error::Data(_)), "{error}");
        assert!(error
            .to_string()
            .contains("x-axis categories do not support numeric tick generation"));
    }
    assert_eq!(
        crate::font::canonical::FONT_DISCOVERY_CALLS.with(std::cell::Cell::get),
        discoveries
    );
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
