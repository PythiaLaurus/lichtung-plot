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
fn standalone_tick_bands_and_hidden_parts_pick_without_formatting() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisScale, AxisValue, MinorTicks, TickPositions, TickRequirement, Ticks},
        formatting::NumericOperand,
        layout::PositionComponent,
        NumericFormat,
    };

    let no_fmt = || Some(NumericFormat::default().set_function(|_| panic!("hidden")));
    let log_axis = Axis::bottom((0.01, 1.))?.options(
        AxisOptions::new()
            .scale(AxisScale::Log10)
            .generation(TickGeneration::function(|_| {
                Ok(TickPositions::Log10Exponents(vec![-3., -2., -1.5, 0., 1.]))
            }))
            .format(no_fmt())
            .minor_ticks(MinorTicks::positions([0.001, 0.01, 0.1, 0.1, 2.])?.format(no_fmt())),
    );
    let exact_log = Axis::bottom((0.01, 1.))?
        .major(MajorTicks::exact([
            AxisTick::new(0.01, "0.01"),
            AxisTick::new(1., "1"),
        ]))
        .options(
            AxisOptions::new()
                .scale(AxisScale::Log10)
                .label("Title")
                .minor_ticks(MinorTicks::positions([0.1])?.format(no_fmt())),
        );
    let mult_gen = TickGeneration::multiplicative(1., 2., TickRequirement::Fixed)?;
    let mult_axis = Axis::bottom((1., 16.))?
        .options(
            AxisOptions::new()
                .breaks([AxisInterval::open(3., 5.)?])?
                .generation(mult_gen)
                .format(no_fmt()),
        )
        .show_labels(false);

    let half = [PositionComponent::fraction(0.5)?];
    let frame = Canvas::split(half, half)?
        .size(520, 260)
        .panel(0, 0, Ticks::major(&log_axis).show_labels(false))?
        .panel(0, 1, Ticks::minor(&log_axis))?
        .panel(1, 0, mult_axis)?
        .panel(1, 1, exact_log)?
        .render_for_picking()?;
    assert!(frame.elements().is_empty());

    let out = frame.output();
    let spine = |i: usize| rulers(out.layout_report().unwrap())[i].children()[0].allocated();
    let (s0, s2) = (spine(0), spine(2));
    let major = panel_tick_hit(
        &frame,
        (0, 0),
        (s0.left() + s0.width() * 0.25, s0.top() + 2.5),
        1.5,
    )?;
    assert!(!major.is_minor() && major.axis() == &AxisRef::X && major.source_index() == 2);
    assert!(major.value().is_none() && major.category_key().is_none());
    assert!(matches!(
        major.numeric_operand(),
        Some(NumericOperand::PowerOfTen { exponent }) if exponent.to_bits() == f64::to_bits(-1.5)
    ));

    for (panel, slot, s) in [((0, 1), 2, spine(1)), ((1, 1), 0, spine(3))] {
        let pt = (s.left() + s.width() * 0.5, s.top() + 2.);
        let minor = panel_tick_hit(&frame, panel, pt, 1.5)?;
        assert!(minor.is_minor() && minor.axis() == &AxisRef::X && minor.source_index() == slot);
        assert_eq!(minor.value(), Some(&AxisValue::Numeric(0.1)));
        assert!(matches!(
            minor.numeric_operand(),
            Some(NumericOperand::Binary64(v)) if v.to_bits() == f64::to_bits(0.1)
        ));
    }

    let mult = panel_tick_hit(
        &frame,
        (1, 0),
        (s2.left() + s2.width(), s2.top() + 2.5),
        1.5,
    )?;
    assert!(!mult.is_minor() && mult.source_index() == 3 && mult.value().is_none());
    assert!(matches!(
        mult.numeric_operand(),
        Some(NumericOperand::Multiplicative { anchor, ratio, index })
            if anchor.to_bits() == f64::to_bits(1.)
                && ratio.to_bits() == f64::to_bits(2.)
                && index == "4"
    ));
    let title = out
        .text_metrics_in(&(1, 1).into(), TextTarget::axis_title(AxisRef::X))?
        .page_ink_bounds()
        .unwrap();
    let title_pt = (
        title.left() + title.width() * 0.5,
        title.top() + title.height() * 0.5,
    );
    for chrome in [(s2.left() + s2.width() * 0.5, s2.top()), title_pt] {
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
        let mk = |d: i128| {
            Timestamp::from_unix_ns(1_730_611_800_000_000_000 + d)?.with_zone(Some(ny_cb.clone()))
        };
        Ok(TimeTickPositions::Instants(vec![mk(0)?, mk(2)?, mk(4)?]))
    })
    .format(TimeFormat::concise());
    let axis = Axis::top(AxisWindow::time(at(0)?, at(4)?)?)?
        .options(AxisOptions::new().time_generation(ticks));
    let frame = Canvas::grid(2, 1)?
        .size(800, 260)
        .panel(0, 0, Ticks::major(&axis).show_labels(false))?
        .panel(1, 0, axis.show_ticks(false))?
        .render_for_picking()?;
    let out = frame.output();
    assert!(out
        .text_metrics_in(&(0, 0).into(), TextTarget::time_context(AxisRef::X))
        .is_err());

    let panels = rulers(out.layout_report()?);
    let band_spine = panels[0].children()[0].allocated();
    let mark = single_tick_hit(
        &frame,
        (
            band_spine.left() + band_spine.width() * 0.5,
            band_spine.top() - 2.5,
        ),
        1.5,
    )?;
    assert!(!mark.is_minor() && mark.source_index() == 1);
    assert_eq!(mark.value(), Some(&AxisValue::Instant(expected.clone())));
    assert!(mark.numeric_operand().is_none() && mark.category_key().is_none());

    let center = |target| {
        let ink = out
            .text_metrics_in(&(1, 0).into(), target)
            .unwrap()
            .page_ink_bounds()
            .unwrap();
        (
            ink.left() + ink.width() * 0.5,
            ink.top() + ink.height() * 0.5,
        )
    };
    let label_only = panel_tick_hit(
        &frame,
        (1, 0),
        center(TextTarget::tick_label(AxisRef::X, 1)),
        2.,
    )?;
    assert_eq!(label_only, mark);
    let note_hits = frame.hit_test_with_radius(center(TextTarget::time_context(AxisRef::X)), 2.)?;
    assert_eq!(note_hits.len(), 1);
    assert_eq!(note_hits[0].panel(), &PanelPath::root().panel(1, 0));
    assert!(note_hits[0].guide().is_none() && note_hits[0].element().is_some());
    Ok(())
}

fn panel_node(report: &LayoutReport, row: usize, col: usize) -> &LayoutNode {
    rulers(report)
        .iter()
        .find(|n| n.owner() == &PanelPath::root().panel(row, col))
        .unwrap()
}

fn horizontal_spine_ticks(svg: &[u8], spine_top: f64) -> Vec<f64> {
    let doc = roxmltree::Document::parse(std::str::from_utf8(svg).unwrap()).unwrap();
    let mut xs = Vec::new();
    for node in doc.descendants() {
        let Some(points) = node.attribute("points") else {
            continue;
        };
        let mut pts = points.split_whitespace().filter_map(|p| {
            let mut it = p.split(',');
            Some((
                it.next()?.parse::<f64>().ok()?,
                it.next()?.parse::<f64>().ok()?,
            ))
        });
        let (Some((x0, y0)), Some((x1, y1)), None) = (pts.next(), pts.next(), pts.next()) else {
            continue;
        };
        if (x0 - x1).abs() <= 1e-6 && (y0 - spine_top).abs() <= 1.0 && y1 > y0 + 0.5 {
            xs.push(x0);
        }
    }
    xs
}

fn collect_panel_ticks(
    frame: &lichtung_plot::elements::PickFrame,
    panel: (usize, usize),
    points: &[(f64, f64)],
    radius: f64,
) -> Result<Vec<lichtung_plot::guides::AxisTickHit>> {
    let mut out = Vec::new();
    for &pt in points {
        for hit in frame.hit_test_with_radius(pt, radius)? {
            if hit.panel() == &PanelPath::root().panel(panel.0, panel.1) {
                if let Some(lichtung_plot::guides::GuideHit::AxisTick(tick)) = hit.guide() {
                    out.push(tick.clone());
                }
            }
        }
    }
    Ok(out)
}

#[test]
fn borrowed_axis_reprojects_forward_named_span_replaces_and_preserves_frozen_output() -> Result<()>
{
    use lichtung_plot::{
        layout::{InkExtent, PositionComponent, TextPanel},
        NumericValues, Plot,
    };

    assert!(Axis::bottom((0., 10.))?.get_source().is_none());
    let borrowed = Axis::from_panel("hero", AxisRef::X);
    assert_eq!(
        borrowed.get_source(),
        Some((&PanelPath::from("hero"), &AxisRef::X))
    );
    let labels_only = Axis::from_panel((0, 0), AxisRef::X)
        .show_title(false)
        .show_spine(false)
        .show_ticks(false);

    let plot = Plot::scatter(
        NumericValues::new("x", [0., 2., 10.]),
        NumericValues::new("y", [1., 3., 2.]),
    )
    .x_limits(0., 10.)
    .x_reversed(true)
    .x_label("Time (s)")
    .x_ticks(vec![
        (0., Text::new("zero")),
        (2., Text::math("x^2").alt_text("square")),
        (10., Text::new("ten")),
    ]);

    let mut page = Canvas::split(
        [PositionComponent::fraction(0.45)?],
        [PositionComponent::fraction(0.55)?],
    )?
    .size(1100, 340)
    .panel(1, 0, &borrowed)?
    .panel(1, 1, &labels_only)?
    .panel_span(0, 0, 1, 2, plot)?
    .name_panel(0, 0, "hero")?;

    let out1 = page.render()?;
    let report1 = out1.layout_report()?;
    let plot_area = rulers(report1)[0]
        .children()
        .iter()
        .find(|n| n.role() == LayoutRole::PlotArea)
        .unwrap()
        .allocated();
    let borrowed_panel = panel_node(report1, 1, 0);
    assert_eq!(borrowed_panel.role(), LayoutRole::AxisPanel);
    let spine = borrowed_panel.children()[0].allocated();
    assert!(spine.width() < plot_area.width() * 0.6);
    assert_eq!(
        panel_node(report1, 1, 1).children()[0].ink(),
        InkExtent::Empty
    );

    let svg1 = out1.encode(Format::svg().preserve_text(true))?;
    let ticks1 = horizontal_spine_ticks(&svg1, spine.top());
    assert_eq!(ticks1.len(), 3);
    for (pixel, fraction) in ticks1.iter().zip([1.0, 0.8, 0.0]) {
        assert!((pixel - (spine.left() + fraction * spine.width())).abs() <= 1. / 1024.);
    }
    assert!(std::str::from_utf8(&svg1)
        .unwrap()
        .contains("aria-label=\"square\""));
    assert!(out1
        .text_metrics_in(&PanelPath::from("hero"), TextTarget::axis_title(AxisRef::X))
        .is_ok());
    assert!(out1
        .text_metrics_in(&(1, 0).into(), TextTarget::axis_title(AxisRef::X))
        .is_ok());
    assert!(out1
        .text_metrics_in(&(1, 1).into(), TextTarget::axis_title(AxisRef::X))
        .is_err());
    assert!(out1
        .text_metrics_in(&(1, 1).into(), TextTarget::tick_label(AxisRef::X, 1))
        .is_ok());
    out1.encode(Format::png())?;

    let updated = Plot::scatter(
        NumericValues::new("x", [0., 2., 10.]),
        NumericValues::new("y", [1., 2., 3.]),
    )
    .x_limits(0., 10.)
    .x_label("Updated")
    .x_ticks(vec![
        (0., Text::new("zero")),
        (2., Text::new("two")),
        (10., Text::new("ten")),
    ]);
    page.place_panel_named("hero", updated, true)?;
    let out2 = page.render()?;
    let spine2 = panel_node(out2.layout_report()?, 1, 0).children()[0].allocated();
    let svg2 = out2.encode(Format::svg().preserve_text(true))?;
    for (pixel, fraction) in horizontal_spine_ticks(&svg2, spine2.top())
        .iter()
        .zip([0.0, 0.2, 1.0])
    {
        assert!((pixel - (spine2.left() + fraction * spine2.width())).abs() <= 1. / 1024.);
    }
    assert_eq!(out1.encode(Format::svg().preserve_text(true))?, svg1);

    page.place_panel_named("hero", TextPanel::new("Note", "not a plot")?, true)?;
    assert!(page.render().is_err());
    assert!(out1.encode(Format::png()).is_ok());
    Ok(())
}

type CountedPlots = (
    lichtung_plot::Plot<lichtung_plot::kind::Scatter>,
    lichtung_plot::Plot<lichtung_plot::kind::Scatter>,
    [std::sync::Arc<std::sync::atomic::AtomicUsize>; 3],
);

fn build_counted_borrowed_plots() -> Result<CountedPlots> {
    use lichtung_plot::{
        coordinates::{AxisScale, MinorTicks, TickPositions, TickRequirement},
        formatting::{NumericLabels, NumericOperand, NumericUnit, NumericUnitPlacement},
        NumericFormat, NumericValues, Plot,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let counters = [
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
    ];
    let [loc_c, fmt_c, minor_c] = counters.clone();
    let no_fmt = NumericFormat::default().set_function(|_| panic!("inactive minor formatter"));
    let shared_unit_fmt = NumericFormat::default()
        .unit(Some(NumericUnit::new("m", NumericUnitPlacement::Shared)))?
        .set_function(move |ctx| {
            assert_eq!(ctx.owner().canvas_cell(), Some((0, 0)));
            fmt_c.fetch_add(1, Ordering::Relaxed);
            Ok(NumericLabels::new(
                ctx.values()
                    .iter()
                    .map(|v| match v.operand() {
                        NumericOperand::PowerOfTen { exponent } => format!("{exponent}"),
                        NumericOperand::Binary64(x) => format!("{x}"),
                        _ => "x".into(),
                    })
                    .collect(),
            ))
        });
    let plot_log = Plot::scatter(
        NumericValues::new("x", [0.02, 0.5]),
        NumericValues::new("y", [1., 2.]),
    )
    .x_limits(0.01, 1.)
    .x_scale(AxisScale::Log10)
    .x_tick_generation(TickGeneration::function(move |ctx| {
        assert_eq!(ctx.owner().canvas_cell(), Some((0, 0)));
        loc_c.fetch_add(1, Ordering::Relaxed);
        Ok(TickPositions::Log10Exponents(vec![-3., -2., -1.5, 0., 1.]))
    }))
    .x_tick_format(shared_unit_fmt)
    .x_minor_ticks(MinorTicks::positions([0.001, 0.01, 0.1, 0.1, 2.])?.format(Some(no_fmt)));

    let minor_fmt = NumericFormat::default().set_function(move |ctx| {
        assert_eq!(ctx.owner().canvas_cell(), Some((0, 1)));
        minor_c.fetch_add(1, Ordering::Relaxed);
        Ok(NumericLabels::new(
            ctx.values().iter().map(|_| "m1".to_owned()).collect(),
        ))
    });
    let plot_mult = Plot::scatter(
        NumericValues::new("x", [2., 14.]),
        NumericValues::new("y", [0., 100.]),
    )
    .x_limits(1., 16.)
    .x_breaks([AxisInterval::open(3., 12.)?])?
    .x_tick_generation(TickGeneration::multiplicative(
        1.,
        2.,
        TickRequirement::Fixed,
    )?)
    .x_minor_ticks(
        MinorTicks::positions([1.5])?
            .show_labels(true)
            .format(Some(minor_fmt)),
    );
    Ok((plot_log, plot_mult, counters))
}

#[test]
fn borrowed_axis_reuses_callbacks_transforms_range_group_and_picks_losslessly() -> Result<()> {
    use lichtung_plot::{coordinates::Ticks, layout::PositionComponent};
    use std::sync::atomic::Ordering;

    let (plot_log, plot_mult, counters) = build_counted_borrowed_plots()?;
    let x_cuts = [
        PositionComponent::fraction(0.42)?,
        PositionComponent::fraction(0.84)?,
    ];
    let y_cuts = [
        PositionComponent::fraction(0.54)?,
        PositionComponent::fraction(0.77)?,
    ];
    Canvas::split(x_cuts, y_cuts)?
        .size(880, 460)
        .panel(0, 0, &plot_log)?
        .panel(0, 1, &plot_mult)?
        .range_group(AxisRef::Y, [(0, 0), (0, 1)])?
        .render()?;
    let base_counts = counters.each_ref().map(|c| c.swap(0, Ordering::Relaxed));
    assert!(base_counts.iter().all(|&n| n > 0));

    let log_ref = Axis::from_panel((0, 0), AxisRef::X);
    let mult_ref = Axis::from_panel((0, 1), AxisRef::X);
    let canvas = Canvas::split(x_cuts, y_cuts)?
        .size(880, 460)
        .panel(0, 0, &plot_log)?
        .panel(0, 1, &plot_mult)?
        .panel(0, 2, Axis::from_panel((0, 0), AxisRef::Y))?
        .panel(1, 0, &log_ref)?
        .panel(1, 1, Ticks::minor(&log_ref))?
        .panel(1, 2, Ticks::minor(&mult_ref).show_labels(true))?
        .panel(2, 0, Ticks::major(&log_ref).show_labels(false))?
        .panel(2, 1, mult_ref.show_labels(false))?
        .range_group(AxisRef::Y, [(0, 0), (0, 1)])?;

    let frame = canvas.render_for_picking()?;
    assert_eq!(
        counters.each_ref().map(|c| c.load(Ordering::Relaxed)),
        base_counts
    );
    assert_borrowed_tick_hits(&frame)?;
    canvas.render()?;
    Ok(())
}

fn assert_borrowed_tick_hits(frame: &lichtung_plot::elements::PickFrame) -> Result<()> {
    use lichtung_plot::{coordinates::AxisValue, formatting::NumericOperand, guides::AxisTickHit};

    let out = frame.output();
    let report = out.layout_report()?;
    assert!(out
        .text_metrics_in(&(1, 0).into(), TextTarget::axis_explanation(AxisRef::X))
        .is_ok());
    assert!(out
        .text_metrics_in(&(2, 0).into(), TextTarget::axis_explanation(AxisRef::X))
        .is_err());
    assert!(out
        .text_metrics_in(&(1, 2).into(), TextTarget::minor_tick_label(AxisRef::X, 0))
        .is_ok());
    assert!(out
        .text_metrics_in(&(2, 1).into(), TextTarget::minor_tick_label(AxisRef::X, 0))
        .is_err());

    for (row, col) in [(1, 0), (2, 0)] {
        let s = panel_node(report, row, col).children()[0].allocated();
        let major = panel_tick_hit(
            frame,
            (row, col),
            (s.left() + s.width() * 0.25, s.top() + 2.5),
            1.5,
        )?;
        assert!(!major.is_minor() && major.axis() == &AxisRef::X && major.source_index() == 2);
        assert!(major.value().is_none() && major.category_key().is_none());
        assert!(matches!(
            major.numeric_operand(),
            Some(NumericOperand::PowerOfTen { exponent }) if exponent.to_bits() == f64::to_bits(-1.5)
        ));
    }
    for (row, col) in [(1, 0), (1, 1)] {
        let s = panel_node(report, row, col).children()[0].allocated();
        let minor = panel_tick_hit(
            frame,
            (row, col),
            (s.left() + s.width() * 0.5, s.top() + 2.0),
            1.5,
        )?;
        assert!(minor.is_minor() && minor.axis() == &AxisRef::X && minor.source_index() == 2);
        assert_eq!(minor.value(), Some(&AxisValue::Numeric(0.1)));
        assert!(matches!(
            minor.numeric_operand(),
            Some(NumericOperand::Binary64(v)) if v.to_bits() == f64::to_bits(0.1)
        ));
    }

    let s_mult = panel_node(report, 2, 1).children()[0].allocated();
    let mult = panel_tick_hit(
        frame,
        (2, 1),
        (s_mult.left() + s_mult.width(), s_mult.top() + 2.5),
        1.5,
    )?;
    assert!(!mult.is_minor() && mult.source_index() == 2 && mult.value().is_none());
    assert!(matches!(
        mult.numeric_operand(),
        Some(NumericOperand::Multiplicative { anchor, ratio, index })
            if anchor.to_bits() == f64::to_bits(1.) && ratio.to_bits() == f64::to_bits(2.) && index == "4"
    ));
    let minor_pts: Vec<_> = (1..20)
        .map(|s| {
            (
                s_mult.left() + s_mult.width() * (f64::from(s) / 60.),
                s_mult.top() + 2.,
            )
        })
        .collect();
    let hidden_minor = collect_panel_ticks(frame, (2, 1), &minor_pts, 1.5)?
        .into_iter()
        .find(AxisTickHit::is_minor)
        .expect("formatted minor tick remains pickable when hidden");
    assert_eq!(hidden_minor.source_index(), 0);
    assert_eq!(hidden_minor.value(), Some(&AxisValue::Numeric(1.5)));

    let s_y = panel_node(report, 0, 2).children()[0].allocated();
    let y_pts: Vec<_> = (0..=40)
        .map(|s| {
            (
                s_y.left() - 2.5,
                s_y.top() + s_y.height() * (f64::from(s) / 40.),
            )
        })
        .collect();
    assert!(collect_panel_ticks(frame, (0, 2), &y_pts, 2.5)?
        .iter()
        .any(|t| matches!(t.value(), Some(AxisValue::Numeric(v)) if *v >= 80.)));
    Ok(())
}

#[test]
fn borrowed_axis_rejects_conflicts_and_invalid_paths() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisScale, MinorTicks},
        data::RawKey,
        layout::MarginalRegion,
        NumericFormat, NumericValues, Plot,
    };

    let scatter = Plot::scatter(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [0., 5.]),
    );
    let base = Axis::from_panel((0, 0), AxisRef::X);
    assert!(base.clone().category_order([RawKey::from("a")]).is_err());
    for bad in [
        base.clone()
            .major(MajorTicks::exact([AxisTick::new(0., "0")])),
        base.clone().options(AxisOptions::new().limits(0., 5.)?),
        base.clone().options(AxisOptions::new().window_auto()),
        base.clone()
            .options(AxisOptions::new().scale(AxisScale::Log10)),
        base.clone().options(AxisOptions::new().reversed(true)),
        base.clone()
            .options(AxisOptions::new().breaks([AxisInterval::open(2., 4.)?])?),
        base.clone()
            .options(AxisOptions::new().generation(TickGeneration::additive(2.)?)),
        base.clone()
            .options(AxisOptions::new().format(Some(NumericFormat::default()))),
        base.clone()
            .options(AxisOptions::new().minor_ticks(MinorTicks::subdivisions(2)?)),
        base.clone().options(AxisOptions::new().result_unit("m")),
    ] {
        assert!(Canvas::grid(2, 1)?
            .panel(0, 0, &scatter)?
            .panel(1, 0, bad)
            .is_err());
    }
    for path in [
        PanelPath::root(),
        PanelPath::from((0, 0)).marginal(MarginalRegion::Joint),
        PanelPath::from((0, 1)),
        PanelPath::from("missing"),
    ] {
        assert!(Canvas::grid(2, 2)?
            .panel(0, 0, &scatter)?
            .panel(1, 0, Axis::from_panel(path, AxisRef::X))?
            .render()
            .is_err());
    }
    assert!(Canvas::grid(2, 2)?
        .panel_span(0, 0, 1, 2, &scatter)?
        .panel(1, 0, Axis::from_panel((0, 1), AxisRef::X))?
        .render()
        .is_err());
    Ok(())
}

#[test]
fn borrowed_axis_rejects_unsupported_sources_and_recipes() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, Coordinates, Ticks},
        data::{Date, DateValues},
        layout::{PanelContent, TextPanel},
        plots::BarInput,
        recipe::CanvasRecipeScope,
        CategoryValues, Drawing, NumericValues, Plot, Theme,
    };

    let scatter = Plot::scatter(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [0., 5.]),
    );
    let base = Axis::from_panel((0, 0), AxisRef::X);
    for axis_ref in [AxisRef::secondary(AxisSide::Top, 0), AxisRef::floating("f")] {
        assert!(Canvas::grid(2, 1)?
            .panel(0, 0, &scatter)?
            .panel(1, 0, Axis::from_panel((0, 0), axis_ref))?
            .render()
            .is_err());
    }
    let bar = Plot::bar(
        CategoryValues::new("g", ["A", "B"])?,
        BarInput::estimates(NumericValues::new("v", [3., 7.])),
    );
    let unsupported_x: Vec<PanelContent> = vec![
        TextPanel::new("Title", "Body")?.into(),
        Plot::scatter(
            DateValues::new("d", [Date::new(2024, 1, 1)?, Date::new(2024, 1, 10)?])?,
            NumericValues::new("y", [1., 2.]),
        )
        .into(),
        (&bar).into(),
        Plot::marginal(
            NumericValues::new("x", [1., 2., 3.]),
            NumericValues::new("y", [2., 4., 3.]),
        )
        .into(),
        scatter
            .clone()
            .coordinates(Coordinates::affine([[1., 0.], [0., 1.]], [0., 0.], None)?)
            .into(),
        Drawing::new().into(),
    ];
    for source in unsupported_x {
        assert!(Canvas::grid(2, 1)?
            .panel(0, 0, source)?
            .panel(1, 0, &base)?
            .render()
            .is_err());
    }
    Canvas::grid(1, 2)?
        .panel(0, 0, &bar)?
        .panel(0, 1, Axis::from_panel((0, 0), AxisRef::Y))?
        .render()?;
    Canvas::grid(2, 1)?
        .panel(0, 0, scatter.clone().theme(Theme::nature()))?
        .panel(1, 0, &base)?
        .render()?;
    let hidden_minor = Ticks::minor(&base.clone().options(AxisOptions::new().visible(false)));
    assert!(Canvas::grid(2, 1)?
        .panel(0, 0, &scatter)?
        .panel(1, 0, hidden_minor)?
        .render()
        .is_err());

    let with_borrowed = Canvas::grid(2, 1)?
        .panel(0, 0, &scatter)?
        .panel(1, 0, &base)?;
    let with_band = Canvas::grid(2, 1)?
        .panel(0, 0, &scatter)?
        .panel(1, 0, Ticks::major(&base))?;
    for canvas in [&with_borrowed, &with_band] {
        for scope in [
            CanvasRecipeScope::Full,
            CanvasRecipeScope::Layout,
            CanvasRecipeScope::Style,
        ] {
            assert!(canvas.get_recipe_with_scope(scope).is_err());
        }
    }
    Ok(())
}
