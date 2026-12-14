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

fn row_segments(
    doc: &roxmltree::Document<'_>,
    report: &LayoutReport,
    row: usize,
) -> Vec<(f64, f64)> {
    let bounds = rulers(report)[row].allocated();
    let (top, bottom) = (bounds.top(), bounds.top() + bounds.height());
    doc.descendants()
        .filter(|n| n.has_tag_name("polyline"))
        .filter_map(|n| {
            let mut pts = n.attribute("points")?.split_whitespace().map(|p| {
                let (x, y) = p.split_once(',')?;
                Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?))
            });
            let (x0, y0) = pts.next()??;
            let (x1, y1) = pts.next()??;
            let (mx, my) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
            (my >= top && my <= bottom).then_some((mx, my))
        })
        .collect()
}

fn single_tick_hit(
    frame: &lichtung_plot::elements::PickFrame,
    pt: (f64, f64),
    radius: f64,
    row: usize,
) -> Result<lichtung_plot::guides::AxisTickHit> {
    let hits = frame.hit_test_with_radius(pt, radius)?;
    let [hit] = hits.as_slice() else {
        panic!("expected single tick hit at {pt:?}, got {hits:?}");
    };
    assert_eq!(hit.panel(), &PanelPath::root().panel(row, 0));
    assert!(hit.element().is_none() && hit.layer_slot().is_none());
    assert!(hit.source_rows().is_none() && hit.data_position().is_none());
    let Some(lichtung_plot::guides::GuideHit::AxisTick(tick)) = hit.guide() else {
        panic!("expected AxisTick, got {:?}", hit.guide());
    };
    Ok(tick.clone())
}

fn text_center(out: &lichtung_plot::Output, row: usize, target: TextTarget) -> Result<(f64, f64)> {
    let rect = out
        .text_metrics_in(&(row, 0).into(), target)?
        .page_ink_bounds()
        .unwrap();
    Ok((
        rect.left() + rect.width() * 0.5,
        rect.top() + rect.height() * 0.5,
    ))
}

fn picking_canvas(
    calls: &std::sync::Arc<std::sync::atomic::AtomicUsize>,
    t_lo: lichtung_plot::data::Timestamp,
    t_mid: lichtung_plot::data::Timestamp,
    t_hi: lichtung_plot::data::Timestamp,
) -> Result<Canvas> {
    use lichtung_plot::coordinates::{
        AxisScale, AxisWindow, MinorTicks, TickPositions, TickRequirement, TimeFormat,
        TimeTickPositions, TimeTicks,
    };
    let recorded = calls.clone();
    let instants = vec![t_lo.clone(), t_mid, t_hi.clone()];
    Canvas::grid(3, 1)?
        .size(900, 420)
        .panel(
            0,
            0,
            Axis::bottom((1., 10_000.))?.options(
                AxisOptions::new()
                    .scale(AxisScale::Log10)
                    .reversed(true)
                    .breaks([AxisInterval::open(11., 800.)?])?
                    .generation(TickGeneration::function(move |_| {
                        recorded.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        Ok(TickPositions::Log10Exponents(vec![-1., 0., 1., 2., 3., 4.]))
                    }))
                    .minor_ticks(MinorTicks::positions([2., 50.])?.show_labels(true)),
            ),
        )?
        .panel(
            1,
            0,
            Axis::bottom((1. / 9., 9.))?.options(
                AxisOptions::new()
                    .scale(AxisScale::Log10)
                    .reversed(true)
                    .generation(TickGeneration::multiplicative(
                        1.,
                        3.,
                        TickRequirement::Fixed,
                    )?),
            ),
        )?
        .panel(
            2,
            0,
            Axis::top(AxisWindow::time(t_lo, t_hi)?)?.options(
                AxisOptions::new().time_generation(
                    TimeTicks::function(move |_| Ok(TimeTickPositions::Instants(instants.clone())))
                        .format(TimeFormat::concise()),
                ),
            ),
        )
}

#[test]
fn independent_axis_picking_returns_exact_values_and_source_indices() -> Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    use lichtung_plot::{
        coordinates::AxisValue,
        data::{TimeZone, Timestamp},
        formatting::NumericOperand,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let tz = TimeZone::iana("America/New_York")?;
    let t_lo = Timestamp::from_unix(0, 123_456_789)?.with_zone(Some(tz.clone()))?;
    let t_mid =
        Timestamp::from_unix(100 * 365 * 86_400, 555_555_555)?.with_zone(Some(tz.clone()))?;
    let t_hi = Timestamp::from_unix(200 * 365 * 86_400, 987_654_321)?.with_zone(Some(tz))?;
    let page = picking_canvas(&calls, t_lo, t_mid.clone(), t_hi)?;
    let ordinary_svg = page.render()?.encode(Format::svg())?;
    let calls_ordinary = calls.swap(0, Ordering::SeqCst);
    let frame = page.render_for_picking()?;
    let calls_picking = calls.load(Ordering::SeqCst);
    assert_eq!(calls_ordinary, calls_picking);
    assert_eq!(
        ordinary_svg.as_ref(),
        frame.output().encode(Format::svg())?.as_ref()
    );
    assert_eq!(frame.elements().len(), 1);

    let out = frame.output();
    let report = out.layout_report()?;
    let svg_bytes = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg_bytes).unwrap()).unwrap();

    // Row 0: spine + 4 major PowerOfTen + 1 minor (50 inside break) + 2 break marks.
    let segs0 = row_segments(&doc, report, 0);
    assert_eq!(segs0.len(), 8);
    let mut powers = Vec::new();
    for &pt in &segs0[1..5] {
        let tick = single_tick_hit(&frame, pt, 0., 0)?;
        assert_eq!(tick.axis(), &AxisRef::X);
        assert!(!tick.is_minor() && tick.value().is_none());
        let Some(NumericOperand::PowerOfTen { exponent }) = tick.numeric_operand() else {
            panic!("expected PowerOfTen, got {:?}", tick.numeric_operand());
        };
        powers.push((tick.source_index(), exponent));
    }
    assert_eq!(powers, [(1, 0.), (2, 1.), (4, 3.), (5, 4.)]);
    let minor_tick = single_tick_hit(&frame, segs0[5], 0., 0)?;
    assert!(minor_tick.is_minor() && minor_tick.source_index() == 0);
    assert_eq!(minor_tick.value(), Some(&AxisValue::Numeric(2.)));
    let minor_pt = text_center(out, 0, TextTarget::minor_tick_label(AxisRef::X, 0))?;
    assert_eq!(single_tick_hit(&frame, minor_pt, 2., 0)?, minor_tick);
    assert!(segs0[6..8]
        .iter()
        .all(|&pt| frame.hit_test(pt).unwrap().is_empty()));

    // Row 1: spine + 5 lossless Multiplicative ticks.
    let mut indices = Vec::new();
    for &pt in &row_segments(&doc, report, 1)[1..6] {
        let tick = single_tick_hit(&frame, pt, 0., 1)?;
        assert_eq!(tick.value(), None);
        let Some(NumericOperand::Multiplicative {
            anchor,
            ratio,
            index,
        }) = tick.numeric_operand()
        else {
            panic!();
        };
        assert_eq!((anchor, ratio), (1., 3.));
        indices.push((tick.source_index(), index.to_owned()));
    }
    assert_eq!(
        indices,
        [(0, "-2"), (1, "-1"), (2, "0"), (3, "1"), (4, "2")].map(|(i, s)| (i, s.to_owned()))
    );

    // Row 2: spine + 3 temporal ticks spanning > 2^53 ns + preserved context element.
    let time_tick = single_tick_hit(&frame, row_segments(&doc, report, 2)[2], 0., 2)?;
    assert!(!time_tick.is_minor() && time_tick.source_index() == 1);
    assert!(time_tick.numeric_operand().is_none());
    assert_eq!(time_tick.value(), Some(&AxisValue::Instant(t_mid)));
    let ctx_hits = frame.hit_test_with_radius(
        text_center(out, 2, TextTarget::time_context(AxisRef::X))?,
        2.,
    )?;
    assert_eq!(ctx_hits.len(), 1);
    assert!(ctx_hits[0].element().is_some() && ctx_hits[0].guide().is_none());
    assert_eq!(calls.load(Ordering::SeqCst), calls_picking);
    Ok(())
}
