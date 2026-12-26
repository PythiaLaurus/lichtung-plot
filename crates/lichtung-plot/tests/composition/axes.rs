mod collection;
mod drawing;
mod heatmap;
mod rows;

use lichtung_plot::{
    composition::CompositionPlan,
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
    let error = page.place_panel_named("time", gap, true).unwrap_err();
    assert!(error.to_string().contains("inside a break"), "{error}");
    assert_eq!(
        page.render()?
            .text_metrics_in(&panel, TextTarget::axis_title(AxisRef::X))?
            .line_count(),
        2
    );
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
    let labels = |page: &Canvas| -> Result<Vec<String>> {
        let svg = page.render()?.encode(Format::svg().preserve_text(true))?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        Ok(doc
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text().map(str::to_owned))
            .collect())
    };
    let before = labels(&page)?;
    assert!(before.concat().contains("WWWWWWWWWW"));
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
        let error = page.place_panel_named("groups", invalid, true).unwrap_err();
        assert!(error.to_string().contains("categor"), "{error}");
    }
    assert_eq!(labels(&page)?, before);
    page.place_panel_named("groups", axis, true)?;
    assert_eq!(labels(&page)?, ["integer"]);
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
    let slashes = doc
        .descendants()
        .filter_map(|node| {
            let points = node.attribute("points")?;
            let mut ends = points
                .split_whitespace()
                .filter_map(|pair| pair.split_once(','));
            let ((x, y), (u, v)) = (ends.next()?, ends.next()?);
            (x != u && y != v).then_some(x)
        })
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(slashes.len(), 2);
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
        let ink = label.page_ink_bounds().unwrap();
        assert!(ink.top() < pixel && ink.top() + ink.height() > pixel);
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
                Ok(lichtung_plot::formatting::NumericLabels::new(vec![
                    "ten".into(),
                    "thousand".into(),
                ]))
            }))),
    );
    assert_eq!(axis.get_values().unwrap().get_numeric(), Some(&values));
    assert_eq!(axis.get_options().get_axis_limits(), None);
    let out = Canvas::grid(1, 1)?.panel(0, 0, axis)?.render()?;
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    for word in ["ten", "thousand"] {
        assert!(doc
            .descendants()
            .any(|n| n.has_tag_name("text") && n.text() == Some(word)));
    }
    let spine = rulers(out.layout_report()?)[0].children()[0].allocated();
    let mut ticks = tick_positions(&svg, true);
    ticks.sort_by(f64::total_cmp);
    assert_eq!(ticks.len(), 5);
    for (pixel, power) in ticks.iter().zip(0..=4) {
        let expected = spine.left() + spine.width() * (f64::from(power) + 0.2) / 4.4;
        assert!((pixel - expected).abs() <= 1. / 1024.);
    }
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
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let ticks = tick_positions(&svg, true);
    assert_eq!(ticks.len(), 3);
    assert!(ticks[0] < ticks[1] && ticks[1] < ticks[2]);
    assert!((ticks[1] - ticks[0].midpoint(ticks[2])).abs() <= 1. / 1024.);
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

fn copy_axis(
    base: &lichtung_plot::Output,
    axis: Axis,
    w: f64,
    h: f64,
) -> Result<lichtung_plot::elements::PickFrame> {
    let item = lichtung_plot::composition::Placement::boxed(axis, (0., 0., w, h))?;
    CompositionPlan::new(base, [item])?.render_for_picking()
}

// Follow a single column through the 80px placement. A circular probe
// spanning the full band can also hit a misplaced tick in a nearby column.
fn copied_tick(
    frame: &lichtung_plot::elements::PickFrame,
    x: f64,
) -> Result<lichtung_plot::guides::AxisTickHit> {
    for y in 0..80 {
        for hit in frame.hit_test((x, f64::from(y)))? {
            if let Some(lichtung_plot::guides::GuideHit::AxisTick(tick)) = hit.guide() {
                assert_eq!(hit.placement_index(), Some(0));
                return Ok(tick.clone());
            }
        }
    }
    panic!("missing copied tick at x={x}");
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
fn unlabelled_minor_ticks_are_pickable_without_calling_the_formatter() -> Result<()> {
    use lichtung_plot::{
        composition::{ObjectFit, Placement},
        coordinates::{AxisValue, MinorTicks, Ticks},
        layout::RectRef,
        NumericFormat,
    };
    let minor = MinorTicks::positions([0.5])?.format(Some(
        NumericFormat::default().set_function(|_| panic!("formatted a hidden label")),
    ));
    let axis = Axis::bottom((0., 1.))?
        .major(MajorTicks::exact([
            AxisTick::new(0., "0"),
            AxisTick::new(1., "1"),
        ]))
        .options(AxisOptions::new().minor_ticks(minor));
    let band = Ticks::minor(&axis).show_labels(false);
    let canvas = Canvas::grid(1, 2)?
        .panel(0, 0, band.clone())?
        .reserve(0, 1, (160., 50.))?
        .panel_placement(("copy", Placement::in_slot(band, 0, 1)?.fit(ObjectFit::Fill)))?;
    let frame = canvas.render_for_picking()?;
    let spine = rulers(frame.output().layout_report()?)[0].children()[0].allocated();
    let tick = single_tick_hit(
        &frame,
        (spine.left() + spine.width() * 0.5, spine.top() + 2.),
        1.5,
    )?;
    assert!(tick.is_minor());
    assert_eq!(tick.value(), Some(&AxisValue::Numeric(0.5)));

    // The marks-only copy fills the reserved slot. It has its own panel path,
    // even though its only tick has the same value and slot as the first panel.
    let slot = frame.output().layout_report()?.rect(&RectRef::slot(0, 1))?;
    let center = (
        slot.left() + slot.width() / 2.,
        slot.top() + slot.height() / 2.,
    );
    let hits = frame.hit_test(center)?;
    let [hit] = hits.as_slice() else {
        panic!("expected the fitted minor tick, got {hits:?}");
    };
    assert_eq!(hit.panel(), &canvas.free_panel_path("copy").unwrap());
    assert_eq!(hit.placement_index(), None);
    assert!(
        matches!(hit.guide(), Some(lichtung_plot::guides::GuideHit::AxisTick(copy))
        if copy.is_minor() && copy.source_index() == 0 && copy.value() == tick.value())
    );
    Ok(())
}

#[test]
fn copying_an_axis_keeps_the_frozen_nonlinear_projection() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisScale, AxisValue},
        NumericValues as N, Plot,
    };
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let frozen = Arc::new(AtomicBool::new(false));
    let guard = frozen.clone();
    let scale = AxisScale::function(
        move |x| {
            assert!(
                !guard.load(Ordering::Relaxed),
                "re-entered the frozen scale"
            );
            Ok(x * x)
        },
        |s| Ok(s.sqrt()),
    );
    let plot = Plot::scatter(N::new("x", [1., 7.]), N::new("y", [0., 1.]))
        .x_limits(1., 7.)
        .x_scale(scale)
        .x_ticks(vec![(5., Text::new("five"))]);
    let base = Canvas::grid(1, 1)?
        .size(500, 300)
        .panel(0, 0, plot)?
        .render()?;
    frozen.store(true, Ordering::Relaxed);
    let copy = copy_axis(&base, Axis::from_panel((0, 0), AxisRef::X), 400., 80.)?;
    // 25 is halfway from 1 to 49 on the squared scale.
    let hit = copied_tick(&copy, 200.)?;
    assert_eq!(hit.value(), Some(&AxisValue::Numeric(5.)));
    Ok(())
}

#[test]
fn replacing_a_source_invalidates_the_borrowed_axis_direction() -> Result<()> {
    use lichtung_plot::{NumericValues as N, Plot};
    let plot = Plot::scatter(N::new("x", [0., 4.]), N::new("y", [0., 1.]))
        .x_limits(0., 4.)
        .x_ticks(vec![(1., Text::new("one"))]);
    let mut page = Canvas::grid(2, 1)?
        .panel(0, 0, plot.clone())?
        .name_panel(0, 0, "source")?
        .panel(1, 0, Axis::from_panel("source", AxisRef::X))?;
    let fraction = |out: &lichtung_plot::Output| -> Result<f64> {
        let spine = rulers(out.layout_report()?)[1].children()[0].allocated();
        let ink = out
            .text_metrics_in(&(1, 0).into(), TextTarget::tick_label(AxisRef::X, 0))?
            .page_ink_bounds()
            .unwrap();
        Ok((ink.left() + ink.width() * 0.5 - spine.left()) / spine.width())
    };
    let frozen = page.render()?;
    page.place_panel_named("source", plot.x_reversed(true), true)?;
    assert!((fraction(&page.render()?)? - 0.75).abs() < 0.01);
    assert!((fraction(&frozen)? - 0.25).abs() < 0.01);
    Ok(())
}

#[test]
fn independent_grids_keep_unlabelled_categories_and_exact_time_positions() -> Result<()> {
    use lichtung_plot::{
        coordinates::{CategoryLabelSelection, GridLines, TimeTickPositions, TimeTicks},
        data::{RawKey, RawKeyValues, TimeValues, Timestamp},
        layout::RectRef,
        NumericValues as N, Plot,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    let start = 1_800_000_000_000_000_123_i128;
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let locator = TimeTicks::function(move |_| {
        seen.fetch_add(1, Relaxed);
        Ok(TimeTickPositions::Instants(vec![
            Timestamp::from_unix_ns(start + 2)?,
            Timestamp::from_unix_ns(start + 10)?,
        ]))
    });
    let clock = Axis::top(TimeValues::unix_ns(
        "time",
        [Some(start), Some(start + 13)],
    )?)?
    .options(AxisOptions::new().time_generation(locator).reversed(true));
    let groups = Axis::right(RawKeyValues::new(
        "group",
        [RawKey::from(true), 1.into(), "1".into(), 1.into()],
    )?)?
    .category_labels(CategoryLabelSelection::every(2)?)?;
    let target = Plot::scatter(N::new("x", [0., 1.]), N::new("y", [0., 1.]));
    assert!(target.clone().component(GridLines::minor(&clock)).is_err());
    let out = Canvas::grid(1, 1)?
        .size(800, 500)
        .panel(
            0,
            0,
            target
                .component(GridLines::major(&clock))?
                .component(GridLines::major(&groups))?
                .component(GridLines::major(&clock))?,
        )?
        .render()?;
    let area = out.layout_report()?.rect(&RectRef::plot_area((0, 0)))?;
    let svg = out.encode(Format::svg())?;
    assert_eq!(calls.load(Relaxed), 1);
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let grid = doc
        .descendants()
        .find(|n| n.attribute("id") == Some("panel-0-grid"))
        .unwrap();
    let grid = &svg[grid.range()];
    for (horizontal, origin, step, expected) in [
        (
            true,
            area.left(),
            area.width() / 13.,
            &[11., 3., 11., 3.][..],
        ),
        (false, area.top(), area.height() / 6., &[5., 3., 1.][..]),
    ] {
        let positions = tick_positions(grid, horizontal);
        assert_eq!(positions.len(), expected.len());
        for (pos, slot) in positions.into_iter().zip(expected) {
            assert!((pos - (origin + step * slot)).abs() <= 1. / 1024., "{pos}");
        }
    }
    Ok(())
}

#[test]
fn a_copied_time_tick_retains_its_nanoseconds() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisValue,
        data::{TimeValues, Timestamp},
        NumericValues as N, Plot,
    };
    let origin = 1_800_000_000_000_000_123_i128;
    let at = |i| Timestamp::from_unix_ns(origin + i);
    let tick = at(2)?;
    let source = Plot::scatter(
        TimeValues::unix_ns("t", [Some(origin), Some(origin + 10)])?,
        N::new("y", [0., 1.]),
    )
    .x_limits(at(0)?, at(10)?)
    .x_ticks(vec![(tick.clone(), Text::new("two"))]);
    let base = Canvas::grid(1, 1)?
        .size(500, 300)
        .panel(0, 0, source)?
        .render()?;
    let copied = copy_axis(&base, Axis::from_panel((0, 0), AxisRef::X), 400., 80.)?;
    assert_eq!(
        copied_tick(&copied, 80.)?.value(),
        Some(&AxisValue::Instant(tick))
    );
    Ok(())
}

#[test]
fn an_unlabelled_borrowed_category_still_has_its_typed_key() -> Result<()> {
    use lichtung_plot::{
        coordinates::CategoryLabelSelection,
        data::{KeyValues, RawKey, RawKeyValues},
        plots::BarInput,
        CategoryValues, NumericValues as N, Plot,
    };
    let categories = CategoryValues::new("group", ["A", "B"])?.with_key_values(KeyValues::Raw(
        RawKeyValues::new("group", [RawKey::from("1"), RawKey::from(1)])?,
    ))?;
    let bar = Plot::bar(categories, BarInput::estimates(N::new("v", [1., 2.])))
        .x_category_labels(CategoryLabelSelection::every(2)?);
    let out = Canvas::grid(1, 1)?
        .size(500, 300)
        .panel(0, 0, bar)?
        .render()?;
    let copied = copy_axis(&out, Axis::from_panel((0, 0), AxisRef::X), 400., 80.)?;
    let tick = copied_tick(&copied, 300.)?;
    assert_eq!(tick.category_key(), Some(&RawKey::from(1)));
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
    let error = Canvas::grid(2, 1)?
        .panel(0, 0, &bar)?
        .panel(1, 0, conflict)
        .err()
        .expect("conflicting direction");
    assert!(error.to_string().contains("cannot override"), "{error}");
    let error = Canvas::grid(2, 2)?
        .panel_span(0, 0, 1, 2, &bar)?
        .panel(1, 0, Axis::from_panel((0, 1), AxisRef::Y))?
        .render()
        .unwrap_err();
    assert!(
        error.to_string().contains("covered by anchor (0, 0)"),
        "{error}"
    );
    let valid = Canvas::grid(1, 2)?
        .panel(0, 0, &bar)?
        .panel(0, 1, Axis::from_panel((0, 0), AxisRef::Y))?
        .render()?;
    assert!(valid
        .text_metrics_in(&(0, 1).into(), TextTarget::tick_label(AxisRef::Y, 0))?
        .visible_bounds()
        .is_some());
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
fn canvas_grid_lines_borrow_reprojects_and_clips() -> Result<()> {
    use lichtung_plot::layout::{InkExtent, PaintRole, Rect, RectRef};
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };
    let counts = Arc::new([0; 3].map(|_| AtomicUsize::new(0)));
    grid_canvas(false, &counts)?.render()?;
    let base = counts.each_ref().map(|a| a.swap(0, Relaxed));
    assert!(base[0] > 0 && base[1] > 0 && base[2] == 0);
    let frame = grid_canvas(true, &counts)?.render_for_picking()?;
    let after = counts.each_ref().map(|a| a.load(Relaxed));
    assert_eq!(after[..2], base[..2]);
    assert_eq!(after[2], 1);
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
    let on_grid = (at(area, 5.), area.top() + area.height() / 2.);
    assert!(frame.hit_test_with_radius(on_grid, 1.5)?.is_empty());
    Ok(())
}

#[test]
fn a_copied_converted_axis_reports_the_secondary_quantity_and_original_slot() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, AxisValue, SecondaryAxis, TickPositions, UnitTransform},
        NumericValues as N, Plot,
    };
    let secondary = SecondaryAxis::converted(
        AxisSide::Top,
        UnitTransform::function(|x| Ok(20. - 2. * x), |s| Ok((20. - s) / 2.)),
    )?
    .generation(TickGeneration::function(|_| {
        Ok(TickPositions::Data(vec![24., 4.]))
    }));
    let source = Plot::scatter(N::new("x", [0., 10.]), N::new("y", [0., 1.]))
        .x_limits(0., 10.)
        .secondary_axis(secondary)?;
    let base = Canvas::grid(1, 1)?
        .size(500, 300)
        .panel(0, 0, source)?
        .render()?;
    let axis = Axis::from_panel((0, 0), AxisRef::secondary(AxisSide::Top, 0));
    let copy = copy_axis(&base, axis, 400., 80.)?;
    // Secondary value 4 is at primary x=8. Value 24 is outside the panel.
    let tick = copied_tick(&copy, 320.)?;
    assert_eq!(tick.axis(), &AxisRef::secondary(AxisSide::Top, 0));
    assert_eq!(
        (tick.source_index(), tick.value()),
        (1, Some(&AxisValue::Numeric(4.)))
    );
    Ok(())
}

#[test]
fn frozen_secondary_band_reuses_minor_labels_inherited_from_a_range_peer() -> Result<()> {
    use lichtung_plot::{
        composition::Placement,
        coordinates::{AxisSide, MinorTicks, SecondaryAxis, Ticks},
        scales::RangeShare,
        NumericFormat, NumericValues, Plot,
    };
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    );
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let peer = SecondaryAxis::independent(AxisSide::Top);
    let frozen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let guard = frozen.clone();
    let minor = MinorTicks::positions([25.])?.show_labels(true).format(Some(
        NumericFormat::default().value_function(move |_| {
            assert!(!guard.load(std::sync::atomic::Ordering::Relaxed));
            Ok("shared-minor".into())
        }),
    ));
    let authored = peer
        .clone()
        .limits(0., 100.)?
        .generation(TickGeneration::function(|_| Ok(vec![10., 90.].into())))
        .minor_ticks(minor);
    let base = Canvas::grid(1, 2)?
        .size(1000, 400)
        .panel(0, 0, plot.clone().secondary_axis(peer)?)?
        .panel(0, 1, plot.secondary_axis(authored)?)?
        .range_group_with(top.clone(), RangeShare::Ticks, [(0, 0), (0, 1)])?
        .render()?;
    frozen.store(true, std::sync::atomic::Ordering::Relaxed);
    let copy = Ticks::minor(&Axis::from_panel((0, 0), top)).show_labels(true);
    let composed = base.compose([Placement::at(&copy, (10., 100.))?])?;
    let count = |out: &lichtung_plot::Output| -> Result<usize> {
        let svg = out.encode(Format::svg().preserve_text(true))?;
        let xml = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        Ok(xml
            .descendants()
            .filter(|n| n.has_tag_name("text") && n.text() == Some("shared-minor"))
            .count())
    };
    assert_eq!(count(&base)?, 2);
    assert_eq!(count(composed.output())?, 3);
    Ok(())
}

#[test]
fn a_borrowed_secondary_axis_distinguishes_the_two_folds_of_local_time() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, AxisValue},
        data::{Date, LocalTimestamp, TimeValues, TimeZone},
        elements::Overlay,
        NumericValues as N, Plot,
    };
    let zone = TimeZone::iana("America/New_York")?;
    let at = |hour, minute, fold| {
        zone.resolve_local(
            LocalTimestamp::new(Date::new(2024, 11, 3)?, hour, minute, 0, 0)?,
            Some(fold),
        )
    };
    let (lo, hi) = (at(1, 0, 0)?, at(2, 0, 1)?);
    let early = at(1, 30, 0)?;
    let later = at(1, 30, 1)?;
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let line = Plot::line(
        TimeValues::new("time", [lo.clone(), hi.clone()])?,
        N::new("value", [0., 1.]),
    )
    .x_limits(lo, hi)
    .x_ticks(vec![
        (early.clone(), Text::new("early")),
        (later.clone(), Text::new("late")),
    ]);
    let plot = Plot::scatter(N::new("x", [0., 1.]), N::new("y", [0., 1.]))
        .overlay_with(line, Overlay::default().x_axis(top.clone()))?;
    let base = Canvas::grid(1, 1)?
        .size(500, 300)
        .panel(0, 0, plot)?
        .render()?;
    let copy = copy_axis(&base, Axis::from_panel((0, 0), top.clone()), 400., 80.)?;
    for (slot, x, instant) in [(0, 100., early), (1, 300., later)] {
        let tick = copied_tick(&copy, x)?;
        assert_eq!(tick.axis(), &top);
        assert_eq!(tick.source_index(), slot);
        assert_eq!(tick.value(), Some(&AxisValue::Instant(instant)));
    }
    Ok(())
}
