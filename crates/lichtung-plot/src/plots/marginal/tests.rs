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
    let error = chart.clone().top(invalid).err().unwrap();
    assert_eq!(error.diagnostic().unwrap().context().panel(), Some(&path));
    let draw = draw.numeric(
        "w",
        NumericValues::nullable("mass", [Some(3.), None, Some(1.), None]),
    );
    let chart = chart.top(draw)?;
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
    use crate::{data::PanelData, plots::HistogramInput, spec::HistogramBins, NumericValues};
    let chart = Plot::marginal(
        NumericValues::new("constant", [2.; 4]),
        NumericValues::new("v", [2., 1., 5., 3.]),
    )
    .top(|s: &PanelData| {
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(2)))
    })?;
    let right = layout::PanelPath::root().marginal(layout::MarginalRegion::Right);
    let top = layout::PanelPath::root().marginal(layout::MarginalRegion::Top);
    assert!(chart.stat_result_in(&right)?.bandwidth().is_some());
    assert!(chart.stat_result_in(&top).is_err());
    let child = chart
        .get_panel(&top)?
        .try_into_family::<crate::kind::Histogram>()?;
    assert_eq!(
        child
            .stat_result()?
            .bins()
            .get_members(crate::stats::BinField::Count)?
            .len(),
        2
    );
    let canvas = crate::Canvas::grid(1, 1)?
        .size(800, 600)
        .panel(0, 0, chart)?;
    let frame = canvas.render_for_picking()?;
    let path = layout::PanelPath::root().panel(0, 0);
    let joint = path.clone().marginal(layout::MarginalRegion::Joint);
    let top = path.marginal(layout::MarginalRegion::Top);
    let point = frame.project_in(&top, (2., 3.))?.unwrap();
    assert_eq!(
        point.0.to_bits(),
        frame.project_in(&joint, (2., 2.))?.unwrap().0.to_bits()
    );
    assert!(frame.hit_test(point)?.iter().any(|hit| hit.panel() == &top));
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
    let chart = Plot::marginal(
        NumericValues::new("time", [0., 1., 2., 3., 4.]),
        NumericValues::new("v", [2., 1., f64::NAN, 5., 3.]),
    )
    .source_rows(SourceRows::new([10, 11, 12, 13, 14])?)
    .x_limits(0., 4.);
    let draw = PanelDraw::function(|s| {
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(2)))
    });
    let plot = chart.top(draw)?;
    let top = layout::PanelPath::root().marginal(layout::MarginalRegion::Top);
    let joint = layout::PanelPath::root().marginal(layout::MarginalRegion::Joint);
    let frame = plot.render_for_picking()?;
    for x in [0., 4.] {
        assert_eq!(
            frame.project_in(&top, (x, 1.))?.unwrap().0.to_bits(),
            frame.project_in(&joint, (x, 2.))?.unwrap().0.to_bits()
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
    let right = layout::PanelPath::root().marginal(layout::MarginalRegion::Right);
    assert_eq!(rendered.results().len(), 2);
    assert!(rendered
        .results()
        .iter()
        .any(|entry| entry.panel() == &right
            && matches!(entry.value(), crate::stats::ScientificResult::Density(_))));
    let histogram = rendered
        .results()
        .iter()
        .find(|entry| entry.panel() == &top)
        .unwrap();
    let crate::stats::ScientificResult::Histogram(bins) = histogram.value() else {
        panic!("Top is not a histogram")
    };
    let crate::data::DataPayload::Integer(counts) =
        bins.bins().values(crate::stats::BinField::Count)?
    else {
        panic!("exact histogram counts")
    };
    let two = crate::data::ExactInteger::from(2usize);
    assert_eq!(counts.iter().collect::<Vec<_>>(), [Some(&two), Some(&two)]);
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
    assert_eq!(top_box.width().to_bits(), joint_box.width().to_bits());
    assert!(top_box.top() + top_box.height() < joint_box.top());
    Ok(())
}

#[test]
fn top_rebinds_now_and_never_during_publication() -> crate::Result<()> {
    use crate::{
        data::{DataRole, PanelData, SourceRows},
        kind, CategoryValues, NumericValues,
    };
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let observed = calls.clone();
    let base = Plot::marginal(
        NumericValues::new("x", [1., 2., 3., 4.]),
        NumericValues::new("y", [4., 3., 2., 1.]),
    );
    let draw = crate::data::PanelDraw::function(move |s: &PanelData| {
        let first = s.source_rows().and_then(|r| r.get(0));
        let name = |role| s.category(role).ok().map(|c| c.name().to_owned());
        observed
            .lock()
            .unwrap()
            .push((first, name(DataRole::Hue), name(DataRole::Group)));
        if first == Some(99) {
            return Err(Error::Data("bad replacement".into()));
        }
        Ok(Plot::scatter(s.value()?, s.value()?))
    });
    let plot = base.top(draw.clone())?.top(draw.clone())?;
    let invalid = draw.numeric("w", NumericValues::new("mass", [1., 2.]));
    assert!(plot.clone().top(invalid).is_err());
    assert!(plot.clone().source_rows(SourceRows::new([1, 2])?).is_err());
    let ids = SourceRows::new([70, 71, 72, 73])?;
    let plot = plot
        .source_rows(ids.clone())?
        .source_rows(ids)?
        .hue(CategoryValues::new("arm", ["A"; 4])?)?
        .group(CategoryValues::new("site", ["B"; 4])?)?;
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        &[
            (None, None, None),
            (Some(70), None, None),
            (Some(70), Some("arm".into()), None),
            (Some(70), Some("arm".into()), Some("site".into())),
        ]
    );
    let erased = plot.erase();
    assert!(erased.clone().try_into_family::<kind::Marginal>().is_err());
    let plot = erased
        .try_into_family::<kind::MappedMarginal>()?
        .x_limits(0., 5.);
    let err = plot
        .clone()
        .source_rows(SourceRows::new([99, 1, 2, 3])?)
        .err()
        .unwrap();
    assert!(err.to_string().contains("bad replacement"));
    assert_eq!(calls.lock().unwrap().len(), 5);
    plot.preflight()?;
    let old = plot.title("Paired observations").render_for_picking()?;
    let frozen = old.output();
    assert!(!frozen.encode(crate::output::Format::svg())?.is_empty());
    assert!(!frozen.encode(crate::output::Format::png())?.is_empty());
    let top = layout::PanelPath::root().marginal(layout::MarginalRegion::Top);
    let point = old.project_in(&top, (1., 1.))?.unwrap();
    assert!(old.hit_test(point)?.iter().any(|hit| hit.panel() == &top
        && hit
            .source_rows()
            .is_some_and(|rows| rows.as_slice() == [70])));
    assert_eq!(calls.lock().unwrap().len(), 5);
    Ok(())
}

#[test]
fn top_axis_edits_follow_the_child_and_share_only_measurement_x() -> crate::Result<()> {
    use crate::{
        coordinates::{AxisOptions, AxisRef},
        data::{PanelData, SourceRows},
        elements::{ElementQuery, LayerSlot, ViewTarget},
        plots::HistogramInput,
        stats::HistogramBins,
        NumericValues, Theme,
    };
    let top = layout::PanelPath::root().marginal(layout::MarginalRegion::Top);
    let joint = layout::PanelPath::root().marginal(layout::MarginalRegion::Joint);
    let target = ViewTarget::panel(top.clone());
    let plot = Plot::marginal(
        NumericValues::new("x", [0., 1., 3., 4.]),
        NumericValues::new("y", [10., 20., 20., 40.]),
    )
    .top(|s: &PanelData| {
        Ok(Plot::histogram(HistogramInput::samples(s.value()?))
            .bins(HistogramBins::Count(2))
            .title("Observations"))
    })?
    .theme_in(target.clone(), Theme::publication())?
    .axis_in(
        target.clone(),
        AxisRef::X,
        AxisOptions::new().limits(-2., 6.)?,
    )?
    .axis_in(target, AxisRef::Y, AxisOptions::new().limits(0., 8.)?)?;
    let reference = plot.element_ref(
        ElementQuery::root()
            .panel(top.clone())
            .slot(LayerSlot::Primary),
    )?;
    let plot = plot.source_rows(SourceRows::new([5, 6, 7, 8])?)?;
    assert!(plot.read_element(&reference).is_err());
    assert!(plot.get_theme_in(&top)?.is_some());
    let frame = plot.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let area = report.rect(&layout::RectRef::plot_area(&top))?;
    let point = frame.project_in(&top, (0., 2.))?.unwrap();
    assert!((point.0 - (area.left() + area.width() / 4.)).abs() < 1. / 1024.);
    assert!((point.1 - (area.top() + area.height() * 0.75)).abs() < 1. / 1024.);
    assert_eq!(
        point.0.to_bits(),
        frame.project_in(&joint, (0., 20.))?.unwrap().0.to_bits()
    );
    let err = plot.x_limits(0., 4.).preflight().unwrap_err();
    assert!(err.to_string().contains("marginal.top"), "{err}");
    Ok(())
}

#[test]
fn top_overlay_retains_its_own_rows_and_layer_after_rebinding() -> crate::Result<()> {
    use crate::{
        data::{PanelData, SourceRows},
        elements::{LayerSlot, Overlay, ViewTarget},
        plots::HistogramInput,
        stats::HistogramBins,
        NumericValues,
    };
    let top = layout::PanelPath::root().marginal(layout::MarginalRegion::Top);
    let reference = Plot::scatter(
        NumericValues::new("time", [1., 3.]),
        NumericValues::new("count", [3., 3.]),
    )
    .source_rows(SourceRows::new([90, 91])?);
    let plot = Plot::marginal(
        NumericValues::new("x", [0., 1., 3., 4.]),
        NumericValues::new("y", [10., 20., 20., 40.]),
    )
    .top(|s: &PanelData| {
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(2)))
    })?
    .overlay_with(reference, Overlay::target(ViewTarget::panel(top.clone())))?
    .source_rows(SourceRows::new([10, 11, 12, 13])?)?;
    let frame = plot.render_for_picking()?;
    let point = frame.project_in(&top, (3., 3.))?.unwrap();
    let hits = frame.hit_test(point)?;
    assert!(
        hits.iter().any(|hit| hit.panel() == &top
            && hit.layer_slot() == Some(LayerSlot::Added(0))
            && hit.source_rows().is_some_and(|ids| ids.as_slice() == [91])),
        "{hits:?}"
    );
    let added = || {
        crate::elements::ElementQuery::root()
            .panel(top.clone())
            .slot(LayerSlot::Added(0))
    };
    let layer = plot.element_ref(added())?;
    let removed = plot
        .remove_elements([layer])?
        .source_rows(SourceRows::new([40, 41, 42, 43])?)?;
    assert!(removed.element_ref(added()).is_err());
    Ok(())
}
