use super::*;
use crate::{
    data::{PanelData, SourceRows},
    layout::{MarginalRegion, PanelPath},
    NumericValues as N,
};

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
fn histogram_picks_paired_ids_even_when_x_cannot_fit_a_kde() -> crate::Result<()> {
    use crate::{plots::HistogramInput, stats::HistogramBins};
    let plot = Plot::marginal(
        N::new("x", [2., 99., 2., 2.]),
        N::new("y", [1., f64::NAN, 3., 5.]),
    )
    .source_rows(SourceRows::new([10, 11, 12, 13])?)
    .top(|s: &PanelData| {
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(1)))
    })?;
    let frame = plot.render_for_picking()?;
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let point = frame.project_in(&top, (2., 2.5))?.unwrap();
    assert!(frame.hit_test(point)?.iter().any(|hit| hit.panel() == &top
        && hit
            .source_rows()
            .is_some_and(|ids| ids.as_slice() == [10, 12, 13])));
    Ok(())
}

#[test]
fn both_strip_windows_reach_the_same_canvas_peer_with_its_own_direction() -> crate::Result<()> {
    use crate::{coordinates::AxisRef, layout::RectRef, Canvas};
    let x = N::new("x", [0., 1., 3., 4.]);
    let plot = Plot::marginal(x.clone(), x)
        .top(|s: &PanelData| Ok(Plot::scatter(s.value()?, s.value()?).x_limits(-5., 12.)))?
        .right(|s: &PanelData| {
            Ok(
                Plot::line_path(s.value()?, N::new("p", [0.25, 0.5, 0.75, 1.]))
                    .x_limits(-2., 6.)
                    .y_limits(0., 1.),
            )
        })?
        .x_reversed(true);
    let peer = Plot::scatter(N::new("x", [-50., 80.]), N::new("y", [0., 4.]));
    let left = PanelPath::root().panel(0, 0);
    let right = PanelPath::root().panel(0, 1);
    let frame = Canvas::grid(1, 2)?
        .size(2000, 1000)
        .panel(0, 0, plot)?
        .panel(0, 1, peer)?
        .range_group(AxisRef::Y, [left.clone(), right.clone()])?
        .range_group(AxisRef::X, [left.clone(), right.clone()])?
        .render_for_picking()?;
    let strip = left.clone().marginal(MarginalRegion::Right);
    let point = frame.project_in(&strip, (0.75, 3.))?.unwrap();
    assert!(frame
        .hit_test(point)?
        .iter()
        .any(|hit| hit.panel() == &strip));
    for path in [
        strip,
        left.clone().marginal(MarginalRegion::Joint),
        right.clone(),
    ] {
        let rect = frame
            .output()
            .layout_report()?
            .rect(&RectRef::plot_area(&path))?;
        let y = frame.project_in(&path, (0.75, 3.))?.unwrap().1;
        assert!((y - rect.top() - 3. / 8. * rect.height()).abs() < 0.001);
    }
    for (path, endpoints) in [
        (left.clone().marginal(MarginalRegion::Top), [12., -5.]),
        (left.marginal(MarginalRegion::Joint), [12., -5.]),
        (right, [-5., 12.]),
    ] {
        let rect = frame
            .output()
            .layout_report()?
            .rect(&RectRef::plot_area(&path))?;
        for (x, edge) in endpoints
            .into_iter()
            .zip([rect.left(), rect.left() + rect.width()])
        {
            let projected = frame.project_in(&path, (x, 2.))?.unwrap().0;
            assert!((projected - edge).abs() < 0.001, "{path:?}: {x}");
        }
    }
    Ok(())
}

#[test]
fn axisless_regions_project_measurements_supplied_by_a_canvas_peer() -> crate::Result<()> {
    use crate::{coordinates::AxisRef, layout::RectRef, Canvas};
    let plot = Plot::marginal(N::new("x", [-9., -6., -3.]), N::new("y", [1., 4., 2.]))
        .joint(Plot::drawing())?
        .top(Plot::drawing().y_limits(0., 1.))?
        .right(Plot::drawing().y_limits(0., 1.))?
        .x_reversed(true);
    let left = PanelPath::root().panel(0, 0);
    let other = PanelPath::root().panel(0, 1);
    let peer = Plot::scatter(N::new("x", [5001., 5004.]), N::new("y", [52., 56.]));
    let frame = Canvas::grid(1, 2)?
        .size(2000, 1000)
        .panel(0, 0, plot)?
        .panel(0, 1, peer)?
        .range_group(AxisRef::X, [left.clone(), other.clone()])?
        .range_group(AxisRef::Y, [left.clone(), other])?
        .render_for_picking()?;
    let joint = left.clone().marginal(MarginalRegion::Joint);
    let top = left.clone().marginal(MarginalRegion::Top);
    let right = left.marginal(MarginalRegion::Right);
    let rect = frame
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area(&joint))?;
    let project = |x, y| -> crate::Result<_> {
        let a = frame.project_in(&joint, (x, y))?.unwrap();
        assert_eq!(
            a.0.to_bits(),
            frame.project_in(&top, (x, 0.5))?.unwrap().0.to_bits()
        );
        assert_eq!(
            a.1.to_bits(),
            frame.project_in(&right, (0.5, y))?.unwrap().1.to_bits()
        );
        Ok(a)
    };
    let a = project(5001., 52.)?;
    let b = project(5004., 56.)?;
    assert!(a.0 - b.0 > rect.width() / 2. && a.1 - b.1 > rect.height() / 2.);
    Ok(())
}

#[test]
fn changing_group_reports_the_factory_error_at_the_edit() -> crate::Result<()> {
    let x = N::new("x", [1., 2., 3.]);
    let plot = Plot::marginal(x.clone(), x).top(|s: &PanelData| {
        if s.category(crate::data::DataRole::Group).is_ok() {
            return Err(Error::Data("unexpected grouping".into()));
        }
        Ok(Plot::scatter(s.value()?, s.value()?))
    })?;
    let group = crate::CategoryValues::new("site", ["A", "B", "B"])?;
    let error = plot.group(group).err().unwrap();
    assert!(error.to_string().contains("unexpected grouping"));
    Ok(())
}

#[test]
fn rebinding_preserves_overlay_ids_and_respects_layer_removal() -> crate::Result<()> {
    use crate::elements::{ElementQuery, LayerSlot, Overlay, ViewTarget};
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let reference = Plot::scatter(N::new("x", [1., 3.]), N::new("y", [3., 3.]))
        .source_rows(SourceRows::new([90, 91])?);
    let x = N::new("x", [0., 1., 2., 4.]);
    let plot = Plot::marginal(x.clone(), x)
        .top(|s: &PanelData| Ok(Plot::scatter(s.value()?, s.value()?)))?
        .overlay_with(reference, Overlay::target(ViewTarget::panel(top.clone())))?
        .source_rows(SourceRows::new([10, 11, 12, 13])?)?;
    let frame = plot.render_for_picking()?;
    let point = frame.project_in(&top, (3., 3.))?.unwrap();
    assert!(frame.hit_test(point)?.iter().any(|hit| hit.panel() == &top
        && hit.layer_slot() == Some(LayerSlot::Added(0))
        && hit.source_rows().is_some_and(|ids| ids.as_slice() == [91])));
    let added = || {
        ElementQuery::root()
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

#[test]
fn right_bin_has_physical_count_x_and_joint_y_after_rebinding_both_strips() -> crate::Result<()> {
    use crate::{data::PanelDraw, plots::HistogramInput, stats::HistogramBins};
    use std::sync::{Arc, Mutex};
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let draw = PanelDraw::function(move |s: &PanelData| {
        let value = s.value()?.get(0).flatten().unwrap();
        log.lock()
            .unwrap()
            .push((s.source_rows().unwrap().as_slice()[0], value));
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(1)))
    });
    let mounted = Plot::marginal(
        N::new("x", [10., f64::NAN, 12., 14.]),
        N::new("y", [2., 99., 2., 2.]),
    )
    .source_rows(SourceRows::new([1, 2, 3, 4])?)
    .right(draw.clone())?
    .top(draw.clone())?
    .right(draw)?;
    let frame = mounted
        .source_rows(SourceRows::new([5, 6, 7, 8])?)?
        .y_limits(0., 6.)
        .y_reversed(true)
        .render_for_picking()?;
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let joint = PanelPath::root().marginal(MarginalRegion::Joint);
    let q = frame.project_in(&right, (2.5, 2.))?.unwrap();
    let joint_y = frame.project_in(&joint, (12., 2.))?.unwrap().1;
    assert_eq!(q.1.to_bits(), joint_y.to_bits());
    assert!(q.1 < frame.project_in(&right, (2.5, 3.))?.unwrap().1);
    assert!(frame.hit_test(q)?.iter().any(|hit| hit.panel() == &right
        && hit
            .source_rows()
            .is_some_and(|ids| ids.as_slice() == [5, 7, 8])));
    let mut calls = seen.lock().unwrap();
    calls.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(*calls, [(1, 2.), (1, 10.), (5, 2.), (5, 10.)]);
    Ok(())
}

#[test]
fn qq_observations_hit_on_the_shared_measurement_axes() -> crate::Result<()> {
    let qq = |s: &PanelData| Ok(Plot::qq(s.value()?));
    let frame = Plot::marginal(
        N::new("x", [12., 11., 13.]),
        N::new("y", [101., 103., 102.]),
    )
    .source_rows(SourceRows::new([7, 8, 9])?)
    .top(qq)?
    .right(qq)?
    .x_limits(10., 14.)
    .y_limits(100., 104.)
    .size(1200, 900)
    .render_for_picking()?;
    // The median's theoretical normal quantile is zero on both strips.
    for (region, position, id) in [
        (MarginalRegion::Top, (12., 0.), 7),
        (MarginalRegion::Right, (0., 102.), 9),
    ] {
        let path = PanelPath::root().marginal(region);
        let point = frame.project_in(&path, position)?.unwrap();
        assert!(frame.hit_test(point)?.iter().any(|hit| hit.panel() == &path
            && hit
                .source_rows()
                .is_some_and(|rows| rows.as_slice() == [id])));
    }
    Ok(())
}

#[test]
fn primary_row_edits_follow_the_strip_into_its_snapshot() -> crate::Result<()> {
    use crate::elements::{ElementEdit, ElementQuery, LayerSlot};
    let points = Plot::scatter(N::new("v", [2., 3., 4.]), N::new("s", [55., 60., 72.]))
        .source_rows(SourceRows::new([usize::MAX, 21, 22])?);
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let plot =
        Plot::marginal(N::new("x", [1., 2., 3.]), N::new("v", [1., 2., 4.])).right(&points)?;
    let layer = plot.element_ref(
        ElementQuery::root()
            .panel(right.clone())
            .slot(LayerSlot::Primary),
    )?;
    let plot = plot.edit_elements(
        [layer.row_id(usize::MAX), layer.row_slot(1)],
        [ElementEdit::visible(false)],
    )?;
    let snapshot = plot.get_panel(&right)?;
    for (frame, panel) in [
        (plot.render_for_picking()?, right),
        (snapshot.render_for_picking()?, PanelPath::root()),
    ] {
        for (position, visible) in [((55., 2.), false), ((60., 3.), false), ((72., 4.), true)] {
            let point = frame.project_in(&panel, position)?.unwrap();
            let hit = frame
                .hit_test(point)?
                .iter()
                .any(|h| h.panel() == &panel && h.source_rows().is_some());
            assert_eq!(hit, visible, "{panel:?} at {position:?}");
        }
    }
    Ok(())
}

#[test]
fn replacing_joint_preserves_paired_kde_members_without_native_points() -> crate::Result<()> {
    let plot = Plot::marginal(
        N::new("x", [1., 2., 3., 4.]),
        N::new("y", [1., f64::NAN, 5., 6.]),
    )
    .source_rows(SourceRows::new([11, 12, 13, 14])?)
    .joint(|s: &PanelData| Ok(Plot::line_path(s.x()?, s.y()?)))?;
    let top = plot.stat_result_in(&PanelPath::root().marginal(MarginalRegion::Top))?;
    assert_eq!(
        top.denominator(),
        Some(&crate::stats::DistributionMass::Count(3usize.into()))
    );
    let members = top.members(0)?.unwrap();
    let ids = members.entries()[0]
        .members()
        .unwrap()
        .iter()
        .filter_map(|m| m.row_id())
        .collect::<Vec<_>>();
    assert_eq!(ids, [11, 13, 14]);
    Ok(())
}

#[test]
fn independent_regions_do_not_train_either_axis_on_replaced_parent_points() -> crate::Result<()> {
    let x = N::new("x", [1., 4.]);
    let y = N::new("y", [11., 14.]);
    let frame = Plot::marginal(N::new("x", [1e9; 2]), N::new("y", [-1e9; 2]))
        .top(Plot::scatter(x.clone(), y.clone()))?
        .joint(Plot::scatter(x.clone(), y.clone()).x_reversed(true))?
        .right(Plot::scatter(y, x))?
        .render_for_picking()?;
    let joint = PanelPath::root().marginal(MarginalRegion::Joint);
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let a = frame.project_in(&joint, (1., 11.))?.unwrap();
    let b = frame.project_in(&joint, (4., 14.))?.unwrap();
    let rect = frame
        .output()
        .layout_report()?
        .rect(&layout::RectRef::plot_area(&joint))?;
    assert!(a.0 - b.0 > rect.width() / 2. && a.1 - b.1 > rect.height() / 2.);
    assert_eq!(
        a.0.to_bits(),
        frame.project_in(&top, (1., 11.))?.unwrap().0.to_bits()
    );
    assert_eq!(
        a.1.to_bits(),
        frame.project_in(&right, (1., 11.))?.unwrap().1.to_bits()
    );
    Ok(())
}
