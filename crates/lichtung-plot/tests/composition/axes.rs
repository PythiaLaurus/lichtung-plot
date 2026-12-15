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
fn borrowed_axis_rejects_conflicts_covered_cells_and_categorical_sources() -> Result<()> {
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
    assert!(Canvas::grid(2, 1)?
        .panel(0, 0, &bar)?
        .panel(1, 0, &ax)?
        .render()
        .is_err());
    Canvas::grid(1, 2)?
        .panel(0, 0, &bar)?
        .panel(0, 1, Axis::from_panel((0, 0), AxisRef::Y))?
        .render()?;
    Ok(())
}

type GridLine = ((f64, f64), (f64, f64), String);

/// Extract `<polyline points="x0,y0 x1,y1" .../>` segments inside `<g id="{layer}">...</g>`.
fn grid_polylines(svg: &str, layer: &str) -> Vec<GridLine> {
    let start_tag = format!("<g id=\"{layer}\">");
    let Some(start) = svg.find(&start_tag) else {
        return Vec::new();
    };
    let rest = &svg[start + start_tag.len()..];
    let (mut depth, mut end, mut idx) = (1usize, rest.len(), 0usize);
    while idx < rest.len() {
        let next_open = rest[idx..].find("<g ").or_else(|| rest[idx..].find("<g>"));
        let next_close = rest[idx..].find("</g>");
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                idx += o + 2;
            }
            (_, Some(c)) => {
                depth -= 1;
                if depth == 0 {
                    end = idx + c;
                    break;
                }
                idx += c + 4;
            }
            _ => break,
        }
    }
    rest[..end]
        .lines()
        .filter_map(|line| {
            let after = line.trim().strip_prefix("<polyline points=\"")?;
            let (pts, tail) = after.split_once('"')?;
            let mut coords = pts.split_whitespace().map(|pair| {
                let (x, y) = pair.split_once(',').expect("point x,y");
                (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())
            });
            Some((coords.next()?, coords.next()?, tail.to_owned()))
        })
        .collect()
}

fn vertical_xs(lines: &[GridLine]) -> Vec<f64> {
    lines
        .iter()
        .filter(|(a, b, _)| (a.0 - b.0).abs() < 1e-6)
        .map(|(a, _, _)| a.0)
        .collect()
}

fn horizontal_ys(lines: &[GridLine]) -> Vec<f64> {
    lines
        .iter()
        .filter(|(a, b, _)| (a.1 - b.1).abs() < 1e-6)
        .map(|(a, _, _)| a.1)
        .collect()
}

fn svg_text(output: &lichtung_plot::Output) -> Result<String> {
    let bytes = output.encode(Format::svg())?;
    Ok(std::str::from_utf8(&bytes).unwrap().to_owned())
}

#[test]
fn plot_grid_lines_projection_replacement_clip_and_theme() -> Result<()> {
    use lichtung_plot::{
        coordinates::{GridLines, MinorTicks},
        layout::{PaintRole, RectRef},
        NumericValues as N, Plot, Theme,
    };

    let t = |p: f64, l: &str| AxisTick::new(p, l);
    let base_plot = || {
        Plot::scatter(N::new("x", [0., 5., 10.]), N::new("y", [0., 5., 10.]))
            .size(360, 260)
            .x_limits(0., 10.)
            .y_limits(0., 10.)
            .x_ticks(vec![t(0., "0"), t(5., "5"), t(10., "10")])
            .y_ticks(vec![t(0., "0"), t(10., "10")])
    };
    let plain_h = horizontal_ys(&grid_polylines(&svg_text(&base_plot().render()?)?, "grid"));
    assert_eq!(plain_h.len(), 2);

    let exact = MajorTicks::exact([t(0., "0"), t(2., "2"), t(10., "10")]);
    let ax_fwd = Axis::bottom((0., 10.))?.major(exact.clone());
    let ax_rev = Axis::bottom((0., 10.))?
        .major(exact)
        .options(AxisOptions::new().reversed(true));
    let gl_fwd = GridLines::major(&ax_fwd);
    assert!(!gl_fwd.is_minor() && gl_fwd.get_axis() == &ax_fwd);

    for (ax, expected_fracs) in [(&ax_fwd, [0.0_f64, 0.2, 1.0]), (&ax_rev, [1.0, 0.8, 0.0])] {
        let plot = base_plot().component(GridLines::major(ax))?;
        assert_eq!(plot.get_grid_lines().len(), 1);
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let report = out.layout_report()?;
        let area = report.rect(&RectRef::plot_area(PanelPath::root()))?;
        let lines = grid_polylines(&svg_text(out)?, "grid");
        let (xs, ys) = (vertical_xs(&lines), horizontal_ys(&lines));
        assert_eq!(xs.len(), 3);
        assert_eq!(ys, plain_h);
        for (&got, frac) in xs.iter().zip(expected_fracs) {
            let expected = area.left() + frac * area.width();
            assert!((got - expected).abs() <= 1. / 1024., "{got} vs {expected}");
        }
        let order = report.paint_order();
        let pos = |role| order.iter().position(|b| b.role() == role).unwrap();
        assert!(pos(PaintRole::PanelSurface) < pos(PaintRole::Grid));
        assert!(pos(PaintRole::Grid) < pos(PaintRole::Primary));
        let grid_batch = &order[pos(PaintRole::Grid)];
        assert_eq!(grid_batch.owner(), &PanelPath::root());
        assert!(grid_batch.clips().contains(&area));
        let probe = (xs[1], area.top() + area.height() * 0.5);
        assert!(frame.hit_test_with_radius(probe, 1.5)?.is_empty());
    }

    // Distinct declarations are not merged; minor-only keeps default major; grid(None) draws nothing.
    let ax_extra = Axis::bottom((0., 10.))?.major(MajorTicks::exact([t(5., "5")]));
    let two_svg = svg_text(
        &base_plot()
            .component(GridLines::major(&ax_fwd))?
            .component(GridLines::major(&ax_extra))?
            .render()?,
    )?;
    assert_eq!(vertical_xs(&grid_polylines(&two_svg, "grid")).len(), 4);

    let ax_min = Axis::bottom((0., 10.))?
        .major(MajorTicks::exact([t(0., "0"), t(10., "10")]))
        .options(AxisOptions::new().minor_ticks(MinorTicks::positions([2.5, 7.5])?));
    let min_svg = svg_text(&base_plot().component(GridLines::minor(&ax_min))?.render()?)?;
    assert_eq!(vertical_xs(&grid_polylines(&min_svg, "grid")).len(), 5);

    let no_grid = Theme::publication()
        .customize()
        .axes(Theme::publication().axes().clone().grid(None)?)
        .build()?;
    let empty_svg = svg_text(
        &base_plot()
            .theme(no_grid)
            .component(GridLines::major(&ax_fwd))?
            .render()?,
    )?;
    assert!(grid_polylines(&empty_svg, "grid").is_empty());
    Ok(())
}

#[test]
fn plot_grid_lines_same_context_locator_reuse_and_no_formatter() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisScale, GridLines, MinorTicks, TickPositions},
        layout::RectRef,
        NumericFormat, NumericValues as N, Plot,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    let no_fmt = || NumericFormat::default().set_function(|_| panic!("grid formatter called"));
    let loc_calls = Arc::new(AtomicUsize::new(0));
    let lc = loc_calls.clone();
    let ax = Axis::bottom((0., 10.))?.options(
        AxisOptions::new()
            .generation(TickGeneration::function(move |_| {
                lc.fetch_add(1, Relaxed);
                Ok(TickPositions::Data(vec![0., 5., 10.]))
            }))
            .format(Some(no_fmt()))
            .minor_ticks(MinorTicks::subdivisions(2)?.format(Some(no_fmt()))),
    );
    let make = || {
        Plot::scatter(N::new("x", [0., 10.]), N::new("y", [0., 10.]))
            .size(360, 260)
            .x_limits(0., 10.)
            .y_limits(0., 10.)
    };
    make().component(GridLines::major(&ax))?.render()?;
    let major_only_calls = loc_calls.swap(0, Relaxed);
    assert!(major_only_calls > 0);
    make()
        .component(GridLines::major(&ax))?
        .component(GridLines::minor(&ax))?
        .render()?;
    assert_eq!(loc_calls.load(Relaxed), major_only_calls);

    let (fwd_calls, self_loc) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let build_self = |attach: bool| -> Result<Plot<lichtung_plot::kind::Scatter>> {
        let (fc, sl) = (fwd_calls.clone(), self_loc.clone());
        let plot = Plot::scatter(N::new("x", [1., 4., 9.]), N::new("y", [0., 5., 10.]))
            .size(360, 260)
            .x_limits(1., 9.)
            .x_scale(AxisScale::function(
                move |x| {
                    fc.fetch_add(1, Relaxed);
                    Ok(x.sqrt())
                },
                |s| Ok(s * s),
            ))
            .x_tick_generation(TickGeneration::function(move |_| {
                sl.fetch_add(1, Relaxed);
                Ok(TickPositions::Data(vec![1., 4., 9.]))
            }))
            .x_minor_ticks(MinorTicks::positions([2.25, 6.25])?.format(Some(no_fmt())));
        if attach {
            let root_x = Axis::from_panel(PanelPath::root(), AxisRef::X);
            plot.component(GridLines::major(&root_x))?
                .component(GridLines::minor(&root_x))
        } else {
            Ok(plot)
        }
    };
    build_self(false)?.render()?;
    let base = [fwd_calls.swap(0, Relaxed), self_loc.swap(0, Relaxed)];
    let out = build_self(true)?.render()?;
    assert_eq!([fwd_calls.load(Relaxed), self_loc.load(Relaxed)], base);
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let xs = vertical_xs(&grid_polylines(&svg_text(&out)?, "grid"));
    let expected = [0.0, 0.5, 1.0, 0.25, 0.75];
    assert_eq!(xs.len(), expected.len());
    for (&got, frac) in xs.iter().zip(expected) {
        let want = area.left() + frac * area.width();
        assert!((got - want).abs() <= 1. / 1024., "{got} vs {want}");
    }
    Ok(())
}

#[test]
fn canvas_grid_lines_forward_borrowed_reproject_and_zero_extra_callbacks() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisInterval, AxisScale, GridLines, MinorTicks, TickPositions},
        layout::{PositionComponent as P, RectRef},
        style::LinePattern,
        theme::StrokeTheme,
        Color, NumericFormat, NumericValues as N, Plot, Theme,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    let no_fmt = NumericFormat::default().set_function(|_| panic!("hidden minor formatter"));
    let (fwd_calls, loc_calls) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let grid_theme = |r, g, b, w| -> Result<Theme> {
        let stroke = StrokeTheme::new(Color::rgb(r, g, b), w, LinePattern::Solid)?;
        Theme::publication()
            .customize()
            .axes(Theme::publication().axes().clone().grid(Some(stroke))?)
            .build()
    };
    let (dst_theme, src_theme) = (
        grid_theme(17, 34, 51, 0.75)?,
        grid_theme(170, 187, 204, 0.5)?,
    );
    let build_canvas = |attach: bool| -> Result<Canvas> {
        let (fc, lc) = (fwd_calls.clone(), loc_calls.clone());
        let src = Plot::scatter(N::new("x", [1., 3., 7., 9.]), N::new("y", [0., 1., 2., 3.]))
            .theme(src_theme.clone())
            .x_limits(1., 9.)
            .x_scale(AxisScale::function(
                move |x| {
                    fc.fetch_add(1, Relaxed);
                    Ok(x * x)
                },
                |s| Ok(s.sqrt()),
            ))
            .x_reversed(true)
            .x_breaks([AxisInterval::open(4., 6.)?])?
            .x_tick_generation(TickGeneration::function(move |_| {
                lc.fetch_add(1, Relaxed);
                Ok(TickPositions::Data(vec![1., 3., 7., 9.]))
            }))
            .x_minor_ticks(MinorTicks::positions([2., 5., 8.])?.format(Some(no_fmt.clone())));
        let mut dst = Plot::scatter(N::new("a", [0., 10.]), N::new("b", [0., 10.]))
            .theme(dst_theme.clone())
            .x_limits(0., 10.)
            .y_limits(0., 10.)
            .y_ticks(vec![AxisTick::new(0., "0"), AxisTick::new(10., "10")]);
        if attach {
            let (src_x, self_y) = (
                Axis::from_panel("src", AxisRef::X),
                Axis::from_panel("dst", AxisRef::Y),
            );
            dst = dst
                .component(GridLines::major(&src_x))?
                .component(GridLines::minor(&src_x))?
                .component(GridLines::major(&self_y))?;
        }
        Canvas::split([P::fraction(0.35)?], [])?
            .size(900, 320)
            .panel(0, 0, dst)?
            .name_panel(0, 0, "dst")?
            .panel(0, 1, src)?
            .name_panel(0, 1, "src")
    };

    build_canvas(false)?.render()?;
    let base = [fwd_calls.swap(0, Relaxed), loc_calls.swap(0, Relaxed)];
    let out = build_canvas(true)?.render()?;
    assert_eq!([fwd_calls.load(Relaxed), loc_calls.load(Relaxed)], base);

    let report = out.layout_report()?;
    let (dst_area, src_area) = (
        report.rect(&RectRef::plot_area("dst"))?,
        report.rect(&RectRef::plot_area("src"))?,
    );
    assert!(dst_area.width() < src_area.width() * 0.7);
    let svg = svg_text(&out)?;
    let (dst_lines, src_lines) = (
        grid_polylines(&svg, "panel-0-grid"),
        grid_polylines(&svg, "panel-1-grid"),
    );
    assert!(!dst_lines.is_empty());
    assert!(dst_lines
        .iter()
        .all(|(_, _, a)| a.contains("#112233") && !a.contains("#AABBCC")));
    let (dst_xs, src_major_xs) = (vertical_xs(&dst_lines), vertical_xs(&src_lines));
    assert_eq!((src_major_xs.len(), dst_xs.len()), (4, 6));
    for (&dx, &sx) in dst_xs[..4].iter().zip(&src_major_xs) {
        let df = (dx - dst_area.left()) / dst_area.width();
        let sf = (sx - src_area.left()) / src_area.width();
        assert!((df - sf).abs() < 1e-3 && (dx - sx).abs() > 10.);
    }
    assert!(dst_xs[0] > dst_xs[1] && dst_xs[1] > dst_xs[2] && dst_xs[2] > dst_xs[3]);
    assert!(dst_xs[4] < dst_xs[0] && dst_xs[4] > dst_xs[1]);
    assert!(dst_xs[5] < dst_xs[2] && dst_xs[5] > dst_xs[3]);
    Ok(())
}

#[test]
fn plot_grid_lines_rejects_unsupported_sources_targets_and_recipes() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, Coordinates, GridLines, MinorTicks},
        data::{Date, DateValues},
        layout::FacetSpec,
        plots::BarInput,
        recipe::{CanvasRecipeScope, PlotRecipeScope},
        CategoryValues, NumericValues as N, Plot,
    };

    let scatter = || Plot::scatter(N::new("x", [0., 1.]), N::new("y", [0., 1.]));
    let valid_ax = Axis::bottom((0., 1.))?;

    let time_ax = Axis::bottom(DateValues::new(
        "d",
        [Date::new(2024, 1, 1)?, Date::new(2024, 1, 2)?],
    )?)?;
    let cat_ax = Axis::bottom(CategoryValues::new("c", ["A", "B"])?)?;
    let hidden_no_minor = Axis::bottom((0., 1.))?.options(AxisOptions::new().visible(false));
    for bad in [
        GridLines::major(&time_ax),
        GridLines::major(&cat_ax),
        GridLines::minor(&hidden_no_minor),
    ] {
        assert!(scatter().component(bad).is_err());
    }

    let hm = Plot::heatmap(
        CategoryValues::new("x", ["A", "B"])?,
        CategoryValues::new("y", ["R1", "R2"])?,
        N::new("z", [1., 2.]),
    );
    assert!(hm
        .component(GridLines::major(&valid_ax))?
        .preflight()
        .is_err());
    assert!(scatter()
        .facet(FacetSpec::wrap(CategoryValues::new("f", ["a", "b"])?, 2)?)
        .component(GridLines::major(&valid_ax))?
        .preflight()
        .is_err());
    assert!(scatter()
        .coordinates(Coordinates::affine([[1., 0.2], [0., 1.]], [0., 0.], None)?)
        .component(GridLines::major(&valid_ax))?
        .preflight()
        .is_err());
    assert!(scatter()
        .component(GridLines::major(&Axis::from_panel("other", AxisRef::X)))?
        .preflight()
        .is_err());

    let bar = Plot::bar(
        CategoryValues::new("g", ["A", "B"])?,
        BarInput::estimates(N::new("v", [1., 2.])),
    );
    let reject_canvas_grid = |grid: GridLines| -> Result<()> {
        assert!(Canvas::grid(1, 2)?
            .panel(0, 0, &bar)?
            .name_panel(0, 0, "src")?
            .panel(0, 1, scatter().component(grid)?)?
            .preflight()
            .is_err());
        Ok(())
    };
    reject_canvas_grid(GridLines::major(&Axis::from_panel("src", AxisRef::X)))?;
    reject_canvas_grid(GridLines::minor(
        &Axis::from_panel("src", AxisRef::Y).options(AxisOptions::new().visible(false)),
    ))?;
    reject_canvas_grid(GridLines::major(&Axis::from_panel(
        "src",
        AxisRef::secondary(AxisSide::Top, 0),
    )))?;
    assert!(Canvas::grid(2, 2)?
        .panel_span(0, 0, 1, 2, &bar)?
        .panel(
            1,
            0,
            scatter().component(GridLines::major(&Axis::from_panel((0, 1), AxisRef::Y)))?,
        )?
        .preflight()
        .is_err());

    let with_grid = scatter().component(GridLines::major(
        &Axis::bottom((0., 1.))?.options(AxisOptions::new().minor_ticks(MinorTicks::automatic())),
    ))?;
    assert!(with_grid.get_recipe().is_err());
    assert!(with_grid
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .is_err());
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, with_grid)?;
    assert!(canvas.get_recipe().is_err());
    assert!(canvas
        .get_recipe_with_scope(CanvasRecipeScope::Layout)
        .is_err());
    assert!(canvas
        .get_recipe_with_scope(CanvasRecipeScope::Style)
        .is_err());
    Ok(())
}
