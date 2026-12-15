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

fn tick_positions(svg: &[u8], horizontal: bool) -> Vec<f64> {
    let doc = roxmltree::Document::parse(std::str::from_utf8(svg).unwrap()).unwrap();
    let dimension = usize::from(!horizontal);
    doc.descendants()
        .filter_map(|n| {
            let mut points = n
                .attribute("points")?
                .split_whitespace()
                .map(|p| p.split(',').nth(dimension)?.parse::<f64>().ok());
            let start = points.next()??;
            (start.to_bits() == points.next()??.to_bits()).then_some(start)
        })
        .collect()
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
        let ticks = tick_positions(&svg, horizontal);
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
fn category_bands_keep_original_keys_and_text_slots_when_reversed() -> Result<()> {
    use lichtung_plot::{
        coordinates::CategoryLabelSelection,
        data::{KeyValues, RawKey, RawKeyValues},
        formatting::Labels,
        CategoryValues,
    };

    let number = RawKey::from(1);
    let string = RawKey::from("1");
    let keys = RawKeyValues::nullable(
        "group",
        [
            Some(number.clone()),
            None,
            Some(true.into()),
            Some(number.clone()),
            Some(string.clone()),
        ],
    )?;
    let values = CategoryValues::nullable(
        "group",
        [
            Some("private-A"),
            None,
            Some("private-B"),
            Some("private-A"),
            Some("private-C"),
        ],
    )?
    .with_key_values(KeyValues::Raw(keys.clone()))?;
    let axis = Axis::top(values.clone())?;
    assert_eq!(axis.get_category_keys(), Some(keys.levels()));
    let order = [string, true.into(), number.clone()];
    let formula = Text::math("x^2").alt_text("square");
    let axis = axis
        .category_order(order.clone())?
        .category_label(number.clone(), formula.clone())?
        .category_label(true, "\u{10ffff}")?
        .category_labels(CategoryLabelSelection::every(2)?)?
        .labels(Labels::raw().alias("1", "string"))?
        .options(AxisOptions::new().label("Group").reversed(true));
    assert_eq!(axis.get_values().unwrap().get_category(), Some(&values));
    assert_eq!(axis.get_category_keys(), Some(order.as_slice()));
    assert_eq!(axis.get_category_label(&number), Some(&formula));
    assert!(axis.get_major().is_none());

    let out = Canvas::grid(1, 1)?
        .panel(0, 0, axis)?
        .size(557, 180)
        .render()?;
    let report = out.layout_report()?;
    let panel = &rulers(report)[0];
    let spine = panel.children()[0].allocated();
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains("aria-label=\"square\"") && text.contains(">string<"));
    assert!(!text.contains("private-"));
    let positions = tick_positions(&svg, true);
    assert_eq!(positions.len(), 3);
    for (index, (&pixel, numerator)) in positions.iter().zip([5., 3., 1.]).enumerate() {
        let center = spine.left() + spine.width() * numerator / 6.;
        assert!((pixel - center).abs() <= 0.5 / 1024.);
        let label =
            out.text_metrics_in(panel.owner(), TextTarget::tick_label(AxisRef::X, index))?;
        assert_eq!(label.visible_bounds().is_some(), index != 1);
        if let Some(ink) = label.page_ink_bounds() {
            assert!(ink.left() < center && ink.left() + ink.width() > center);
        }
    }
    Ok(())
}

#[test]
fn category_admission_checks_the_complete_domain_before_replacement() -> Result<()> {
    use lichtung_plot::{
        coordinates::{CategoryLabelSelection, TimeTicks},
        data::{RawKey, RawKeyValues},
        CategoryValues, NumericFormat,
    };
    let keys = RawKeyValues::new("k", [RawKey::from(1), "1".into()])?;
    let axis = Axis::right(keys)?.category_labels(CategoryLabelSelection::every(2)?)?;
    let original = Axis::bottom(CategoryValues::new(
        "k",
        (0..5).map(|i| format!("WWWWWWWWWW{i}")),
    )?)?;
    let mut page = Canvas::grid(1, 2)?
        .panel_span(0, 0, 1, 2, original)?
        .name_panel(0, 0, "groups")?;
    let before = page.render()?.encode(Format::svg())?;
    let collision = axis
        .clone()
        .category_label(1, Text::new("1").alt_text("integer"))?;
    let error = page
        .place_panel_named("groups", collision, true)
        .unwrap_err();
    assert!(error.to_string().contains("collision"), "{error}");
    let axis = axis
        .category_label(1, "integer")?
        .options(AxisOptions::new().generation(TickGeneration::automatic()));
    for options in [
        AxisOptions::new().generation(TickGeneration::function(|_| panic!("numeric locator"))),
        AxisOptions::new().minor_format(Some(NumericFormat::default())),
        AxisOptions::new().time_generation(TimeTicks::function(|_| panic!("time locator"))),
    ] {
        let invalid = axis.clone().options(options.visible(false));
        assert!(page.place_panel_named("groups", invalid, true).is_err());
    }
    assert_eq!(page.render()?.encode(Format::svg())?, before);
    page.place_panel_named("groups", axis, true)?;
    page.render()?;
    Ok(())
}

#[test]
fn hiding_tick_strokes_preserves_the_spine_discontinuity() -> Result<()> {
    let axis = Axis::bottom((0., 10.))?
        .options(AxisOptions::new().breaks([AxisInterval::open(4., 6.)?])?)
        .show_ticks(false)
        .show_labels(false);
    let svg = Canvas::grid(1, 1)?
        .panel(0, 0, axis)?
        .render()?
        .encode(Format::svg())?;
    assert!(tick_positions(&svg, true).is_empty());
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    assert!(doc.descendants().any(|node| {
        let Some(points) = node.attribute("points") else {
            return false;
        };
        let mut ends = points
            .split_whitespace()
            .filter_map(|point| point.split_once(','));
        matches!((ends.next(), ends.next()), (Some((x, y)), Some((u, v))) if x != u && y != v)
    }));
    Ok(())
}

#[test]
fn minor_band_subdivides_one_unformatted_major_lattice() -> Result<()> {
    use lichtung_plot::{
        coordinates::{MinorTicks, Ticks},
        NumericFormat,
    };
    use std::sync::{Arc, Mutex};

    let spans = Arc::new(Mutex::new(Vec::new()));
    let seen = spans.clone();
    let axis = Axis::right((0., 10.))?.options(
        AxisOptions::new()
            .generation(TickGeneration::function(move |ctx| {
                let mut calls = seen.lock().unwrap();
                assert!(!calls.contains(&ctx.span()));
                calls.push(ctx.span());
                Ok(vec![0., 4., 10.].into())
            }))
            .format(Some(
                NumericFormat::default().set_function(|_| panic!("hidden major formatter")),
            ))
            .minor_ticks(MinorTicks::subdivisions(2)?)
            .reversed(true),
    );
    let band = Ticks::minor(&axis).show_labels(true);
    let out = Canvas::grid(1, 1)?.panel(0, 0, band)?.render()?;
    let report = out.layout_report()?;
    let panel = &rulers(report)[0];
    let spine = panel.children()[0].allocated();
    let positions = tick_positions(&out.encode(Format::svg().preserve_text(true))?, false);
    assert_eq!(positions.len(), 2);
    for (index, (pixel, fraction)) in positions.into_iter().zip([0.2, 0.7]).enumerate() {
        assert!((pixel - spine.top() - fraction * spine.height()).abs() <= 1. / 1024.);
        let label = out.text_metrics_in(
            panel.owner(),
            TextTarget::minor_tick_label(AxisRef::Y, index),
        )?;
        assert!(label.visible_bounds().is_some());
    }
    assert!(out
        .text_metrics_in(panel.owner(), TextTarget::tick_label(AxisRef::Y, 0))
        .is_err());
    Ok(())
}

#[test]
fn vertical_minor_explanation_clears_the_only_label_at_natural_width() -> Result<()> {
    use lichtung_plot::{
        coordinates::{MinorTicks, Ticks},
        formatting::NumericLabels,
        NumericFormat,
    };
    let format = NumericFormat::default()
        .set_function(|_| Ok(NumericLabels::new(vec!["5.00".into()]).explanation("minor note")));
    let axis = Axis::right((0., 10.))?
        .major(MajorTicks::exact([
            AxisTick::new(0., ""),
            AxisTick::new(10., ""),
        ]))
        .options(AxisOptions::new().minor_ticks(MinorTicks::automatic().format(Some(format))));
    let out = Canvas::grid(1, 1)?
        .panel(0, 0, Ticks::minor(&axis).show_labels(true))?
        .render()?;
    let ink = |target| {
        out.text_metrics_in(&(0, 0).into(), target)
            .unwrap()
            .page_ink_bounds()
            .unwrap()
    };
    let label = ink(TextTarget::minor_tick_label(AxisRef::Y, 0));
    let note = ink(TextTarget::minor_tick_explanation(AxisRef::Y));
    assert!(label.left() + label.width() < note.left());
    Ok(())
}

#[test]
fn data_axis_shares_automatic_raw_and_scaled_limits_with_minor_labels() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisScale, MinorTicks},
        formatting::{NumericDomain, NumericRangeOrigin},
        NumericFormat, NumericValues,
    };

    let check = |domain: NumericDomain<'_>| {
        assert_eq!(domain.origin(), NumericRangeOrigin::Automatic);
        let (lo, hi) = domain.data_limits().unwrap();
        assert!(lo < 1. && hi > 10000.);
        let (a, b) = domain.scale_limits();
        assert!((a + 0.2).abs() < 1e-12 && (b - 4.2).abs() < 1e-12);
    };
    let values = NumericValues::nullable("pressure", [Some(10000.), None, Some(1.)]);
    let axis = Axis::bottom(values.clone())?.options(
        AxisOptions::new()
            .scale(AxisScale::Log10)
            .generation(TickGeneration::function(move |view| {
                check(view.domain());
                Ok(vec![1., 100., 10000.].into())
            }))
            .minor_ticks(MinorTicks::positions([10., 1000.])?.show_labels(true))
            .minor_format(Some(NumericFormat::default().set_function(move |set| {
                check(set.domain().unwrap());
                set.format_builtin()
            }))),
    );
    assert_eq!(axis.get_values().unwrap().get_numeric(), Some(&values));
    assert_eq!(axis.get_options().get_axis_limits(), None);
    let out = Canvas::grid(1, 1)?.panel(0, 0, axis)?.render()?;
    out.text_metrics_in(&(0, 0).into(), TextTarget::minor_tick_label(AxisRef::X, 1))?;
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

fn label_center(out: &lichtung_plot::Output, target: TextTarget) -> Result<(f64, f64)> {
    let ink = out
        .text_metrics_in(&(0, 0).into(), target)?
        .page_ink_bounds()
        .unwrap();
    Ok((
        ink.left() + ink.width() * 0.5,
        ink.top() + ink.height() * 0.5,
    ))
}

#[test]
fn independent_axis_picking_preserves_major_and_minor_source_slots() -> Result<()> {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    use lichtung_plot::{
        coordinates::{AxisScale, AxisValue, MinorTicks, TickPositions},
        formatting::{NumericIdentity, NumericLabels, NumericOperand},
        NumericFormat,
    };

    let formatted = Arc::new(AtomicBool::new(false));
    let formatted_cb = formatted.clone();
    let minor_fmt = NumericFormat::default().set_function(move |ctx| {
        assert_eq!(ctx.values().len(), 2);
        for (value, (slot, expected)) in ctx.values().iter().zip([(4, 2.), (2, 980.)]) {
            assert!(matches!(
                value.identity(),
                NumericIdentity::Tick {
                    axis: AxisRef::Y,
                    source_index,
                } if source_index == slot
            ));
            assert!(matches!(
                value.operand(),
                NumericOperand::Binary64(v) if v.to_bits() == f64::to_bits(expected)
            ));
        }
        formatted_cb.store(true, Ordering::Relaxed);
        Ok(NumericLabels::new(vec!["m4".into(), "m2".into()]))
    });
    let axis = Axis::right((1., 10_000.))?.options(
        AxisOptions::new()
            .scale(AxisScale::Log10)
            .breaks([AxisInterval::open(11., 800.)?])?
            .generation(TickGeneration::function(|_| {
                Ok(TickPositions::Log10Exponents(vec![
                    -1., 0., 0.5, 2., 3.25, 4., 5.,
                ]))
            }))
            .minor_ticks(
                MinorTicks::positions([0.5, 1., 980., 33., 2., 2., 11_000.])?
                    .show_labels(true)
                    .format(Some(minor_fmt)),
            ),
    );
    let frame = Canvas::grid(1, 1)?
        .size(240, 480)
        .panel(0, 0, axis)?
        .render_for_picking()?;
    assert!(formatted.load(Ordering::Relaxed) && frame.elements().is_empty());

    // Filtered unsorted minor tick label keeps declared slot 4 and raw value 2.
    let minor_pt = label_center(frame.output(), TextTarget::minor_tick_label(AxisRef::Y, 0))?;
    let minor_hit = single_tick_hit(&frame, minor_pt, 2.)?;
    assert!(minor_hit.is_minor() && minor_hit.axis() == &AxisRef::Y);
    assert_eq!(minor_hit.source_index(), 4);
    assert_eq!(minor_hit.value(), Some(&AxisValue::Numeric(2.)));
    assert!(minor_hit.category_key().is_none());

    // Nearby major tick after the break keeps callback slot 4 and lossless PowerOfTen(3.25).
    let major_pt = label_center(frame.output(), TextTarget::tick_label(AxisRef::Y, 2))?;
    let major_hit = single_tick_hit(&frame, major_pt, 2.)?;
    assert!(!major_hit.is_minor() && major_hit.source_index() == 4);
    assert!(major_hit.value().is_none() && major_hit.category_key().is_none());
    assert!(matches!(
        major_hit.numeric_operand(),
        Some(NumericOperand::PowerOfTen { exponent }) if exponent.to_bits() == f64::to_bits(3.25)
    ));
    Ok(())
}

#[test]
fn independent_category_picking_retains_raw_keys_and_sparse_slots() -> Result<()> {
    use lichtung_plot::{
        coordinates::CategoryLabelSelection,
        data::{RawKey, RawKeyValues},
        formatting::Labels,
    };

    let raw = RawKeyValues::nullable(
        "group",
        [
            Some(RawKey::from(1)),
            None,
            Some(RawKey::from(true)),
            Some(RawKey::from(1)),
            Some(RawKey::from("1")),
        ],
    )?;
    let axis = Axis::top(raw.clone())?
        .category_order([RawKey::from("1"), true.into(), 1.into()])?
        .category_label(1, Text::math("x^2"))?
        .category_labels(CategoryLabelSelection::every(2)?)?
        .labels(Labels::raw().alias("1", "string"))?
        .options(AxisOptions::new().reversed(true));
    assert_eq!(axis.get_values().unwrap().get_keys(), Some(&raw));

    let frame = Canvas::grid(1, 1)?
        .size(480, 160)
        .panel(0, 0, axis)?
        .render_for_picking()?;
    assert!(frame.elements().is_empty());
    let out = frame.output();
    let spine = rulers(out.layout_report()?)[0].children()[0].allocated();

    // Slot 0: aliased string key "1" -> raw key before aliasing, mark & label share owner.
    let hit0 = single_tick_hit(
        &frame,
        label_center(out, TextTarget::tick_label(AxisRef::X, 0))?,
        2.,
    )?;
    let mark0 = single_tick_hit(
        &frame,
        (spine.left() + spine.width() * 5. / 6., spine.top() - 2.5),
        1.5,
    )?;
    assert_eq!(mark0, hit0);
    assert!(!hit0.is_minor() && hit0.axis() == &AxisRef::X && hit0.source_index() == 0);
    assert_eq!(hit0.category_key(), Some(&RawKey::from("1")));
    assert!(hit0.value().is_none() && hit0.numeric_operand().is_none());

    // Slot 1: sparse unlabeled tick mark keeps its original band slot and raw key.
    let mark1 = single_tick_hit(
        &frame,
        (spine.left() + spine.width() * 0.5, spine.top() - 2.5),
        1.5,
    )?;
    assert!(!mark1.is_minor() && mark1.source_index() == 1);
    assert_eq!(mark1.category_key(), Some(&RawKey::from(true)));
    assert!(mark1.value().is_none() && mark1.numeric_operand().is_none());

    // Slot 2: math-overridden integer key 1 stays distinct from string "1".
    let hit2 = single_tick_hit(
        &frame,
        label_center(out, TextTarget::tick_label(AxisRef::X, 2))?,
        2.,
    )?;
    assert_eq!(hit2.source_index(), 2);
    assert_eq!(hit2.category_key(), Some(&RawKey::from(1)));
    assert!(hit2.value().is_none() && hit2.numeric_operand().is_none());
    Ok(())
}

fn horizontal_tick_midpoints(svg: &[u8], rect: lichtung_plot::layout::Rect) -> Vec<(f64, f64)> {
    let doc = roxmltree::Document::parse(std::str::from_utf8(svg).unwrap()).unwrap();
    let mut pts: Vec<(f64, f64)> = doc
        .descendants()
        .filter_map(|n| {
            let mut ends = n.attribute("points")?.split_whitespace().map(|p| {
                let (x, y) = p.split_once(',')?;
                Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?))
            });
            let (a, b) = (ends.next()??, ends.next()??);
            ((a.1 - b.1).abs() < 1e-6
                && (a.0 - b.0).abs() > 0.5
                && a.0.min(b.0) >= rect.left() - 1.
                && a.0.max(b.0) <= rect.left() + rect.width() + 1.
                && a.1 >= rect.top() - 1.
                && a.1 <= rect.top() + rect.height() + 1.)
                .then_some(((a.0 + b.0) * 0.5, a.1))
        })
        .collect();
    pts.sort_by(|a, b| a.1.total_cmp(&b.1));
    pts
}

fn panel_tick_hit(
    frame: &lichtung_plot::elements::PickFrame,
    panel: (usize, usize),
    pt: (f64, f64),
    radius: f64,
) -> Result<lichtung_plot::guides::AxisTickHit> {
    let hits = frame.hit_test_with_radius(pt, radius)?;
    let [hit] = hits.as_slice() else {
        panic!("expected single tick hit at {pt:?} in {panel:?}, got {hits:?}");
    };
    assert_eq!(hit.panel(), &PanelPath::root().panel(panel.0, panel.1));
    assert!(hit.element().is_none() && hit.layer_slot().is_none());
    let Some(lichtung_plot::guides::GuideHit::AxisTick(tick)) = hit.guide() else {
        panic!("expected AxisTick, got {:?}", hit.guide());
    };
    Ok(tick.clone())
}

#[test]
fn standalone_tick_bands_pick_unlabelled_log_and_minor_slots_without_formatting() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisScale, AxisValue, MinorTicks, TickPositions, Ticks},
        formatting::NumericOperand,
        layout::PositionComponent,
        NumericFormat,
    };

    let panic_fmt =
        |msg: &'static str| Some(NumericFormat::default().set_function(move |_| panic!("{msg}")));
    let log_axis = Axis::right((1., 10_000.))?.options(
        AxisOptions::new()
            .scale(AxisScale::Log10)
            .breaks([AxisInterval::open(11., 800.)?])?
            .reversed(true)
            .generation(TickGeneration::function(|_| {
                Ok(TickPositions::Log10Exponents(vec![
                    -1., 0., 0.5, 2., 3.25, 4., 5.,
                ]))
            }))
            .format(panic_fmt("hidden major formatter"))
            .minor_ticks(
                MinorTicks::positions([0.5, 1., 980., 33., 2., 2., 11_000.])?
                    .show_labels(true)
                    .format(panic_fmt("hidden minor formatter")),
            ),
    );
    let canvas = Canvas::split([PositionComponent::fraction(0.5)?], [])?
        .size(320, 320)
        .panel(0, 0, Ticks::major(&log_axis).show_labels(false))?
        .panel(0, 1, Ticks::minor(&log_axis))?;
    let ordinary_svg = canvas.render()?.encode(Format::svg())?;
    let frame = canvas.render_for_picking()?;
    assert_eq!(frame.output().encode(Format::svg())?, ordinary_svg);
    assert!(frame.elements().is_empty());

    let panels = rulers(frame.output().layout_report()?);
    let major_marks = horizontal_tick_midpoints(&ordinary_svg, panels[0].allocated());
    let major_hit = panel_tick_hit(&frame, (0, 0), major_marks[2], 1.5)?;
    assert!(!major_hit.is_minor() && major_hit.axis() == &AxisRef::Y);
    assert_eq!(major_hit.source_index(), 4);
    assert!(major_hit.value().is_none() && major_hit.category_key().is_none());
    assert!(matches!(
        major_hit.numeric_operand(),
        Some(NumericOperand::PowerOfTen { exponent }) if exponent.to_bits() == f64::to_bits(3.25)
    ));

    let minor_marks = horizontal_tick_midpoints(&ordinary_svg, panels[1].allocated());
    let minor_hit = panel_tick_hit(&frame, (0, 1), minor_marks[0], 1.5)?;
    assert!(minor_hit.is_minor() && minor_hit.axis() == &AxisRef::Y);
    assert_eq!(minor_hit.source_index(), 4);
    assert_eq!(minor_hit.value(), Some(&AxisValue::Numeric(2.)));
    assert!(minor_hit.category_key().is_none());
    Ok(())
}

#[test]
fn hidden_labels_and_labels_only_axes_pick_exact_operands_and_skip_chrome() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisValue, TickRequirement},
        formatting::NumericOperand,
        NumericFormat,
    };

    let mult_axis = Axis::bottom((1., 16.))?
        .options(
            AxisOptions::new()
                .breaks([AxisInterval::open(3., 5.)?])?
                .generation(TickGeneration::multiplicative(
                    1.,
                    2.,
                    TickRequirement::Fixed,
                )?)
                .format(Some(
                    NumericFormat::default()
                        .set_function(|_| panic!("hidden multiplicative formatter")),
                )),
        )
        .show_labels(false);
    let labels_only = Axis::bottom((0., 10.))?
        .major(MajorTicks::exact([
            AxisTick::new(0., "zero"),
            AxisTick::new(10., "ten"),
        ]))
        .options(
            AxisOptions::new()
                .breaks([AxisInterval::open(4., 6.)?])?
                .label("Title"),
        )
        .show_ticks(false);

    let frame = Canvas::grid(2, 1)?
        .size(360, 220)
        .panel(0, 0, mult_axis)?
        .panel(1, 0, labels_only)?
        .render_for_picking()?;
    let out = frame.output();
    let panels = rulers(out.layout_report()?);
    let mult_spine = panels[0].children()[0].allocated();
    let mult_pt = (
        mult_spine.left() + mult_spine.width(),
        mult_spine.top() + 2.5,
    );
    let mult_hit = panel_tick_hit(&frame, (0, 0), mult_pt, 1.5)?;
    assert!(!mult_hit.is_minor() && mult_hit.axis() == &AxisRef::X && mult_hit.source_index() == 3);
    assert!(mult_hit.value().is_none() && mult_hit.category_key().is_none());
    assert!(matches!(
        mult_hit.numeric_operand(),
        Some(NumericOperand::Multiplicative { anchor, ratio, index })
            if anchor.to_bits() == f64::to_bits(1.)
                && ratio.to_bits() == f64::to_bits(2.)
                && index == "4"
    ));

    let label_ink = out
        .text_metrics_in(&(1, 0).into(), TextTarget::tick_label(AxisRef::X, 1))?
        .page_ink_bounds()
        .unwrap();
    let label_pt = (
        label_ink.left() + label_ink.width() * 0.5,
        label_ink.top() + label_ink.height() * 0.5,
    );
    let label_hit = panel_tick_hit(&frame, (1, 0), label_pt, 2.)?;
    assert!(!label_hit.is_minor() && label_hit.source_index() == 1);
    assert_eq!(label_hit.value(), Some(&AxisValue::Numeric(10.)));
    let labels_spine = panels[1].children()[0].allocated();
    let title_ink = out
        .text_metrics_in(&(1, 0).into(), TextTarget::axis_title(AxisRef::X))?
        .page_ink_bounds()
        .unwrap();
    for chrome in [
        (
            mult_spine.left() + mult_spine.width() * 0.5,
            mult_spine.top(),
        ),
        (
            labels_spine.left() + labels_spine.width() * 0.5,
            labels_spine.top(),
        ),
        (
            title_ink.left() + title_ink.width() * 0.5,
            title_ink.top() + title_ink.height() * 0.5,
        ),
    ] {
        assert!(frame.hit_test_with_radius(chrome, 1.0)?.is_empty());
    }
    Ok(())
}

#[test]
fn hidden_label_temporal_ticks_preserve_nanoseconds_and_zone_without_context() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisValue, AxisWindow, Ticks, TimeFormat, TimeTickPositions, TimeTicks},
        data::{TimeZone, Timestamp},
    };
    let ny = TimeZone::iana("America/New_York")?;
    let at = |delta: i128| {
        Timestamp::from_unix_ns(1_730_611_800_000_000_000 + delta)?.with_zone(Some(ny.clone()))
    };
    let expected = at(2)?;
    let ny_cb = ny.clone();
    let ticks = TimeTicks::function(move |_| {
        let mk = |delta: i128| {
            Timestamp::from_unix_ns(1_730_611_800_000_000_000 + delta)?
                .with_zone(Some(ny_cb.clone()))
        };
        Ok(TimeTickPositions::Instants(vec![mk(0)?, mk(2)?, mk(4)?]))
    })
    .format(TimeFormat::concise());
    let axis = Axis::top(AxisWindow::time(at(0)?, at(4)?)?)?
        .options(AxisOptions::new().time_generation(ticks));
    let frame = Canvas::grid(2, 1)?
        .size(800, 260)
        .panel(0, 0, Ticks::major(&axis).show_labels(false))?
        .panel(1, 0, axis)?
        .render_for_picking()?;
    let out = frame.output();
    assert!(out
        .text_metrics_in(&(0, 0).into(), TextTarget::time_context(AxisRef::X))
        .is_err());

    let panels = rulers(out.layout_report()?);
    let band_spine = panels[0].children()[0].allocated();
    let mark_hit = single_tick_hit(
        &frame,
        (
            band_spine.left() + band_spine.width() * 0.5,
            band_spine.top() - 2.5,
        ),
        1.5,
    )?;
    assert!(!mark_hit.is_minor() && mark_hit.source_index() == 1);
    assert_eq!(
        mark_hit.value(),
        Some(&AxisValue::Instant(expected.clone()))
    );
    assert!(mark_hit.numeric_operand().is_none() && mark_hit.category_key().is_none());

    // Visible temporal axis keeps tick hit and preserves text element hit on context note.
    let note_ink = out
        .text_metrics_in(&(1, 0).into(), TextTarget::time_context(AxisRef::X))?
        .page_ink_bounds()
        .unwrap();
    let note_hits = frame.hit_test_with_radius(
        (
            note_ink.left() + note_ink.width() * 0.5,
            note_ink.top() + note_ink.height() * 0.5,
        ),
        2.,
    )?;
    assert_eq!(note_hits.len(), 1);
    assert_eq!(note_hits[0].panel(), &PanelPath::root().panel(1, 0));
    assert!(note_hits[0].guide().is_none() && note_hits[0].element().is_some());
    Ok(())
}
