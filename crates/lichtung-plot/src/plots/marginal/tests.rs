use super::*;

#[test]
fn central_axes_keep_actual_occurrence_context_and_later_fatal_over_an_earlier_fit() {
    use crate::orchestrator::assignment::{
        GuideTrialAssignment, ParentInsets, PlotAllocationInputs, PlotMeasureDimensions,
    };
    use std::sync::{Arc, Mutex};

    let actual = Arc::new(Mutex::new(Vec::new()));
    let x_calls = Arc::clone(&actual);
    let y_calls = Arc::clone(&actual);
    let source = Plot::marginal(
        crate::NumericValues::new("x", [1.0, 2.0, 3.0]),
        crate::NumericValues::new("y", [2.0, 4.0, 3.0]),
    )
    .x_limits(0.0, 4.0)
    .y_limits(0.0, 5.0)
    .x_tick_generation(crate::coordinates::TickGeneration::exact_count(
        1,
        crate::coordinates::TickSpace::Data,
    ))
    .x_tick_format(
        crate::NumericFormat::default().set_function(move |context| {
            if context.purpose() == crate::formatting::NumericPurpose::IntrinsicProbe {
                return context.format_builtin();
            }
            assert_eq!(context.role(), crate::formatting::NumericRole::XAxis);
            assert_eq!(context.domain().unwrap().data_limits(), Some((0.0, 4.0)));
            assert_eq!(context.values().len(), 1);
            x_calls.lock().unwrap().push("x");
            Ok(crate::formatting::NumericLabels::new(vec!["W".repeat(200)]))
        }),
    )
    .y_tick_format(
        crate::NumericFormat::default().set_function(move |context| {
            if context.purpose() == crate::formatting::NumericPurpose::IntrinsicProbe {
                return context.format_builtin();
            }
            assert_eq!(context.role(), crate::formatting::NumericRole::YAxis);
            assert_eq!(context.domain().unwrap().data_limits(), Some((0.0, 5.0)));
            y_calls.lock().unwrap().push("y");
            Err(Error::Data("Marginal later y-axis callback failure".into()))
        }),
    )
    .erase();
    let mut witnessed = false;
    crate::layout::plan_root(
        crate::layout::RootRequest::size(1000., 800.),
        |stage| {
            crate::orchestrator::root::Root::prepare(
                crate::orchestrator::root::RootSource::Plot(source.description()),
                stage,
            )
        },
        |root, assigned, round| {
            let size = assigned.assigned_size()?;
            if witnessed {
                return Ok(crate::layout::MeasuredLayout::new(size, ()));
            }
            let registered = &root.plots[0];
            let measurement = root.assignment_factory().assign(size);
            let factory = root.plot_assignment_factory(&measurement, &registered.scope.id)?;
            let panel = PixelRect::new(0.0, 800.0, 0.0, 600.0);
            let entry = factory.assign(
                PlotAllocationInputs {
                    dimensions: PlotMeasureDimensions {
                        canvas: size,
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
                None,
            )?;
            let scope = crate::layout::fit::FitScope::new(&registered.scope.address, 0);
            let local = registered.local_guide_slot()?;
            let context = factory.context(
                &entry,
                crate::decorations::legend::discrete::scoped::GuideConsumption {
                    use_kind: crate::decorations::legend::discrete::scoped::GuideUse::Local,
                    local_guide: local.as_ref(),
                    dependencies: &[],
                },
                &scope,
            )?;
            let error = crate::layout::interior::measure(&context, &context.request()).unwrap_err();
            let PlanError::Fatal(error) = error else {
                panic!("later y-axis failure must outrank x-axis fit: {error:?}")
            };
            assert!(
                error
                    .to_string()
                    .contains("Marginal later y-axis callback failure"),
                "{error}"
            );
            assert_eq!(*actual.lock().unwrap(), ["x", "y"]);
            witnessed = true;
            Ok(crate::layout::MeasuredLayout::new(size, ()))
        },
        |_, _, (), _| Ok(()),
    )
    .unwrap();
    assert!(witnessed);
}

#[test]
fn only_consumed_distributions_train_scott_support() -> crate::Result<()> {
    use layout::{MarginalRegion, PanelPath};
    let chart = Plot::marginal(
        crate::NumericValues::new("x", [2., 99., 2.]),
        crate::NumericValues::new("y", [1., f64::NAN, 3.]),
    );
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    assert!(chart.stat_result_in(&right)?.bandwidth().is_some());
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    assert!(chart
        .stat_result_in(&top)
        .unwrap_err()
        .to_string()
        .contains("x distribution"));
    crate::orchestrator::science::with_scope(
        chart.description(),
        &right,
        &crate::operation::OperationOptions::default(),
        |data, _| {
            let (groups, _) = build_groups(chart.description(), data, [false, true])?;
            let (lo, hi) = range_from_groups(&groups, 0, None)?;
            assert!(lo < 2. && 2. < hi && hi < 99.);
            Ok(())
        },
    )
}

#[test]
fn top_binds_paired_slots_and_only_its_declared_fields() -> crate::Result<()> {
    use crate::data::{DataRole, PanelData, PanelDraw, SourceRows};
    use crate::elements::{ElementQuery, LayerSlot};
    use crate::{plots::HistogramInput, spec::HistogramBins, NumericValues};
    let path = layout::PanelPath::root().marginal(layout::MarginalRegion::Top);
    let chart = Plot::marginal(
        NumericValues::new("t", [1., 44., 3., 4.]),
        NumericValues::new("v", [2., f64::NAN, 0., 1.]),
    )
    .source_rows(SourceRows::new([10, 11, 12, 13])?);
    let draw = PanelDraw::function(|s: &PanelData| {
        assert_eq!(s.slots(), &[0, 2, 3]);
        assert!(s.y().is_err());
        assert_eq!(
            s.numeric("w")?.iter().collect::<Vec<_>>(),
            [Some(3.), Some(1.), None]
        );
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(2)))
    });
    let invalid = draw
        .clone()
        .numeric("w", NumericValues::new("mass", [1.; 3]));
    assert!(TopPanel::bind(chart.description(), invalid).is_err());
    let draw = draw.numeric(
        "w",
        NumericValues::nullable("mass", [Some(3.), None, Some(1.), None]),
    );
    let top = TopPanel::bind(chart.description(), draw)?;
    let mut desc = chart.into_description();
    desc.payload_mut().marginal_top = Some(top);
    let chart: Plot = Plot::from_recipe_description(desc);
    let layer = chart.element_ref(ElementQuery::root().slot(LayerSlot::Primary).panel(path))?;
    let samples = chart.read_element(&layer)?.values(DataRole::Samples)?;
    assert_eq!(samples.source_rows().unwrap().as_slice(), &[10, 12, 13]);
    assert_eq!(samples.numeric()?.source_slot(1), Some(2));
    assert!(chart
        .get_recipe()
        .err()
        .unwrap()
        .to_string()
        .contains("marginal.top.draw"));
    Ok(())
}

#[test]
fn top_trains_a_real_statistical_axis_while_only_right_fits_kde() -> crate::Result<()> {
    use crate::orchestrator::{
        registration::PreparedFamily,
        root::{Root, RootSource},
    };
    use crate::{data::PanelDraw, plots::HistogramInput, spec::HistogramBins, NumericValues};
    let mut chart = Plot::marginal(
        NumericValues::new("constant", [2.; 4]),
        NumericValues::new("v", [2., 1., 5., 3.]),
    )
    .x_limits(0., 4.)
    .into_description();
    let draw = PanelDraw::function(|s| {
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(2)))
    });
    chart.payload_mut().marginal_top = Some(TopPanel::bind(&chart, draw)?);
    layout::plan_root(
        layout::RootRequest::size(800., 600.),
        |stage| Root::prepare(RootSource::Plot(&chart), stage),
        |root, assigned, _| {
            let [joint, top] = &root.plots[..] else {
                panic!("expected independent Top registration")
            };
            assert!(matches!(top.family, PreparedFamily::Histogram(_)));
            assert_eq!(
                top.scope.panel_path(),
                layout::PanelPath::root().marginal(layout::MarginalRegion::Top)
            );
            assert_eq!(joint.axes.ranges()[0], top.axes.ranges()[0]);
            assert!(top.axes.ranges()[1].1 >= 4.);
            Ok(layout::MeasuredLayout::new(assigned.assigned_size()?, ()))
        },
        |_, _, (), _| Ok(()),
    )?;
    Ok(())
}

#[test]
fn histogram_top_draws_and_picks_in_its_shared_window() -> crate::Result<()> {
    use crate::{
        data::{PanelDraw, SourceRows},
        plots::HistogramInput,
        spec::HistogramBins,
        NumericValues,
    };
    let mut chart = Plot::marginal(
        NumericValues::new("time", [0., 1., 2., 3., 4.]),
        NumericValues::new("v", [2., 1., f64::NAN, 5., 3.]),
    )
    .source_rows(SourceRows::new([10, 11, 12, 13, 14])?)
    .x_limits(0., 4.)
    .into_description();
    let draw = PanelDraw::function(|s| {
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(2)))
    });
    chart.payload_mut().marginal_top = Some(TopPanel::bind(&chart, draw)?);
    let plot: Plot = Plot::from_recipe_description(chart);
    let top = layout::PanelPath::root().marginal(layout::MarginalRegion::Top);
    let joint = layout::PanelPath::root().marginal(layout::MarginalRegion::Joint);
    let frame = plot.render_for_picking()?;
    for x in [0., 4.] {
        assert_eq!(
            frame.project_in(&top, (x, 1.))?.unwrap().0,
            frame.project_in(&joint, (x, 2.))?.unwrap().0
        );
    }
    let point = frame.project_in(&top, (1., 1.))?.unwrap();
    let hits = frame.hit_test(point)?;
    assert!(
        hits.iter().any(|h| h.panel() == &top
            && h.layer_slot() == Some(crate::elements::LayerSlot::Primary)
            && h.source_rows()
                .is_some_and(|ids| ids.as_slice() == [10, 11])),
        "{hits:?}"
    );
    let rendered = plot.render_with_results()?;
    let histogram = rendered
        .results()
        .iter()
        .find(|entry| entry.panel() == &top)
        .unwrap();
    let crate::stats::ScientificResult::Histogram(bins) = histogram.value() else {
        panic!("Top is not a histogram")
    };
    let members = bins.bins().get_members(crate::stats::BinField::Count)?;
    let upper = members[1].as_ref().unwrap().entries()[0].members().unwrap();
    assert_eq!(
        upper
            .iter()
            .map(crate::data::SourceMember::row_id)
            .collect::<Vec<_>>(),
        [Some(13), Some(14)]
    );
    assert_eq!(upper[0].address(), &crate::data::MemberAddress::Slot(3));
    let report = frame.output().layout_report()?;
    let area = |panel| report.rect(&layout::RectRef::plot_area(panel));
    let top_box = area(top)?;
    let joint_box = area(joint)?;
    assert_eq!(top_box.width(), joint_box.width());
    assert!(top_box.top() + top_box.height() < joint_box.top());
    Ok(())
}
