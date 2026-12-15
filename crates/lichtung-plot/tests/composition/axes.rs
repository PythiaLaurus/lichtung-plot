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

#[test]
fn borrowed_axis_reuses_function_scale_across_bands() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisScale, AxisValue, MinorTicks, Ticks},
        layout::RectRef,
        NumericValues as N, Plot,
    };
    use std::sync::{Arc, Mutex};

    let ticks = vec![
        (1., Text::new("A")),
        (3.125, Text::new("B")),
        (7., Text::new("C")),
    ];
    let minors = MinorTicks::positions([2., 5.])?;
    let mut samples = Vec::new();
    for mode in 0..3 {
        let log = Arc::new(Mutex::new(Vec::new()));
        let cb = log.clone();
        let scale = AxisScale::function(
            move |x| {
                cb.lock().unwrap().push(x);
                Ok(x * x)
            },
            |s| Ok(s.sqrt()),
        );
        let plot = Plot::scatter(N::new("x", [1., 2., 7.]), N::new("y", [3., 1., 2.]))
            .x_limits(1., 7.)
            .x_scale(scale)
            .x_ticks(ticks.clone())
            .x_minor_ticks(minors.clone());
        let b = Axis::from_panel((0, 0), AxisRef::X);
        let l = Axis::bottom((1., 7.))?
            .major(MajorTicks::exact(ticks.clone()))
            .options(AxisOptions::new().minor_ticks(minors.clone()));
        let (left, right) = match mode {
            0 => (Ticks::major(&l), Ticks::minor(&l).show_labels(false)),
            1 => (Ticks::major(&b), Ticks::minor(&l).show_labels(false)),
            _ => (Ticks::major(&b), Ticks::minor(&b).show_labels(false)),
        };
        let frame = Canvas::grid(2, 2)?
            .size(1268, 840)
            .panel_span(0, 0, 1, 2, plot)?
            .panel(1, 0, left)?
            .panel(1, 1, right)?
            .render_for_picking()?;
        let report = frame.output().layout_report()?;
        let area = report.rect(&RectRef::plot_area((0, 0)))?;
        let calls = log.lock().unwrap();
        let at = |v: f64| {
            calls
                .iter()
                .filter(|&&x| x.to_bits() == v.to_bits())
                .count()
        };
        samples.push((area, calls.len(), at(3.125), at(5.)));
        drop(calls);
        if mode == 2 {
            let nodes = rulers(report);
            for (i, panel, frac, minor, val) in [
                (1, (1, 0), (3.125 * 3.125 - 1.) / 48., false, 3.125),
                (2, (1, 1), 24. / 48., true, 5.),
            ] {
                let s = nodes[i].children()[0].allocated();
                let pt = (s.left() + s.width() * frac, s.top() + 2.);
                let hit = panel_tick_hit(&frame, panel, pt, 1.5)?;
                assert_eq!((hit.is_minor(), hit.source_index()), (minor, 1));
                assert_eq!(hit.value(), Some(&AxisValue::Numeric(val)));
            }
        }
    }
    assert_eq!(samples[0], samples[1]);
    assert_eq!(samples[0], samples[2]);
    Ok(())
}

#[test]
fn borrowed_axis_reprojects_reversed_callbacks_slots_and_replaces() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisScale, AxisValue, MinorTicks, TickPositions, Ticks},
        formatting::{NumericLabels, NumericOperand, NumericUnit, NumericUnitPlacement},
        layout::{PositionComponent as P, RectRef},
        NumericFormat, NumericValues as N, Plot,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    let (loc_c, fmt_c) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (lc, fc) = (loc_c.clone(), fmt_c.clone());
    let no_fmt = NumericFormat::default().set_function(|_| panic!("hidden"));
    let minors = MinorTicks::positions([0.001, 0.01, 0.1, 0.1, 2.])?.format(Some(no_fmt));
    let fmt = NumericFormat::default()
        .unit(Some(NumericUnit::new("m", NumericUnitPlacement::Shared)))?
        .set_function(move |ctx| {
            fc.fetch_add(1, Relaxed);
            let n = ctx.values().len();
            Ok(NumericLabels::new(
                (0..n).map(|i| format!("t{i}")).collect(),
            ))
        });
    let make_plot = |rev| {
        let lc = lc.clone();
        Plot::scatter(N::new("x", [0.02, 0.5]), N::new("y", [1., 2.]))
            .x_limits(0.01, 1.)
            .x_scale(AxisScale::Log10)
            .x_reversed(rev)
            .x_tick_generation(TickGeneration::function(move |_| {
                lc.fetch_add(1, Relaxed);
                Ok(TickPositions::Log10Exponents(vec![-3., -2., -1.5, 0., 1.]))
            }))
            .x_tick_format(fmt.clone())
            .x_minor_ticks(minors.clone())
    };
    let (xc, yc) = ([P::fraction(0.45)?], [P::fraction(0.55)?]);
    let base_plot = make_plot(true);
    let base_area = Canvas::split(xc, yc)?
        .size(920, 360)
        .panel_span(0, 0, 1, 2, &base_plot)?
        .render()?
        .layout_report()?
        .rect(&RectRef::plot_area((0, 0)))?;
    let base_counts = [loc_c.swap(0, Relaxed), fmt_c.swap(0, Relaxed)];
    assert!(base_counts.iter().all(|&n| n > 0));

    let borrowed = Axis::from_panel("hero", AxisRef::X);
    let mut page = Canvas::split(xc, yc)?
        .size(920, 360)
        .panel(1, 0, &borrowed)?
        .panel(1, 1, Ticks::major(&borrowed).show_labels(false))?
        .panel_span(0, 0, 1, 2, &base_plot)?
        .name_panel(0, 0, "hero")?;
    let frame = page.render_for_picking()?;
    let out1 = frame.output();
    let report = out1.layout_report()?;
    assert_eq!(report.rect(&RectRef::plot_area((0, 0)))?, base_area);
    assert_eq!([loc_c.load(Relaxed), fmt_c.load(Relaxed)], base_counts);

    let nodes = rulers(report);
    let (s1, s2) = (
        nodes[1].children()[0].allocated(),
        nodes[2].children()[0].allocated(),
    );
    assert!(s1.width() < base_area.width() * 0.6);
    let exp = TextTarget::axis_explanation(AxisRef::X);
    assert!(out1.text_metrics_in(&(1, 0).into(), exp.clone()).is_ok());
    assert!(out1.text_metrics_in(&(1, 1).into(), exp).is_err());
    for (panel, s) in [((1, 0), s1), ((1, 1), s2)] {
        let pt = (s.left() + s.width() * 0.75, s.top() + 2.);
        let hit = panel_tick_hit(&frame, panel, pt, 1.5)?;
        assert!(!hit.is_minor() && hit.source_index() == 2 && hit.value().is_none());
        assert!(matches!(
            hit.numeric_operand(),
            Some(NumericOperand::PowerOfTen { exponent }) if exponent.to_bits() == f64::to_bits(-1.5)
        ));
    }
    let pt = (s1.left() + s1.width() * 0.5, s1.top() + 2.);
    let minor = panel_tick_hit(&frame, (1, 0), pt, 1.5)?;
    assert_eq!(
        (minor.is_minor(), minor.source_index(), minor.value()),
        (true, 2, Some(&AxisValue::Numeric(0.1)))
    );
    assert!(matches!(
        minor.numeric_operand(),
        Some(NumericOperand::Binary64(v)) if v.to_bits() == f64::to_bits(0.1)
    ));

    page.place_panel_named("hero", make_plot(false), true)?;
    let frame2 = page.render_for_picking()?;
    let s1b = rulers(frame2.output().layout_report()?)[1].children()[0].allocated();
    let unrev = panel_tick_hit(
        &frame2,
        (1, 0),
        (s1b.left() + s1b.width() * 0.25, s1b.top() + 2.),
        1.5,
    )?;
    assert!(!unrev.is_minor() && unrev.source_index() == 2 && out1.encode(Format::svg()).is_ok());
    Ok(())
}

#[test]
fn borrowed_time_axis_preserves_nanoseconds_zone_reverse_and_gridlines() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisValue, GridLines, TimeFormat, TimeTickPositions, TimeTicks},
        data::{TimeValues, TimeZone, Timestamp},
        layout::{InkExtent, PaintRole, PositionComponent as P, RectRef},
        NumericValues as N, Plot,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    let base_ns = 1_800_000_000_000_000_123_i128;
    let ny = TimeZone::iana("America/New_York")?;
    let at = |delta: i128| -> Result<Timestamp> {
        Timestamp::from_unix_ns(base_ns + delta)?.with_zone(Some(ny.clone()))
    };
    let loc_calls = Arc::new(AtomicUsize::new(0));
    let build = |attach: bool| -> Result<Canvas> {
        let lc = loc_calls.clone();
        let zone = ny.clone();
        let ticks = TimeTicks::function(move |_| {
            lc.fetch_add(1, Relaxed);
            let mk = |delta: i128| -> Result<Timestamp> {
                Timestamp::from_unix_ns(base_ns + delta)?.with_zone(Some(zone.clone()))
            };
            Ok(TimeTickPositions::Instants(vec![mk(2)?, mk(5)?, mk(8)?]))
        })
        .format(TimeFormat::concise());
        let source = Plot::scatter(
            TimeValues::unix_ns("t", [Some(base_ns), Some(base_ns + 10)])?,
            N::new("y", [0., 1.]),
        )
        .x_limits(at(0)?, at(10)?)
        .x_reversed(true)
        .x_label("Clock")
        .x_tick_generation(ticks);
        let xc = [P::fraction(0.45)?];
        let yc = [P::fraction(0.55)?];
        let mut page = Canvas::split(xc, yc)?
            .size(1600, 640)
            .panel_span(0, 0, 1, 2, source)?
            .name_panel(0, 0, "clock")?;
        if attach {
            let hidden_y = Axis::left((0., 10.))?.options(AxisOptions::new().visible(false));
            let target = Plot::scatter(N::new("a", [0., 10.]), N::new("b", [0., 10.]))
                .x_limits(0., 10.)
                .y_limits(0., 10.)
                .component(GridLines::major(&hidden_y))?
                .component(GridLines::major(&Axis::from_panel("clock", AxisRef::X)))?;
            page = page
                .panel(1, 0, Axis::from_panel("clock", AxisRef::X))?
                .panel(1, 1, target)?;
        }
        Ok(page)
    };

    build(false)?.render()?;
    let base_calls = loc_calls.swap(0, Relaxed);
    assert!(base_calls > 0);
    let frame = build(true)?.render_for_picking()?;
    assert_eq!(loc_calls.load(Relaxed), base_calls);
    let out = frame.output();
    let report = out.layout_report()?;
    let owner = PanelPath::from((1, 0));
    let panel = rulers(report)
        .iter()
        .find(|node| node.owner() == &owner)
        .unwrap();
    let spine = panel.children()[0].allocated();
    assert!(out
        .text_metrics_in(&owner, TextTarget::axis_title(AxisRef::X))
        .is_ok());
    assert!(out
        .text_metrics_in(&owner, TextTarget::time_context(AxisRef::X))
        .is_ok());
    for (fraction, index, delta) in [(0.8, 0, 2), (0.2, 2, 8)] {
        let hit = panel_tick_hit(
            &frame,
            (1, 0),
            (spine.left() + spine.width() * fraction, spine.top() + 2.),
            1.5,
        )?;
        assert!(!hit.is_minor() && hit.source_index() == index);
        assert_eq!(hit.value(), Some(&AxisValue::Instant(at(delta)?)));
        assert!(hit.numeric_operand().is_none() && hit.category_key().is_none());
    }
    let area = report.rect(&RectRef::plot_area((1, 1)))?;
    let batch = report
        .paint_order()
        .iter()
        .find(|b| b.role() == PaintRole::Grid && b.owner() == &PanelPath::from((1, 1)))
        .unwrap();
    assert!(batch.clips().contains(&area));
    let InkExtent::Bounds(ink) = batch.ink() else {
        panic!("grid ink must be bounded")
    };
    let line = |fraction: f64| area.left() + fraction * area.width();
    assert!((ink.left() - line(0.2)).abs() <= 1.);
    assert!((ink.left() + ink.width() - line(0.8)).abs() <= 1.);
    Ok(())
}

#[test]
fn borrowed_category_axis_preserves_raw_keys_order_sparse_labels_and_gridlines() -> Result<()> {
    use lichtung_plot::{
        coordinates::{CategoryLabelSelection, CategoryOrder, GridLines},
        data::{KeyValues, RawKey, RawKeyValues},
        elements::ViewTarget,
        layout::{InkExtent, PaintRole, PositionComponent as P, RectRef},
        plots::BarInput,
        CategoryValues, NumericValues as N, Plot,
    };

    let keys = [
        RawKey::from(true),
        RawKey::from(1),
        RawKey::from("1"),
        RawKey::from((true, 1)),
    ];
    let categories = CategoryValues::new("group", ["alpha", "beta", "gamma", "delta"])?
        .with_key_values(KeyValues::Raw(RawKeyValues::new("group", keys)?))?;
    let ordered = [
        RawKey::from("1"),
        RawKey::from(true),
        RawKey::from((true, 1)),
        RawKey::from(1),
    ];
    let bar = Plot::bar(
        categories,
        BarInput::estimates(N::new("v", [3., 7., 2., 5.])),
    )
    .category_order(CategoryOrder::explicit(["gamma", "alpha", "delta", "beta"]))
    .x_category_labels(CategoryLabelSelection::every(2)?)
    .axis_in(
        ViewTarget::each(),
        AxisRef::X,
        AxisOptions::new().reversed(true),
    )?;
    let hidden_y = Axis::left((0., 10.))?.options(AxisOptions::new().visible(false));
    let target = Plot::scatter(N::new("a", [0., 10.]), N::new("b", [0., 10.]))
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .component(GridLines::major(&hidden_y))?
        .component(GridLines::major(&Axis::from_panel("bars", AxisRef::X)))?;
    let xc = [P::fraction(0.45)?];
    let yc = [P::fraction(0.55)?];
    let frame = Canvas::split(xc, yc)?
        .size(1000, 500)
        .panel_span(0, 0, 1, 2, bar)?
        .name_panel(0, 0, "bars")?
        .panel(1, 0, Axis::from_panel("bars", AxisRef::X))?
        .panel(1, 1, target)?
        .render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let owner = PanelPath::from((1, 0));
    let panel = rulers(report)
        .iter()
        .find(|node| node.owner() == &owner)
        .unwrap();
    let spine = panel.children()[0].allocated();
    for (index, (key, fraction)) in ordered.iter().zip([0.875, 0.625, 0.375, 0.125]).enumerate() {
        let label = out.text_metrics_in(&owner, TextTarget::tick_label(AxisRef::X, index))?;
        assert_eq!(label.visible_bounds().is_some(), index % 2 == 0);
        let hit = panel_tick_hit(
            &frame,
            (1, 0),
            (spine.left() + spine.width() * fraction, spine.top() + 2.),
            1.5,
        )?;
        assert!(!hit.is_minor() && hit.source_index() == index);
        assert_eq!(hit.category_key(), Some(key));
        assert!(hit.value().is_none() && hit.numeric_operand().is_none());
    }
    let area = report.rect(&RectRef::plot_area((1, 1)))?;
    let batch = report
        .paint_order()
        .iter()
        .find(|b| b.role() == PaintRole::Grid && b.owner() == &PanelPath::from((1, 1)))
        .unwrap();
    assert!(batch.clips().contains(&area));
    let InkExtent::Bounds(ink) = batch.ink() else {
        panic!("grid ink must be bounded")
    };
    let line = |fraction: f64| area.left() + fraction * area.width();
    assert!((ink.left() - line(0.125)).abs() <= 1.);
    assert!((ink.left() + ink.width() - line(0.875)).abs() <= 1.);
    Ok(())
}

#[test]
fn borrowed_axis_rejects_conflicts_and_covered_cells() -> Result<()> {
    use lichtung_plot::{plots::BarInput, CategoryValues, NumericValues as N, Plot};

    let bar = Plot::bar(
        CategoryValues::new("g", ["A", "B"])?,
        BarInput::estimates(N::new("v", [3., 7.])),
    );
    let ax = Axis::from_panel((0, 0), AxisRef::X);
    let conflict = ax.clone().options(AxisOptions::new().reversed(true));
    assert!(Canvas::grid(2, 1)?
        .panel(0, 0, &bar)?
        .panel(1, 0, conflict)
        .is_err());
    assert!(Canvas::grid(2, 2)?
        .panel_span(0, 0, 1, 2, &bar)?
        .panel(1, 0, Axis::from_panel((0, 1), AxisRef::Y))?
        .render()
        .is_err());
    Canvas::grid(1, 2)?
        .panel(0, 0, &bar)?
        .panel(0, 1, Axis::from_panel((0, 0), AxisRef::Y))?
        .render()?;
    Ok(())
}

fn grid_canvas(
    attach: bool,
    counts: &std::sync::Arc<[std::sync::atomic::AtomicUsize; 3]>,
) -> Result<Canvas> {
    use lichtung_plot::{
        coordinates::{AxisScale, GridLines, MinorTicks, TickPositions},
        layout::PositionComponent as P,
        NumericFormat, NumericValues as N, Plot,
    };
    use std::sync::atomic::Ordering::Relaxed;
    let no_fmt = || NumericFormat::default().set_function(|_| panic!("grid formatter called"));
    let c0 = counts.clone();
    let c1 = counts.clone();
    let c2 = counts.clone();
    let mut src = Plot::scatter(N::new("x", [0., 10.]), N::new("y", [0., 10.]))
        .x_limits(0., 10.)
        .x_scale(AxisScale::function(
            move |x| {
                c0[0].fetch_add(1, Relaxed);
                Ok(x * x)
            },
            |s| Ok(s.sqrt()),
        ))
        .x_reversed(true)
        .x_tick_generation(TickGeneration::function(move |_| {
            c1[1].fetch_add(1, Relaxed);
            Ok(TickPositions::Data(vec![1., 5.]))
        }))
        .x_minor_ticks(MinorTicks::positions([3., 9.])?.format(Some(no_fmt())));
    let ind = Axis::bottom((0., 20.))?.options(
        AxisOptions::new()
            .generation(TickGeneration::function(move |_| {
                c2[2].fetch_add(1, Relaxed);
                Ok(TickPositions::Data(vec![10., 12., 14.]))
            }))
            .format(Some(no_fmt()))
            .minor_ticks(MinorTicks::positions([11., 13.])?.format(Some(no_fmt()))),
    );
    let mut dst = Plot::scatter(N::new("a", [0., 10.]), N::new("b", [0., 10.]))
        .x_limits(0., 10.)
        .y_limits(0., 10.);
    if attach {
        let hidden_y = Axis::left((0., 10.))?.options(AxisOptions::new().visible(false));
        let sx = Axis::from_panel("src", AxisRef::X);
        dst = dst
            .component(GridLines::major(&hidden_y))?
            .component(GridLines::major(&sx))?
            .component(GridLines::minor(&sx))?;
        src = src
            .component(GridLines::major(&hidden_y))?
            .component(GridLines::minor(&Axis::from_panel("src", AxisRef::X)))?
            .component(GridLines::major(&ind))?
            .component(GridLines::minor(&ind))?
            .component(GridLines::major(&ind))?;
    }
    Canvas::split([P::fraction(0.35)?], [])?
        .size(900, 320)
        .panel(0, 0, dst)?
        .panel(0, 1, src)?
        .name_panel(0, 1, "src")
}

#[test]
fn canvas_grid_lines_reuse_callbacks_and_self_borrow() -> Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };
    let counts = Arc::new([0; 3].map(|_| AtomicUsize::new(0)));
    grid_canvas(false, &counts)?.render()?;
    let base = counts.each_ref().map(|a| a.swap(0, Relaxed));
    assert!(base[0] > 0 && base[1] > 0 && base[2] == 0);
    grid_canvas(true, &counts)?
        .render_for_picking()?
        .output()
        .layout_report()?;
    let after = counts.each_ref().map(|a| a.load(Relaxed));
    assert_eq!(after[..2], base[..2]);
    assert_eq!(after[2], 1);
    Ok(())
}

#[test]
fn canvas_grid_lines_borrow_reprojects_and_clips() -> Result<()> {
    use lichtung_plot::layout::{InkExtent, PaintRole, Rect, RectRef};
    use std::sync::{atomic::AtomicUsize, Arc};
    let counts = Arc::new([0; 3].map(|_| AtomicUsize::new(0)));
    let frame = grid_canvas(true, &counts)?.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let area = report.rect(&RectRef::plot_area((0, 0)))?;
    let order = report.paint_order();
    let owner = PanelPath::from((0, 0));
    let pos = |role| {
        order
            .iter()
            .position(|b| b.role() == role && b.owner() == &owner)
            .unwrap()
    };
    assert!(pos(PaintRole::PanelSurface) < pos(PaintRole::Grid));
    assert!(pos(PaintRole::Grid) < pos(PaintRole::Primary));
    let batch = &order[pos(PaintRole::Grid)];
    assert!(batch.clips().contains(&area));
    let InkExtent::Bounds(ink) = batch.ink() else {
        panic!("grid ink must be bounded")
    };
    let at = |area: Rect, value: f64| area.left() + (1. - value * value / 100.) * area.width();
    assert!((ink.left() - at(area, 9.)).abs() <= 1.);
    assert!((ink.left() + ink.width() - at(area, 1.)).abs() <= 1.);
    let src_area = report.rect(&RectRef::plot_area((0, 1)))?;
    let src_batch = order
        .iter()
        .find(|b| b.role() == PaintRole::Grid && b.owner() == &PanelPath::from((0, 1)))
        .unwrap();
    let InkExtent::Bounds(src_ink) = src_batch.ink() else {
        panic!("source grid ink must be bounded")
    };
    assert!((src_ink.left() - at(src_area, 9.)).abs() <= 1.);
    assert!((src_ink.left() + src_ink.width() - at(src_area, 3.)).abs() <= 1.);
    let mid = (
        area.left() + area.width() / 2.,
        area.top() + area.height() / 2.,
    );
    assert!(frame.hit_test_with_radius(mid, 1.5)?.is_empty());
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "exercises converted secondary text, picks, callbacks, gridlines and replacement without a test matrix"
)]
fn borrowed_converted_secondary_axis_keeps_secondary_values_and_callbacks() -> Result<()> {
    use lichtung_plot::{
        coordinates::{
            AxisSide, AxisValue, GridLines, MinorTicks, SecondaryAxis, TickPositions, Ticks,
            UnitTransform,
        },
        formatting::{NumericLabels, NumericOperand},
        layout::{PaintRole, PositionComponent as P, RectRef},
        NumericFormat, NumericValues as N, Plot,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    let calls = Arc::new([0; 5].map(|_| AtomicUsize::new(0)));
    let (fwd, inv, loc, fmt, mfmt) = (
        calls.clone(),
        calls.clone(),
        calls.clone(),
        calls.clone(),
        calls.clone(),
    );
    let transform = UnitTransform::function(
        move |x| {
            fwd[0].fetch_add(1, Relaxed);
            Ok(20.0 - 2.0 * x)
        },
        move |s| {
            inv[1].fetch_add(1, Relaxed);
            Ok((20.0 - s) / 2.0)
        },
    );
    let format = NumericFormat::default().set_function(move |ctx| {
        fmt[3].fetch_add(1, Relaxed);
        let labels = ctx
            .values()
            .iter()
            .map(|value| match value.operand() {
                NumericOperand::Binary64(x) => format!("S{}", x + 0.0),
                _ => panic!("converted secondary formatter must keep secondary binary64 operands"),
            })
            .collect();
        Ok(NumericLabels::new(labels).explanation("secondary units"))
    });
    let minor_format = NumericFormat::default().set_function(move |ctx| {
        mfmt[4].fetch_add(1, Relaxed);
        let labels = ctx
            .values()
            .iter()
            .map(|value| match value.operand() {
                NumericOperand::Binary64(x) => format!("m{}", x + 0.0),
                _ => panic!("converted minor formatter must keep secondary binary64 operands"),
            })
            .collect();
        Ok(NumericLabels::new(labels).explanation("minor secondary units"))
    });
    let generation = TickGeneration::function(move |_| {
        loc[2].fetch_add(1, Relaxed);
        Ok(TickPositions::Data(vec![0.0, 4.0, 8.0, 12.0, 16.0, 20.0]))
    });
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let right = AxisRef::secondary(AxisSide::Right, 0);
    let source = Plot::scatter(N::new("x", [0., 10.]), N::new("y", [1., 10.]))
        .x_limits(0., 10.)
        .y_limits(1., 10.)
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Top, transform)?
                .label("Converted")
                .generation(generation)
                .format(Some(format))
                .minor_ticks(
                    MinorTicks::positions([2., 6., 10., 14., 18.])?
                        .show_labels(true)
                        .format(Some(minor_format)),
                ),
        )?
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Right, UnitTransform::reciprocal(10.0)?)?
                .label("Reciprocal")
                .ticks(vec![AxisTick::new(1.0, "R1"), AxisTick::new(5.0, "R5")]),
        )?;
    let self_major = GridLines::major(&Axis::from_panel((0, 0), top.clone()));
    let self_minor = GridLines::minor(&Axis::from_panel((0, 0), top.clone()));
    let source_with_grids = source
        .clone()
        .component(self_major)?
        .component(self_minor)?;

    // Establish the supplier callback count without any external borrowers.
    let xc = [P::fraction(0.5)?];
    let yc = [P::fraction(1.0 / 3.0)?, P::fraction(2.0 / 3.0)?];
    let base = Canvas::split(xc, yc)?
        .size(1200, 900)
        .panel_span(0, 0, 1, 2, &source)?
        .render()?;
    base.layout_report()?;
    let baseline = calls.each_ref().map(|counter| counter.swap(0, Relaxed));
    assert!(baseline.iter().all(|&n| n > 0));

    let borrowed = Axis::from_panel("src", top.clone());
    let band = Ticks::minor(&borrowed).show_labels(true);
    let target = Plot::scatter(N::new("a", [0., 2.]), N::new("b", [0., 1.]))
        .x_limits(0., 10.)
        .y_limits(0., 1.)
        .component(GridLines::major(&Axis::from_panel("src", top.clone())))?
        .component(GridLines::minor(&Axis::from_panel("src", top.clone())))?;
    let right_axis = Axis::from_panel("src", right.clone());
    let mut page = Canvas::split(xc, yc)?
        .size(1200, 900)
        .panel_span(0, 0, 1, 2, &source_with_grids)?
        .panel(1, 0, &borrowed)?
        .panel(1, 1, band)?
        .panel(2, 0, target)?
        .panel(2, 1, right_axis)?
        .name_panel(0, 0, "src")?;
    let frame = page.render_for_picking()?;
    let after = calls.each_ref().map(|counter| counter.load(Relaxed));
    assert_eq!(
        after, baseline,
        "borrowing must not rerun supplier callbacks"
    );

    let out = frame.output();
    let report = out.layout_report()?;
    let dest = PanelPath::from((1, 0));
    for target in [
        TextTarget::axis_title(top.clone()),
        TextTarget::axis_explanation(top.clone()),
        TextTarget::tick_label(top.clone(), 1),
        TextTarget::minor_tick_label(top.clone(), 1),
        TextTarget::minor_tick_explanation(top.clone()),
    ] {
        assert!(
            out.text_metrics_in(&dest, target.clone()).is_ok(),
            "{target:?}"
        );
    }
    assert!(out
        .text_metrics_in(&dest, TextTarget::axis_title(AxisRef::X))
        .is_err());
    let label = out
        .text_metrics_in(&dest, TextTarget::tick_label(top.clone(), 1))?
        .page_ink_bounds()
        .unwrap();
    let hit = panel_tick_hit(
        &frame,
        (1, 0),
        (
            label.left() + label.width() * 0.5,
            label.top() + label.height() * 0.5,
        ),
        2.0,
    )?;
    assert_eq!(hit.axis(), &top);
    assert!(!hit.is_minor() && hit.source_index() == 1);
    assert_eq!(hit.value(), Some(&AxisValue::Numeric(4.0)));
    assert!(matches!(
        hit.numeric_operand(),
        Some(NumericOperand::Binary64(v)) if v.to_bits() == f64::to_bits(4.0)
    ));

    let minor_band = PanelPath::from((1, 1));
    for target in [
        TextTarget::minor_tick_label(top.clone(), 1),
        TextTarget::minor_tick_explanation(top.clone()),
    ] {
        assert!(
            out.text_metrics_in(&minor_band, target.clone()).is_ok(),
            "{target:?}"
        );
    }
    let minor_ink = out
        .text_metrics_in(&minor_band, TextTarget::minor_tick_label(top.clone(), 1))?
        .page_ink_bounds()
        .unwrap();
    let minor_hit = panel_tick_hit(
        &frame,
        (1, 1),
        (
            minor_ink.left() + minor_ink.width() * 0.5,
            minor_ink.top() + minor_ink.height() * 0.5,
        ),
        2.0,
    )?;
    assert!(minor_hit.is_minor() && minor_hit.axis() == &top && minor_hit.source_index() == 1);
    assert_eq!(minor_hit.value(), Some(&AxisValue::Numeric(6.0)));

    let right_dest = PanelPath::from((2, 1));
    assert!(out
        .text_metrics_in(&right_dest, TextTarget::axis_title(right.clone()))
        .is_ok());
    let right_ink = out
        .text_metrics_in(&right_dest, TextTarget::tick_label(right.clone(), 1))?
        .page_ink_bounds()
        .unwrap();
    let right_hit = panel_tick_hit(
        &frame,
        (2, 1),
        (
            right_ink.left() + right_ink.width() * 0.5,
            right_ink.top() + right_ink.height() * 0.5,
        ),
        4.0,
    )?;
    assert_eq!(right_hit.axis(), &right);
    assert_eq!(right_hit.source_index(), 1);
    assert_eq!(right_hit.value(), Some(&AxisValue::Numeric(5.0)));

    let area = report.rect(&RectRef::plot_area((2, 0)))?;
    let order = report.paint_order();
    assert!(order.iter().any(|batch| batch.role() == PaintRole::Grid
        && batch.owner() == &PanelPath::from((2, 0))
        && batch.clips().contains(&area)));
    assert!(out
        .text_metrics_in(&dest, TextTarget::tick_label(top.clone(), 0))?
        .visible_bounds()
        .is_some());
    let svg = out.encode(Format::svg().preserve_text(true))?;
    assert!(String::from_utf8_lossy(&svg).contains("S4"));

    // Replacing the named supplier re-resolves both the axis and its secondary values.
    page.place_panel_named(
        "src",
        Plot::scatter(N::new("x", [0., 10.]), N::new("y", [1., 10.]))
            .x_limits(0., 10.)
            .y_limits(1., 10.)
            .secondary_axis(
                SecondaryAxis::converted(AxisSide::Top, UnitTransform::affine(-2.0, 20.0)?)?
                    .label("Replaced")
                    .ticks(vec![AxisTick::new(2.0, "N2"), AxisTick::new(10.0, "N10")])
                    .minor_ticks(MinorTicks::positions([4., 8.])?),
            )?
            .secondary_axis(
                SecondaryAxis::converted(AxisSide::Right, UnitTransform::reciprocal(10.0)?)?
                    .label("Replaced Reciprocal")
                    .ticks(vec![AxisTick::new(1.0, "R1"), AxisTick::new(5.0, "R5")]),
            )?,
        true,
    )?;
    let replaced = page.render()?;
    replaced.layout_report()?;
    assert!(replaced
        .text_metrics_in(&dest, TextTarget::axis_title(top.clone()))
        .is_ok());
    assert!(replaced
        .text_metrics_in(&dest, TextTarget::tick_label(top, 1))
        .is_ok());
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "exercises independent secondary breaks, free paths, bands, picks and gridlines without a test matrix"
)]
fn borrowed_independent_secondary_reprojects_breaks_free_paths_and_gridlines() -> Result<()> {
    use lichtung_plot::{
        coordinates::{
            AxisScale, AxisSide, AxisValue, GridLines, MinorTicks, SecondaryAxis, TickPositions,
            Ticks,
        },
        layout::{InkExtent, LayoutRect, PaintRole, PositionComponent as P, RectRef},
        NumericValues as N, Plot,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    let calls = Arc::new([0; 3].map(|_| AtomicUsize::new(0)));
    let (scale_fwd, scale_inv, loc) = (calls.clone(), calls.clone(), calls.clone());
    let scale = AxisScale::function(
        move |x| {
            scale_fwd[0].fetch_add(1, Relaxed);
            Ok(x.sqrt())
        },
        move |scaled| {
            scale_inv[1].fetch_add(1, Relaxed);
            Ok(scaled * scaled)
        },
    );
    let generation = TickGeneration::function(move |_| {
        loc[2].fetch_add(1, Relaxed);
        Ok(TickPositions::Data(vec![1.0, 2500.0, 8000.0, 10000.0]))
    });
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let source = Plot::scatter(N::new("x", [0., 1.]), N::new("y", [0., 1.]))
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(1., 10000.)?
                .scale(scale)?
                .reversed(true)?
                .breaks([AxisInterval::open(1000., 4000.)?])?
                .label("Sqrt")
                .generation(generation)
                .minor_ticks(MinorTicks::positions([9., 49.])?.show_labels(true)),
        )?;
    let source_with_grids = source
        .clone()
        .component(GridLines::major(&Axis::from_panel("src", top.clone())))?
        .component(GridLines::minor(&Axis::from_panel("src", top.clone())))?;
    let xc = [P::fraction(0.5)?];
    let yc = [P::fraction(0.5)?];
    let source_rect = LayoutRect::fraction(0.03, 0.05, 0.44, 0.40)?;
    let target_rect = LayoutRect::fraction(0.53, 0.54, 0.44, 0.40)?;
    let base = Canvas::split(xc, yc)?
        .size(1200, 900)
        .panel_at(&source, ("src", source_rect))?
        .render()?;
    base.layout_report()?;
    let plain = calls.each_ref().map(|counter| counter.swap(0, Relaxed));
    assert!(plain.iter().all(|&n| n > 0));
    Canvas::split(xc, yc)?
        .size(1200, 900)
        .panel_at(&source_with_grids, ("src", source_rect))?
        .render()?;
    let baseline = calls.each_ref().map(|counter| counter.swap(0, Relaxed));
    assert!(baseline[0] <= plain[0] && baseline[1] <= plain[1] && baseline[2] == plain[2]);

    let borrowed = Axis::from_panel("src", top.clone());
    let major_band = Ticks::major(&borrowed).show_labels(true);
    let target = Plot::scatter(N::new("a", [0., 1.]), N::new("b", [0., 1.]))
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .component(GridLines::major(&Axis::from_panel("src", top.clone())))?
        .component(GridLines::minor(&Axis::from_panel("src", top.clone())))?;
    let mut page = Canvas::split(xc, yc)?
        .size(1200, 900)
        .panel(0, 1, &borrowed)?
        .panel(1, 0, major_band)?;
    let source_path = page.place_panel_at(&source_with_grids, ("src", source_rect))?;
    let target_path = page.place_panel_at(&target, ("target", target_rect))?;
    let frame = page.render_for_picking()?;
    let after = calls.each_ref().map(|counter| counter.load(Relaxed));
    assert_eq!(
        after, baseline,
        "secondary borrowing must not rerun scale or locator callbacks"
    );

    let out = frame.output();
    let report = out.layout_report()?;
    let axis_panel = PanelPath::from((0, 1));
    assert!(out
        .text_metrics_in(&axis_panel, TextTarget::axis_title(top.clone()))
        .is_ok());
    let ink = out
        .text_metrics_in(&axis_panel, TextTarget::tick_label(top.clone(), 1))?
        .page_ink_bounds()
        .unwrap();
    let hit = panel_tick_hit(
        &frame,
        (0, 1),
        (
            ink.left() + ink.width() * 0.5,
            ink.top() + ink.height() * 0.5,
        ),
        4.0,
    )?;
    assert_eq!(hit.axis(), &top);
    assert_eq!(hit.value(), Some(&AxisValue::Numeric(8000.0)));
    assert_eq!(hit.source_index(), 2);
    // sqrt(8000) lies past the compressed break, not at the linear raw fraction.
    let nonlinear = out
        .text_metrics_in(&axis_panel, TextTarget::tick_label(top.clone(), 1))?
        .page_ink_bounds()
        .unwrap();
    let axis_box = report.rect(&RectRef::panel((0, 1)))?;
    let center_x = nonlinear.left() + nonlinear.width() * 0.5;
    assert!(center_x > axis_box.left() + axis_box.width() * 0.08);
    assert!(center_x < axis_box.left() + axis_box.width() * 0.26);

    let minor_ink = out
        .text_metrics_in(&axis_panel, TextTarget::minor_tick_label(top.clone(), 1))?
        .page_ink_bounds()
        .unwrap();
    let minor_hit = panel_tick_hit(
        &frame,
        (0, 1),
        (
            minor_ink.left() + minor_ink.width() * 0.5,
            minor_ink.top() + minor_ink.height() * 0.5,
        ),
        4.0,
    )?;
    assert!(minor_hit.is_minor() && minor_hit.axis() == &top && minor_hit.source_index() == 1);
    assert_eq!(minor_hit.value(), Some(&AxisValue::Numeric(49.0)));

    let band_panel = PanelPath::from((1, 0));
    let band_ink = out
        .text_metrics_in(&band_panel, TextTarget::tick_label(top.clone(), 1))?
        .page_ink_bounds()
        .unwrap();
    let band_hit = panel_tick_hit(
        &frame,
        (1, 0),
        (
            band_ink.left() + band_ink.width() * 0.5,
            band_ink.top() + band_ink.height() * 0.5,
        ),
        4.0,
    )?;
    assert_eq!(band_hit.axis(), &top);
    assert_eq!(band_hit.value(), Some(&AxisValue::Numeric(8000.0)));
    assert_eq!(band_hit.source_index(), 2);

    let target_area = report.rect(&RectRef::plot_area(&target_path))?;
    let order = report.paint_order();
    assert!(order
        .iter()
        .any(|batch| batch.role() == PaintRole::Grid && batch.owner() == &source_path));
    let grid = order
        .iter()
        .find(|batch| {
            batch.role() == PaintRole::Grid
                && batch.owner() == &target_path
                && batch.clips().contains(&target_area)
        })
        .expect("target free Plot retains borrowed secondary gridlines");
    let InkExtent::Bounds(ink) = grid.ink() else {
        panic!("borrowed secondary gridlines must have bounded ink")
    };
    assert!(
        ink.left() >= target_area.left() - 1.0
            && ink.left() + ink.width() <= target_area.left() + target_area.width() + 1.0
    );
    assert!((ink.top() - target_area.top()).abs() <= 1.0);
    assert!((ink.top() + ink.height() - target_area.top() - target_area.height()).abs() <= 1.0);
    let svg_bytes = out.encode(Format::svg().preserve_text(true))?;
    let svg = String::from_utf8_lossy(&svg_bytes);
    assert!(svg.contains("8000") && svg.contains("49"));
    Ok(())
}
