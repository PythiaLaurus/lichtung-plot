use lichtung_plot::{
    coordinates::{Axis, AxisInterval, AxisOptions, AxisRef, AxisTick, MajorTicks, TickGeneration},
    layout::{GridCellState, LayoutNode, LayoutReport, LayoutRole, PanelPath},
    output::Format,
    Canvas, Result, Text, TextTarget,
};

fn rulers(report: &LayoutReport) -> &[LayoutNode] {
    report
        .nodes()
        .iter()
        .flat_map(LayoutNode::children)
        .find(|n| n.role() == LayoutRole::Grid)
        .unwrap()
        .children()
}

#[test]
fn independent_spines_project_raw_values_and_place_text_outward() -> Result<()> {
    let range = (0., 10.);
    for (axis, reversed) in [
        (Axis::bottom(range)?, false),
        (Axis::top(range)?, true),
        (Axis::left(range)?, false),
        (Axis::right(range)?, true),
    ] {
        let horizontal = axis.side().is_horizontal();
        let axis = axis
            .major(MajorTicks::exact([
                AxisTick::new(0., "zero"),
                AxisTick::new(2., "two"),
                AxisTick::new(10., "ten"),
            ]))
            .options(AxisOptions::new().reversed(reversed).label("Time"));
        assert_eq!(axis.get_options().window, Some(range));
        let out = Canvas::grid(1, 1)?.panel(0, 0, &axis)?.render()?;
        let report = out.layout_report()?;
        let panel = &rulers(report)[0];
        assert_eq!(panel.role(), LayoutRole::AxisPanel);
        let spine = panel.children()[0].allocated();
        let (start, span, normal, coordinate) = if horizontal {
            (spine.left(), spine.width(), spine.top(), AxisRef::X)
        } else {
            (spine.top(), spine.height(), spine.left(), AxisRef::Y)
        };
        let svg = out.encode(Format::svg().preserve_text(true))?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        let dimension = usize::from(!horizontal);
        let ticks: Vec<_> = doc
            .descendants()
            .filter_map(|n| {
                let mut points = n
                    .attribute("points")?
                    .split_whitespace()
                    .map(|p| p.split(',').nth(dimension)?.parse::<f64>().ok());
                let start = points.next()??;
                (start.to_bits() == points.next()??.to_bits()).then_some(start)
            })
            .collect();
        assert_eq!(ticks.len(), 3);
        for (pixel, fraction) in ticks.iter().zip([0., 0.2, 1.]) {
            let f = if horizontal == reversed {
                1. - fraction
            } else {
                fraction
            };
            assert!((pixel - (start + f * span)).abs() <= 1. / 1024.);
        }
        let title = TextTarget::axis_title(coordinate.clone());
        assert!(out.text_metrics(title.clone()).is_err());
        let distance = |target| {
            let rect = out
                .text_metrics_in(panel.owner(), target)
                .unwrap()
                .page_ink_bounds()
                .unwrap();
            let d = if horizontal {
                rect.top() + rect.height() / 2. - normal
            } else {
                normal - rect.left() - rect.width() / 2.
            };
            if reversed {
                -d
            } else {
                d
            }
        };
        let tick = distance(TextTarget::tick_label(coordinate, 1));
        assert!(tick > 0. && distance(title) > tick);
    }
    Ok(())
}

#[test]
fn natural_axis_only_locates_on_assigned_spans_and_freezes_the_selection() -> Result<()> {
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let recorded = calls.clone();
    let generated = Axis::right((0., 10.))?.options(AxisOptions::new().generation(
        TickGeneration::function(move |ctx| {
            assert_eq!(ctx.owner().canvas_cell(), Some((1, 0)));
            assert_eq!(ctx.axis(), AxisRef::Y);
            assert!(ctx.span() > 800., "locator ran before row allocation");
            recorded.lock().unwrap().push(ctx.span());
            Ok(vec![0., 2., 10.].into())
        }),
    ));
    let rich = Axis::bottom((0., 10.))?
        .options(AxisOptions::new().label("Time\n(seconds)"))
        .major(MajorTicks::exact([(
            2.,
            Text::math("x^2").alt_text("square"),
        )]));
    let mut page = Canvas::grid(2, 2)?
        .panel_span(0, 0, 1, 2, rich)?
        .name_panel(0, 0, "time")?
        .panel(1, 0, generated)?
        .reserve(1, 1, (85., 900.))?;
    let out = page.render()?;
    let spans = calls.lock().unwrap().clone();
    let panel = PanelPath::from("time");
    let report = out.layout_report()?;
    let span = rulers(report)[1].children()[0].allocated().height();
    assert!(spans.contains(&span));
    assert_eq!(report.grid_cells()[1].state(), GridCellState::Covered);
    let target = TextTarget::axis_title(AxisRef::X);
    assert_eq!(out.text_metrics_in(&panel, target)?.line_count(), 2);
    let svg = out.encode(Format::svg().preserve_text(true))?;
    assert!(std::str::from_utf8(&svg)
        .unwrap()
        .contains("aria-label=\"square\""));
    out.encode(Format::png())?;
    assert_eq!(*calls.lock().unwrap(), spans);

    let gap = Axis::right((0., 10.))?
        .options(AxisOptions::new().breaks([AxisInterval::open(4., 6.)?])?)
        .major(MajorTicks::exact([AxisTick::new(5., "gap")]));
    assert!(page.place_panel_named("time", gap, true).is_err());
    assert_eq!(
        page.layout_report()?.grid_cells()[1].state(),
        GridCellState::Covered
    );
    Ok(())
}

#[test]
fn independent_time_axis_keeps_nanoseconds_and_places_context_above_the_title() -> Result<()> {
    use lichtung_plot::coordinates::{AxisWindow, TimeFormat, TimeTickPositions, TimeTicks};
    use lichtung_plot::data::Timestamp;

    let at = |delta: i128| Timestamp::from_unix_ns(1_800_000_000_000_000_000 + delta);
    let ticks = TimeTicks::function(move |view| {
        assert_eq!(view.owner().canvas_cell(), Some((1, 0)));
        assert_eq!(view.owner().plot_kind(), None);
        let (lo, hi) = view.instant_domain().unwrap();
        assert_eq!(hi.unix_ns() - lo.unix_ns(), 4);
        Ok(TimeTickPositions::Instants(vec![at(0)?, at(2)?, at(4)?]))
    })
    .format(TimeFormat::concise());
    // Each clock label fits a full neighbor interval, but not the inward
    // half at either end. The endpoint bands must settle at natural width.
    let axis = Axis::top(AxisWindow::time(at(0)?, at(4)?)?)?
        .options(AxisOptions::new().time_generation(ticks).label("Time"));
    let out = Canvas::grid(2, 1)?.panel(1, 0, axis)?.render()?;
    let ink = |target| {
        out.text_metrics_in(&(1, 0).into(), target)
            .unwrap()
            .page_ink_bounds()
            .unwrap()
    };
    let note = ink(TextTarget::time_context(AxisRef::X));
    let title = ink(TextTarget::axis_title(AxisRef::X));
    assert!(note.top() + note.height() < title.top());
    assert!(title.top() + title.height() < ink(TextTarget::tick_label(AxisRef::X, 1)).top());
    Ok(())
}

fn single_tick_hit(
    frame: &lichtung_plot::elements::PickFrame,
    pt: (f64, f64),
    radius: f64,
) -> Result<lichtung_plot::guides::AxisTickHit> {
    let hits = frame.hit_test_with_radius(pt, radius)?;
    let [hit] = hits.as_slice() else {
        panic!("expected single tick hit at {pt:?}, got {hits:?}");
    };
    assert_eq!(hit.panel(), &PanelPath::root().panel(0, 0));
    assert!(hit.element().is_none() && hit.layer_slot().is_none());
    assert!(hit.source_rows().is_none() && hit.data_position().is_none());
    let Some(lichtung_plot::guides::GuideHit::AxisTick(tick)) = hit.guide() else {
        panic!("expected AxisTick, got {:?}", hit.guide());
    };
    Ok(tick.clone())
}

fn label_points(out: &lichtung_plot::Output, target: TextTarget) -> Result<((f64, f64), f64)> {
    let metrics = out.text_metrics_in(&(0, 0).into(), target)?;
    let ink = metrics.page_ink_bounds().unwrap();
    let logical = metrics.page_logical_bounds().unwrap();
    Ok((
        (
            ink.left() + ink.width() * 0.5,
            ink.top() + ink.height() * 0.5,
        ),
        logical.top() + logical.height() * 0.5,
    ))
}

#[test]
fn independent_axis_picking_preserves_major_and_minor_source_slots() -> Result<()> {
    use std::sync::{Arc, Mutex};

    use lichtung_plot::{
        coordinates::{AxisScale, AxisValue, MinorTicks, TickPositions},
        formatting::{NumericIdentity, NumericLabels, NumericOperand},
        NumericFormat,
    };

    let build_axis = |minor_fmt: Option<NumericFormat>| -> Result<Axis> {
        let minor = MinorTicks::positions([0.5, 1., 980., 33., 2., 2., 11_000.])?
            .show_labels(true)
            .format(minor_fmt);
        Ok(Axis::right((1., 10_000.))?.options(
            AxisOptions::new()
                .scale(AxisScale::Log10)
                .reversed(true)
                .breaks([AxisInterval::open(11., 800.)?])?
                .generation(TickGeneration::function(|_| {
                    Ok(TickPositions::Log10Exponents(vec![
                        -1., 0., 0.5, 2., 3.25, 4., 5.,
                    ]))
                }))
                .minor_ticks(minor),
        ))
    };

    let frame = Canvas::grid(1, 1)?
        .size(240, 480)
        .panel(0, 0, build_axis(None)?)?
        .render_for_picking()?;
    assert!(frame.elements().is_empty());
    let out = frame.output();
    let spine = rulers(out.layout_report()?)[0].children()[0].allocated();

    // Major ticks: Log10Exponents filtered by window and break keep slots [1, 2, 4, 5].
    for (slot, (src_idx, exp)) in [(1, 0.), (2, 0.5), (4, 3.25), (5, 4.)]
        .into_iter()
        .enumerate()
    {
        let (center, logical_y) = label_points(out, TextTarget::tick_label(AxisRef::Y, slot))?;
        let tick_y = match slot {
            0 => spine.top(),
            3 => spine.top() + spine.height(),
            _ => logical_y,
        };
        let label_hit = single_tick_hit(&frame, center, 2.)?;
        let mark_hit = single_tick_hit(&frame, (spine.left() + 2.5, tick_y), 1.5)?;
        assert_eq!(mark_hit, label_hit);
        assert_eq!(label_hit.axis(), &AxisRef::Y);
        assert!(!label_hit.is_minor());
        assert_eq!(label_hit.source_index(), src_idx);
        assert_eq!(label_hit.value(), None);
        assert!(matches!(
            label_hit.numeric_operand(),
            Some(NumericOperand::PowerOfTen { exponent }) if exponent.to_bits() == f64::to_bits(exp)
        ));
    }

    // Minor ticks: unsorted, duplicate-deduped, major/break/window-filtered keep slots [4, 2].
    let expected_minor = [(4, 2.), (2, 980.)];
    for (slot, (src_idx, val)) in expected_minor.into_iter().enumerate() {
        let (center, tick_y) = label_points(out, TextTarget::minor_tick_label(AxisRef::Y, slot))?;
        let label_hit = single_tick_hit(&frame, center, 2.)?;
        let mark_hit = single_tick_hit(&frame, (spine.left() + 1.5, tick_y), 1.5)?;
        assert_eq!(mark_hit, label_hit);
        assert_eq!(label_hit.axis(), &AxisRef::Y);
        assert!(label_hit.is_minor());
        assert_eq!(label_hit.source_index(), src_idx);
        assert_eq!(label_hit.value(), Some(&AxisValue::Numeric(val)));
    }

    // Formatted explicit minor ticks expose the same declared source_index in callback and pick.
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_cb = seen.clone();
    let minor_fmt = NumericFormat::default().set_function(move |ctx| {
        let mut out_labels = Vec::with_capacity(ctx.values().len());
        for value in ctx.values() {
            let NumericIdentity::Tick {
                axis: AxisRef::Y,
                source_index,
            } = value.identity()
            else {
                panic!("unexpected minor identity {:?}", value.identity());
            };
            let NumericOperand::Binary64(v) = value.operand() else {
                panic!("unexpected minor operand {:?}", value.operand());
            };
            seen_cb.lock().unwrap().push((source_index, v));
            out_labels.push(format!("m{source_index}"));
        }
        Ok(NumericLabels::new(out_labels))
    });
    let fmt_frame = Canvas::grid(1, 1)?
        .size(240, 480)
        .panel(0, 0, build_axis(Some(minor_fmt))?)?
        .render_for_picking()?;
    assert_eq!(*seen.lock().unwrap(), expected_minor);
    for (slot, (src_idx, val)) in expected_minor.into_iter().enumerate() {
        let (center, _) = label_points(
            fmt_frame.output(),
            TextTarget::minor_tick_label(AxisRef::Y, slot),
        )?;
        let hit = single_tick_hit(&fmt_frame, center, 2.)?;
        assert!(hit.is_minor() && hit.source_index() == src_idx);
        assert_eq!(hit.value(), Some(&AxisValue::Numeric(val)));
    }
    Ok(())
}
