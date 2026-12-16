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
fn borrowed_converted_secondary_keeps_quantity_slots_and_callbacks() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, AxisValue, SecondaryAxis, TickPositions, UnitTransform},
        layout::PositionComponent as P,
        NumericValues as N, Plot,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };
    let calls = Arc::new([0; 3].map(|_| AtomicUsize::new(0)));
    let (fwd, inv, loc) = (calls.clone(), calls.clone(), calls.clone());
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let source = Plot::scatter(N::new("x", [0., 10.]), N::new("y", [0., 1.]))
        .x_limits(0., 10.)
        .y_limits(0., 1.)
        .secondary_axis(
            SecondaryAxis::converted(
                AxisSide::Top,
                UnitTransform::function(
                    move |x| {
                        fwd[0].fetch_add(1, Relaxed);
                        Ok(20. - 2. * x)
                    },
                    move |s| {
                        inv[1].fetch_add(1, Relaxed);
                        Ok((20. - s) / 2.)
                    },
                ),
            )?
            .generation(TickGeneration::function(move |_| {
                loc[2].fetch_add(1, Relaxed);
                Ok(TickPositions::Data(vec![24., 4., 12.]))
            })),
        )?;
    let (xc, yc) = ([P::fraction(0.5)?], [P::fraction(0.5)?]);
    let base = Canvas::split(xc, yc)?
        .size(900, 600)
        .panel_span(0, 0, 1, 2, &source)?
        .render()?;
    base.layout_report()?;
    let expected = calls.each_ref().map(|c| c.swap(0, Relaxed));
    assert!(expected.iter().all(|&n| n > 0));
    let borrowed = Axis::from_panel("src", top.clone());
    let frame = Canvas::split(xc, yc)?
        .size(900, 600)
        .panel_span(0, 0, 1, 2, &source)?
        .panel(1, 0, &borrowed)?
        .name_panel(0, 0, "src")?
        .render_for_picking()?;
    assert_eq!(calls.each_ref().map(|c| c.load(Relaxed)), expected);
    let out = frame.output();
    let panel = PanelPath::from((1, 0));
    let ink = out
        .text_metrics_in(&panel, TextTarget::tick_label(top.clone(), 0))?
        .page_ink_bounds()
        .unwrap();
    let hit = panel_tick_hit(
        &frame,
        (1, 0),
        (
            ink.left() + ink.width() * 0.5,
            ink.top() + ink.height() * 0.5,
        ),
        4.0,
    )?;
    assert_eq!(hit.axis(), &top);
    assert_eq!(hit.value(), Some(&AxisValue::Numeric(4.0)));
    assert_eq!(hit.source_index(), 1);
    Ok(())
}

#[test]
fn borrowed_independent_secondary_projects_true_nonlinear_scale() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisScale, AxisSide, SecondaryAxis, TickPositions},
        layout::{PositionComponent as P, RectRef},
        NumericValues as N, Plot,
    };
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let source = Plot::scatter(N::new("x", [0., 1.]), N::new("y", [0., 1.]))
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(1., 10000.)?
                .scale(AxisScale::function(|x| Ok(x.sqrt()), |s| Ok(s * s)))?
                .generation(TickGeneration::function(|_| {
                    Ok(TickPositions::Data(vec![1., 1600., 10000.]))
                })),
        )?;
    let (xc, yc) = ([P::fraction(0.5)?], [P::fraction(0.5)?]);
    let out = Canvas::split(xc, yc)?
        .size(900, 600)
        .panel_span(0, 0, 1, 2, &source)?
        .panel(1, 0, Axis::from_panel("src", top.clone()))?
        .name_panel(0, 0, "src")?
        .render()?;
    let panel = PanelPath::from((1, 0));
    let ink = out
        .text_metrics_in(&panel, TextTarget::tick_label(top, 1))?
        .page_ink_bounds()
        .unwrap();
    let area = out.layout_report()?.rect(&RectRef::panel((1, 0)))?;
    let center = ink.left() + ink.width() * 0.5;
    assert!(center > area.left() + area.width() * 0.34);
    assert!(center < area.left() + area.width() * 0.46);
    Ok(())
}

fn panel_spine(report: &LayoutReport, cell: (usize, usize)) -> lichtung_plot::layout::Rect {
    rulers(report)
        .iter()
        .find(|n| n.owner() == &PanelPath::from(cell))
        .unwrap()
        .children()[0]
        .allocated()
}

fn grid_ink(report: &LayoutReport, cell: (usize, usize)) -> lichtung_plot::layout::Rect {
    use lichtung_plot::layout::{InkExtent, PaintRole};
    let batch = report
        .paint_order()
        .iter()
        .find(|b| b.role() == PaintRole::Grid && b.owner() == &PanelPath::from(cell))
        .unwrap();
    let InkExtent::Bounds(ink) = batch.ink() else {
        panic!("grid ink must be bounded");
    };
    ink
}

fn dst_secondary_canvas(
    bounds: &(
        lichtung_plot::data::Timestamp,
        lichtung_plot::data::Timestamp,
    ),
    ticks: &(
        lichtung_plot::data::Timestamp,
        lichtung_plot::data::Timestamp,
    ),
    loc_calls: &std::sync::Arc<std::sync::atomic::AtomicUsize>,
    attach: bool,
) -> Result<Canvas> {
    use lichtung_plot::{
        coordinates::{AxisSide, GridLines, TimeFormat, TimeTickPositions, TimeTicks},
        data::TimeValues,
        elements::Overlay,
        layout::PositionComponent as P,
        NumericValues as N, Plot,
    };
    use std::sync::atomic::Ordering::Relaxed;

    let (top0, top1) = (
        AxisRef::secondary(AxisSide::Top, 0),
        AxisRef::secondary(AxisSide::Top, 1),
    );
    let (lc, t0, t1) = (loc_calls.clone(), ticks.0.clone(), ticks.1.clone());
    let times = TimeValues::new("dst", [bounds.0.clone(), bounds.1.clone()])?;
    let dst = Plot::line(times.clone(), N::new("v", [0., 1.]))
        .x_limits(bounds.0.clone(), bounds.1.clone())
        .x_reversed(true)
        .x_label("NY DST")
        .x_tick_generation(
            TimeTicks::function(move |_| {
                lc.fetch_add(1, Relaxed);
                Ok(TimeTickPositions::Instants(vec![t0.clone(), t1.clone()]))
            })
            .format(TimeFormat::concise()),
        );
    let exact = Plot::line(times, N::new("v", [0., 1.]))
        .x_limits(bounds.0.clone(), bounds.1.clone())
        .x_ticks(vec![
            (ticks.0.clone(), Text::math("t_0").alt_text("fold0")),
            (ticks.1.clone(), Text::new("")),
        ]);
    let src = Plot::scatter(N::new("x", [0., 10.]), N::new("y", [0., 1.]))
        .overlay_with(dst, Overlay::default().x_axis(top0.clone()))?
        .overlay_with(exact, Overlay::default().x_axis(top1.clone()))?;
    let mut page = Canvas::split(
        [P::fraction(0.35)?, P::fraction(0.7)?],
        [P::fraction(0.55)?],
    )?
    .size(1600, 620)
    .panel_span(0, 0, 1, 3, &src)?
    .name_panel(0, 0, "src")?;
    if attach {
        let (b0, b1) = (Axis::from_panel("src", top0), Axis::from_panel("src", top1));
        let hidden_y = Axis::left((0., 10.))?.options(AxisOptions::new().visible(false));
        let target = Plot::scatter(N::new("a", [0., 10.]), N::new("b", [0., 10.]))
            .component(GridLines::major(&hidden_y))?
            .component(GridLines::major(&b0))?;
        page = page
            .panel(1, 0, &b0)?
            .panel(1, 1, &b1)?
            .panel(1, 2, target)?;
    }
    Ok(page)
}

fn assert_temporal_secondary_band_and_minor_rules(
    bounds: (
        lichtung_plot::data::Timestamp,
        lichtung_plot::data::Timestamp,
    ),
) -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, GridLines, SecondaryAxis, Ticks, TimeFormat, TimeTicks},
        NumericValues as N, Plot,
    };
    let top0 = AxisRef::secondary(AxisSide::Top, 0);
    let solo = Plot::scatter(N::new("x", [0., 1.]), N::new("y", [0., 1.])).secondary_axis(
        SecondaryAxis::independent(AxisSide::Top).options(
            AxisOptions::new()
                .axis_limits(bounds.0.into(), bounds.1.into())?
                .time_generation(TimeTicks::automatic().format(TimeFormat::concise())),
        )?,
    )?;
    let b = Axis::from_panel((0, 0), top0.clone());
    assert!(Canvas::grid(2, 1)?
        .size(900, 460)
        .panel(0, 0, &solo)?
        .panel(1, 0, Ticks::major(&b).show_labels(false))?
        .render()?
        .text_metrics_in(&(1, 0).into(), TextTarget::time_context(top0.clone()))
        .is_err());
    assert!(Canvas::grid(2, 1)?
        .panel(0, 0, &solo)?
        .panel(1, 0, Ticks::minor(&b))?
        .render()
        .is_err());
    assert!(solo
        .clone()
        .component(GridLines::major(&Axis::from_panel(
            PanelPath::root(),
            top0.clone()
        )))?
        .render()
        .is_ok());
    assert!(solo
        .component(GridLines::minor(&Axis::from_panel(PanelPath::root(), top0)))?
        .render()
        .is_err());
    Ok(())
}

#[test]
fn borrowed_temporal_secondary_keeps_dst_fold_context_and_gridlines() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, AxisValue},
        data::{Date, LocalTimestamp, TimeZone},
        layout::RectRef,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    let ny = TimeZone::iana("America/New_York")?;
    let day = Date::new(2024, 11, 3)?;
    let at = |h, m, ns, fold| ny.resolve_local(LocalTimestamp::new(day, h, m, 0, ns)?, Some(fold));
    let bounds = (at(1, 0, 0, 0)?, at(2, 0, 0, 1)?);
    let ticks = (at(1, 30, 123, 0)?, at(1, 30, 123, 1)?);
    let (top0, top1) = (
        AxisRef::secondary(AxisSide::Top, 0),
        AxisRef::secondary(AxisSide::Top, 1),
    );
    let calls = Arc::new(AtomicUsize::new(0));
    dst_secondary_canvas(&bounds, &ticks, &calls, false)?.render()?;
    let base_calls = calls.swap(0, Relaxed);
    assert!(base_calls > 0);
    let frame = dst_secondary_canvas(&bounds, &ticks, &calls, true)?.render_for_picking()?;
    assert_eq!(calls.load(Relaxed), base_calls);
    let out = frame.output();
    let report = out.layout_report()?;
    assert!(out
        .text_metrics_in(&(1, 0).into(), TextTarget::axis_title(top0.clone()))
        .is_ok());
    let ctx = out
        .text_metrics_in(&(1, 0).into(), TextTarget::time_context(top0.clone()))?
        .page_ink_bounds()
        .unwrap();
    let ctx_hits = frame.hit_test_with_radius(
        (
            ctx.left() + ctx.width() * 0.5,
            ctx.top() + ctx.height() * 0.5,
        ),
        2.0,
    )?;
    assert!(
        ctx_hits.len() == 1 && ctx_hits[0].guide().is_none() && ctx_hits[0].element().is_some()
    );
    assert!(out
        .text_metrics_in(&(1, 1).into(), TextTarget::tick_label(top1.clone(), 0))
        .is_ok());
    assert!(out
        .text_metrics_in(&(1, 1).into(), TextTarget::tick_label(top1.clone(), 1))
        .is_err());
    assert!(
        std::str::from_utf8(&out.encode(Format::svg().preserve_text(true))?)
            .unwrap()
            .contains("aria-label=\"fold0\"")
    );

    let (s0, s1) = (panel_spine(report, (1, 0)), panel_spine(report, (1, 1)));
    for (cell, s, axis, frac, slot, exp, fold, off) in [
        ((1, 0), s0, &top0, 0.75, 0, &ticks.0, 0_u8, -14_400_i32),
        ((1, 0), s0, &top0, 0.25, 1, &ticks.1, 1_u8, -18_000_i32),
        ((1, 1), s1, &top1, 0.75, 1, &ticks.1, 1_u8, -18_000_i32),
    ] {
        let hit = panel_tick_hit(
            &frame,
            cell,
            (s.left() + s.width() * frac, s.top() - 2.5),
            1.5,
        )?;
        assert!(!hit.is_minor() && hit.axis() == axis && hit.source_index() == slot);
        let Some(AxisValue::Instant(ts)) = hit.value() else {
            panic!("expected instant tick hit, got {:?}", hit.value());
        };
        assert_eq!(
            (ts, ts.fold(), ts.offset_seconds(), ts.zone()),
            (exp, Some(fold), Some(off), Some(&ny))
        );
    }
    let (area, ink) = (
        report.rect(&RectRef::plot_area((1, 2)))?,
        grid_ink(report, (1, 2)),
    );
    assert!((ink.left() - (area.left() + area.width() * 0.25)).abs() <= 1.0);
    assert!((ink.left() + ink.width() - (area.left() + area.width() * 0.75)).abs() <= 1.0);
    assert_temporal_secondary_band_and_minor_rules(bounds)
}

fn converted_and_rich_secondary_canvas(
    dates: (lichtung_plot::data::Date, lichtung_plot::data::Date),
    calls: &std::sync::Arc<[std::sync::atomic::AtomicUsize; 3]>,
    attach: bool,
) -> Result<Canvas> {
    use lichtung_plot::{
        coordinates::{
            AxisScale, AxisSide, GridLines, MinorTicks, SecondaryAxis, Ticks, UnitTransform,
        },
        data::DateValues,
        elements::Overlay,
        layout::PositionComponent as P,
        NumericValues as N, Plot,
    };
    use std::sync::atomic::Ordering::Relaxed;

    let (c0, c1, c2) = (calls.clone(), calls.clone(), calls.clone());
    let days = DateValues::new("day", [dates.0, dates.1])?;
    let rich = Plot::scatter(days.clone(), N::new("y", [1., 100.]))
        .y_limits(1., 100.)
        .y_scale(AxisScale::function(
            move |y| {
                c2[2].fetch_add(1, Relaxed);
                Ok(y.sqrt())
            },
            |s| Ok(s * s),
        ))
        .y_reversed(true)
        .y_ticks(vec![
            (1., Text::math("y_0").alt_text("start")),
            (25., Text::new("")),
            (100., Text::new("top")),
        ]);
    let src = Plot::line(days, N::new("y", [0., 1.]))
        .x_limits(dates.0, dates.1)
        .x_reversed(true)
        .secondary_axis(
            SecondaryAxis::converted(
                AxisSide::Top,
                UnitTransform::function(
                    move |d| {
                        c0[0].fetch_add(1, Relaxed);
                        Ok(d * 24.0)
                    },
                    move |h| {
                        c1[1].fetch_add(1, Relaxed);
                        Ok(h / 24.0)
                    },
                ),
            )?
            .ticks(vec![AxisTick::new(0., "0h"), AxisTick::new(240., "240h")])
            .minor_ticks(MinorTicks::positions([12., 180., 999.])?),
        )?
        .overlay_with(rich, Overlay::default().y_axis(AxisSide::Right))?;
    let mut page = Canvas::split(
        [P::fraction(0.45)?, P::fraction(0.75)?],
        [P::fraction(0.55)?],
    )?
    .size(1200, 680)
    .panel_span(0, 0, 1, 3, &src)?
    .name_panel(0, 0, "src")?;
    if attach {
        let bt = Axis::from_panel("src", AxisRef::secondary(AxisSide::Top, 0));
        let br = Axis::from_panel("src", AxisRef::secondary(AxisSide::Right, 0));
        let hidden_x = Axis::bottom((0., 10.))?.options(AxisOptions::new().visible(false));
        let target = Plot::scatter(N::new("a", [0., 10.]), N::new("b", [0., 10.]))
            .component(GridLines::major(&hidden_x))?
            .component(GridLines::minor(&bt))?
            .component(GridLines::major(&br))?;
        page = page
            .panel(1, 0, Ticks::minor(&bt))?
            .panel(1, 1, &br)?
            .panel(1, 2, target)?;
    }
    Ok(page)
}

#[test]
fn borrowed_converted_temporal_primary_and_inherited_rich_secondary() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, AxisValue, SecondaryAxis, TimeTicks, UnitTransform},
        data::{Date, DateValues},
        layout::RectRef,
        NumericValues as N, Plot,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    let dates = (Date::new(2024, 1, 1)?, Date::new(2024, 1, 11)?);
    let calls = Arc::new([0; 3].map(|_| AtomicUsize::new(0)));
    let (top, right) = (
        AxisRef::secondary(AxisSide::Top, 0),
        AxisRef::secondary(AxisSide::Right, 0),
    );
    converted_and_rich_secondary_canvas(dates, &calls, false)?.render()?;
    let expected = calls.each_ref().map(|c| c.swap(0, Relaxed));
    assert!(expected.iter().all(|&n| n > 0));
    let frame = converted_and_rich_secondary_canvas(dates, &calls, true)?.render_for_picking()?;
    assert_eq!(calls.each_ref().map(|c| c.load(Relaxed)), expected);
    let out = frame.output();
    let report = out.layout_report()?;
    let ts = panel_spine(report, (1, 0));
    let mhit = panel_tick_hit(
        &frame,
        (1, 0),
        (ts.left() + ts.width() * 0.25, ts.top() - 2.0),
        1.5,
    )?;
    assert!(mhit.is_minor() && mhit.axis() == &top && mhit.source_index() == 1);
    assert_eq!(mhit.value(), Some(&AxisValue::Numeric(180.0)));

    let r_owner = PanelPath::from((1, 1));
    assert!(out
        .text_metrics_in(&r_owner, TextTarget::tick_label(right.clone(), 0))
        .is_ok());
    assert!(out
        .text_metrics_in(&r_owner, TextTarget::tick_label(right.clone(), 1))
        .is_err());
    assert!(out
        .text_metrics_in(&r_owner, TextTarget::tick_label(right.clone(), 2))
        .is_ok());
    assert!(
        std::str::from_utf8(&out.encode(Format::svg().preserve_text(true))?)
            .unwrap()
            .contains("aria-label=\"start\"")
    );
    let rs = panel_spine(report, (1, 1));
    let ghit = panel_tick_hit(
        &frame,
        (1, 1),
        (rs.left() + 2.5, rs.top() + rs.height() * (4.0 / 9.0)),
        1.5,
    )?;
    assert!(!ghit.is_minor() && ghit.axis() == &right && ghit.source_index() == 1);
    assert_eq!(ghit.value(), Some(&AxisValue::Numeric(25.0)));

    let (area, ink) = (
        report.rect(&RectRef::plot_area((1, 2)))?,
        grid_ink(report, (1, 2)),
    );
    assert!((ink.left() - area.left()).abs() <= 1.0 && (ink.top() - area.top()).abs() <= 1.0);

    let bad = Plot::line(
        DateValues::new("day", [dates.0, dates.1])?,
        N::new("y", [0., 1.]),
    )
    .secondary_axis(
        SecondaryAxis::converted(AxisSide::Top, UnitTransform::affine(24.0, 0.0)?)?
            .options(AxisOptions::new().time_generation(TimeTicks::automatic()))?,
    )?;
    assert!(Canvas::grid(2, 1)?
        .panel(0, 0, &bad)?
        .panel(1, 0, Axis::from_panel((0, 0), top))?
        .render()
        .is_err());
    Ok(())
}
