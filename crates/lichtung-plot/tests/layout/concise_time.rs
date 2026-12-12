use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use lichtung_plot::coordinates::{
    AxisOptions, AxisRef, AxisSide, AxisTick, CalendarUnit, SecondaryAxis, TimeFormat,
    TimeGranularity, TimeTickPositions, TimeTicks,
};
use lichtung_plot::data::{
    Date, DateValues, Duration, DurationUnit, DurationValues, LocalTimestamp, TimeValues, TimeZone,
    Timestamp,
};
use lichtung_plot::elements::Overlay;
use lichtung_plot::layout::{FacetSpec, PanelPath, RectRef};
use lichtung_plot::output::{Format, PngOptions};
use lichtung_plot::scales::RangeShare;
use lichtung_plot::{Canvas, CategoryValues, NumericValues, Plot};

fn svg(output: &lichtung_plot::Output) -> String {
    String::from_utf8(
        output
            .encode(Format::svg().preserve_text(true))
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

fn text_y_positions(svg: &str, needle: &str) -> Vec<f64> {
    let mut ys = Vec::new();
    let doc = roxmltree::Document::parse(svg).expect("valid SVG");
    for node in doc.descendants() {
        if node.tag_name().name() != "text" {
            continue;
        }
        let content: String = node
            .descendants()
            .filter(roxmltree::Node::is_text)
            .filter_map(|n| n.text())
            .collect();
        if content.trim() == needle {
            if let Some(y) = node.attribute("y").and_then(|v| v.parse::<f64>().ok()) {
                ys.push(y);
            }
        }
    }
    ys
}

#[test]
fn concise_leap_day_clearance_and_show_context_toggle() {
    let dates = DateValues::ymd(
        "day",
        [(2024, 2, 28), (2024, 2, 29), (2024, 3, 1), (2024, 3, 2)],
    )
    .unwrap();
    let ys = NumericValues::new("value", [1.0, 2.5, 2.0, 3.0]);

    let frame = Plot::line(dates.clone(), ys.clone())
        .x_limits(
            Date::new(2024, 2, 28).unwrap(),
            Date::new(2024, 3, 2).unwrap(),
        )
        .x_tick_generation(
            TimeTicks::calendar(CalendarUnit::Day)
                .format(TimeFormat::concise().locale("fr").unwrap()),
        )
        .x_label("Date")
        .size(900, 380)
        .render_for_picking()
        .unwrap();
    let with_ctx = frame.output();
    let bounds = context_bounds(&frame, &AxisRef::X);
    let svg_ctx = svg(with_ctx);
    assert!(svg_ctx.contains("28 févr."));
    assert!(svg_ctx.contains(">29<"));
    assert!(svg_ctx.contains("1 mars"));
    assert!(svg_ctx.contains(">2024<"));

    // Verify strict vertical non-overlapping ordering on bottom axis (SVG y increases downward):
    // tick labels < axis title ("Date") < axis context note ("2024").
    let tick_ys = text_y_positions(&svg_ctx, "29");
    let title_ys = text_y_positions(&svg_ctx, "Date");
    let ctx_ys = text_y_positions(&svg_ctx, "2024");
    assert_eq!(tick_ys.len(), 1);
    assert_eq!(title_ys.len(), 1);
    assert_eq!(ctx_ys.len(), 1);
    assert!(
        tick_ys[0] < title_ys[0] && title_ys[0] < ctx_ys[0],
        "expected ticks ({}) < title ({}) < context ({})",
        tick_ys[0],
        title_ys[0],
        ctx_ys[0]
    );

    // Outlined SVG and PNG both succeed from the frozen output.
    assert!(!with_ctx.encode(Format::svg()).unwrap().is_empty());
    assert!(!with_ctx.encode(PngOptions::default()).unwrap().is_empty());

    // show_context(false) distributes year into tick 0 and frees the extra bottom context gutter.
    let without_ctx = Plot::line(dates, ys)
        .x_limits(
            Date::new(2024, 2, 28).unwrap(),
            Date::new(2024, 3, 2).unwrap(),
        )
        .x_tick_generation(
            TimeTicks::calendar(CalendarUnit::Day).format(
                TimeFormat::concise()
                    .locale("fr")
                    .unwrap()
                    .show_context(false),
            ),
        )
        .x_label("Date")
        .size(900, 380)
        .render()
        .unwrap();
    let svg_no_ctx = svg(&without_ctx);
    assert!(svg_no_ctx.contains("28 févr. 2024"));
    assert!(text_y_positions(&svg_no_ctx, "2024").is_empty());

    let area_with = with_ctx
        .layout_report()
        .unwrap()
        .rect(&RectRef::plot_area(PanelPath::root()))
        .unwrap();
    assert!(bounds.top() > area_with.top() + area_with.height());
    let area_without = without_ctx
        .layout_report()
        .unwrap()
        .rect(&RectRef::plot_area(PanelPath::root()))
        .unwrap();
    assert!(
        area_with.height() < area_without.height(),
        "axis context note must reserve real bottom gutter: with={} without={}",
        area_with.height(),
        area_without.height()
    );
}

#[test]
fn concise_function_admits_only_actual_slots_and_caches_each_assigned_span() {
    use std::sync::Mutex;
    let start = Date::new(2024, 1, 1).unwrap();
    let end = Date::new(2024, 12, 31).unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let render = |slot| {
        let calls = calls.clone();
        let format = TimeFormat::concise()
            .formats([(slot, "\u{10ffff}")])
            .unwrap()
            .zero_formats([(slot, "\u{10ffff}")])
            .unwrap();
        Plot::line(
            DateValues::ymd("date", [(2024, 1, 1), (2024, 12, 31)]).unwrap(),
            NumericValues::new("v", [1., 2.]),
        )
        .x_limits(start, end)
        .x_tick_generation(
            TimeTicks::function(move |ctx| {
                assert_eq!(ctx.date_domain(), Some((start, end)));
                calls.lock().unwrap().push(ctx.span_pixels().to_bits());
                Ok(TimeTickPositions::Dates(vec![
                    start,
                    Date::new(2024, 2, 1)?,
                    Date::new(2024, 3, 1)?,
                ]))
            })
            .format(format),
        )
        .size(800, 380)
        .render()
    };
    let output = render(TimeGranularity::Day).unwrap();
    let before = calls.lock().unwrap().clone();
    assert!(!before.is_empty());
    assert_eq!(
        before
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        before.len()
    );
    output.encode(Format::png()).unwrap();
    output.encode(Format::svg().preserve_text(true)).unwrap();
    assert_eq!(*calls.lock().unwrap(), before);
    let err = render(TimeGranularity::Month).unwrap_err();
    assert!(err.to_string().contains("10FFFF"), "{err}");
}

fn context_bounds(
    frame: &lichtung_plot::elements::PickFrame,
    axis: &AxisRef,
) -> lichtung_plot::layout::Rect {
    let owners = frame
        .elements()
        .iter()
        .filter(|element| element.parts().iter().any(|part| part.axis() == Some(axis)))
        .collect::<Vec<_>>();
    assert_eq!(owners.len(), 1, "{axis:?}");
    let bounds = owners[0].visible_bounds().unwrap();
    assert_eq!(owners[0].parts()[0].visible_bounds(), Some(bounds));
    assert_eq!(owners[0].parts()[0].ink_bounds(), owners[0].ink_bounds());
    let hits = frame
        .hit_test_with_radius(
            (
                bounds.left() + bounds.width() / 2.,
                bounds.top() + bounds.height() / 2.,
            ),
            bounds.height().min(bounds.width()),
        )
        .unwrap();
    assert!(hits.iter().any(|h| h
        .element()
        .is_some_and(|e| e.draw_order() == owners[0].draw_order())));
    bounds
}

#[test]
fn concise_vertical_context_has_measured_ink_outside_the_panel() {
    for format in [
        TimeFormat::concise(),
        TimeFormat::concise().locale("fr").unwrap(),
    ] {
        let frame = Plot::line(
            NumericValues::new("value", [1., 2., 3., 4.]),
            DateValues::ymd(
                "day",
                [(2024, 2, 28), (2024, 2, 29), (2024, 3, 1), (2024, 3, 2)],
            )
            .unwrap(),
        )
        .y_limits(
            Date::new(2024, 2, 28).unwrap(),
            Date::new(2024, 3, 2).unwrap(),
        )
        .y_tick_generation(TimeTicks::calendar(CalendarUnit::Day).format(format))
        .y_label("Dates")
        .size(720, 480)
        .render_for_picking()
        .unwrap();
        let area = frame
            .output()
            .layout_report()
            .unwrap()
            .rect(&RectRef::plot_area(PanelPath::root()))
            .unwrap();
        let note = context_bounds(&frame, &AxisRef::Y);
        assert!(note.left() >= 0. && note.left() + note.width() < area.left());
    }
}

#[test]
fn concise_dst_fallback_uses_the_source_zone() {
    let ny = TimeZone::iana("America/New_York").unwrap();
    let local = LocalTimestamp::new(Date::new(2024, 11, 3).unwrap(), 1, 30, 0, 0).unwrap();
    let first = ny.resolve_local(local, Some(0)).unwrap();
    let second = ny.resolve_local(local, Some(1)).unwrap();
    let f_cb = first.clone();
    let s_cb = second.clone();
    let dst_out = Plot::scatter(
        TimeValues::nullable("t", [Some(first.clone()), Some(second.clone())]).unwrap(),
        NumericValues::new("y", [1.0, 2.0]),
    )
    .x_limits(first, second)
    .x_tick_generation(
        TimeTicks::function(move |ctx| {
            assert_eq!(ctx.display_zone(), Some(&ny));
            let (lo, hi) = ctx.instant_domain().unwrap();
            assert_eq!(
                (lo.unix_ns(), hi.unix_ns()),
                (f_cb.unix_ns(), s_cb.unix_ns())
            );
            Ok(TimeTickPositions::Instants(vec![
                f_cb.clone(),
                s_cb.clone(),
            ]))
        })
        .format(TimeFormat::concise()),
    )
    .size(640, 360)
    .render()
    .unwrap();
    let dst_svg = svg(&dst_out);
    assert!(dst_svg.contains("01:30-04:00"));
    assert!(dst_svg.contains("01:30-05:00"));
    assert!(dst_svg.contains("America/New_York"));
}

#[test]
fn concise_nanosecond_callback_preserves_positions_and_never_replays() {
    let base_ns: i128 = 1_800_000_000_000_000_000;
    let t0 = Timestamp::from_unix_ns(base_ns).unwrap();
    let t1 = Timestamp::from_unix_ns(base_ns + 1).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = Arc::clone(&calls);
    let ns_out = Plot::scatter(
        TimeValues::unix_ns("t", [Some(base_ns), Some(base_ns + 1)]).unwrap(),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .x_limits(t0, t1)
    .x_tick_generation(
        TimeTicks::function(move |ctx| {
            calls_ref.fetch_add(1, Ordering::SeqCst);
            let (lo, hi) = ctx.instant_domain().unwrap();
            Ok(TimeTickPositions::Instants(vec![lo.clone(), hi.clone()]))
        })
        .format(TimeFormat::concise()),
    )
    .size(640, 360)
    .render()
    .unwrap();
    let after_render = calls.load(Ordering::SeqCst);
    assert!(after_render >= 1);
    let ns_svg = svg(&ns_out);
    let _ = ns_out.encode(PngOptions::default()).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), after_render);
    assert!(ns_svg.contains(".000000000"));
    assert!(ns_svg.contains(".000000001"));
}

#[test]
fn concise_localized_december_to_january() {
    let cross_dates = DateValues::ymd(
        "d",
        [(2024, 11, 1), (2024, 12, 1), (2025, 1, 1), (2025, 2, 1)],
    )
    .unwrap();
    let cross_out = Plot::line(cross_dates, NumericValues::new("y", [1.0, 2.0, 3.0, 4.0]))
        .x_limits(
            Date::new(2024, 11, 1).unwrap(),
            Date::new(2025, 2, 1).unwrap(),
        )
        .x_tick_generation(
            TimeTicks::calendar(CalendarUnit::Month)
                .format(TimeFormat::concise().locale("de").unwrap()),
        )
        .size(640, 360)
        .render()
        .unwrap();
    let cross_svg = svg(&cross_out);
    assert!(cross_svg.contains("2024"));
    assert!(cross_svg.contains("2025"));
    assert!(cross_svg.contains("Dez"));
}

fn leap_dates() -> DateValues {
    DateValues::ymd(
        "day",
        [(2024, 2, 28), (2024, 2, 29), (2024, 3, 1), (2024, 3, 2)],
    )
    .unwrap()
}

fn ys() -> NumericValues {
    NumericValues::new("value", [1., 2., 3., 4.])
}

fn daily(format: TimeFormat) -> TimeTicks {
    TimeTicks::calendar(CalendarUnit::Day).format(format)
}

#[test]
fn concise_verbatim_ticks_bypass_the_locator_and_context() {
    let plot = Plot::line(leap_dates(), ys()).x_limits(
        Date::new(2024, 2, 28).unwrap(),
        Date::new(2024, 3, 2).unwrap(),
    );
    let generation = TimeTicks::function(|_| panic!("verbatim ticks must bypass the locator"))
        .format(TimeFormat::concise());
    let ticks = vec![
        AxisTick::new(Date::new(2024, 2, 28).unwrap(), "%Y begin"),
        AxisTick::new(Date::new(2024, 3, 2).unwrap(), "finish"),
    ];
    for candidate in [
        plot.clone()
            .x_tick_generation(generation.clone())
            .x_ticks(ticks.clone()),
        plot.x_ticks(ticks).x_tick_generation(generation),
    ] {
        let text = svg(&candidate.render().unwrap());
        assert!(text.contains(">%Y begin<") && text.contains(">finish<"));
        assert!(!text.contains(">2024<"));
    }
}

#[test]
fn concise_duration_rejection_identifies_the_axis() {
    let durs =
        DurationValues::from_units("dur", [Some(0), Some(10)], DurationUnit::Second).unwrap();
    let policy = TimeTicks::elapsed(Duration::from_secs(2))
        .unwrap()
        .format(TimeFormat::concise());
    let values = NumericValues::new("v", [1., 2.]);
    let x = Plot::scatter(durs.clone(), values.clone())
        .x_tick_generation(policy.clone())
        .render()
        .unwrap_err();
    let y = Plot::scatter(values, durs)
        .y_tick_generation(policy)
        .render()
        .unwrap_err();
    for (error, axis) in [(x, "x-axis"), (y, "y-axis")] {
        let message = error.to_string();
        assert!(
            message.contains(axis) && message.contains("duration"),
            "{error}"
        );
    }
}

#[test]
fn concise_secondary_axis_measures_and_picks_its_own_note() {
    let top_layer = Plot::line(leap_dates(), ys()).x_limits(
        Date::new(2024, 2, 28).unwrap(),
        Date::new(2024, 3, 2).unwrap(),
    );
    let format = TimeFormat::concise()
        .locale("fr")
        .unwrap()
        .context_formats([(TimeGranularity::Day, "Année %Y")])
        .unwrap();
    let frame = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Top)
            .options(AxisOptions::default().time_generation(daily(format)))
            .unwrap()
            .label("Top Date"),
    )
    .unwrap()
    .overlay_with(top_layer, Overlay::default().x_axis(AxisSide::Top))
    .unwrap()
    .size(810, 440)
    .render_for_picking()
    .unwrap();
    let note = context_bounds(
        &frame,
        &AxisRef::Secondary {
            side: AxisSide::Top,
            index: 0,
        },
    );
    let text = svg(frame.output());
    assert!(text.contains("28 févr.") && text.contains("Année 2024"));
    let title = text_y_positions(&text, "Top Date");
    assert_eq!(title.len(), 1);
    assert!(note.top() + note.height() < title[0]);
}

#[test]
fn concise_drawing_preserves_generated_context() {
    use lichtung_plot::elements::{Element, Layer};
    let frame = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .add(
            Layer::new([Element::point()])
                .x(leap_dates())
                .unwrap()
                .y(ys())
                .unwrap(),
        )
        .unwrap()
        .x_tick_generation(daily(TimeFormat::concise()))
        .size(810, 440)
        .render_for_picking()
        .unwrap();
    context_bounds(&frame, &AxisRef::X);
    assert!(svg(frame.output()).contains(">2024<"));
}

#[test]
fn concise_facets_retain_separate_owners() {
    let dates = DateValues::ymd(
        "day",
        [(2024, 2, 28), (2024, 3, 2), (2024, 2, 28), (2024, 3, 2)],
    )
    .unwrap();
    let frame = Plot::scatter(dates, ys())
        .facet(
            FacetSpec::wrap(
                CategoryValues::new("group", ["A", "A", "B", "B"]).unwrap(),
                2,
            )
            .unwrap(),
        )
        .x_limits(
            Date::new(2024, 2, 28).unwrap(),
            Date::new(2024, 3, 2).unwrap(),
        )
        .x_tick_generation(daily(TimeFormat::concise()))
        .size(1160, 380)
        .render_for_picking()
        .unwrap();
    let owners = frame
        .elements()
        .iter()
        .filter(|el| el.parts().iter().any(|p| p.axis() == Some(&AxisRef::X)))
        .collect::<Vec<_>>();
    assert_eq!(owners.len(), 2);
    assert_ne!(owners[0].panel(), owners[1].panel());
    assert_eq!(text_y_positions(&svg(frame.output()), "2024").len(), 2);
}

#[test]
fn concise_range_share_ticks_requires_the_same_presentation() {
    let line = |locale| {
        Plot::line(leap_dates(), ys())
            .x_tick_generation(daily(TimeFormat::concise().locale(locale).unwrap()))
    };
    let render = |other| {
        Canvas::grid(1, 2)
            .unwrap()
            .panel(0, 0, line("fr"))
            .unwrap()
            .panel(0, 1, line(other))
            .unwrap()
            .range_group_with(AxisRef::X, RangeShare::Ticks, [(0, 0), (0, 1)])
            .unwrap()
            .size(1280, 380)
            .render()
    };
    assert_eq!(
        text_y_positions(&svg(&render("fr").unwrap()), "2024").len(),
        2
    );
    let error = render("de").unwrap_err();
    assert!(
        error.to_string().contains("temporal tick policies"),
        "{error}"
    );
}

#[test]
fn concise_hidden_labels_skip_context_ink_and_glyphs() {
    use lichtung_plot::text::{TextLayout, TextVisibility};
    let format = TimeFormat::concise()
        .context_formats([(TimeGranularity::Day, "\u{10ffff}")])
        .unwrap();
    let frame = Plot::line(leap_dates(), ys())
        .x_tick_generation(daily(format))
        .x_tick_text_layout(TextLayout::default().visibility(TextVisibility::hidden()))
        .render_for_picking()
        .unwrap();
    assert!(!svg(frame.output()).contains("02-28"));
    assert!(!frame
        .elements()
        .iter()
        .flat_map(lichtung_plot::elements::PickedElement::parts)
        .any(|p| p.axis() == Some(&AxisRef::X)));
}

#[test]
fn concise_shared_secondary_ticks_compare_the_effective_source_zone() {
    let panel = |zone: TimeZone| {
        let t = |ns| {
            Timestamp::from_unix_ns(ns)
                .unwrap()
                .with_zone(Some(zone.clone()))
                .unwrap()
        };
        let times = TimeValues::new("t", [t(0), t(60_000_000_000)]).unwrap();
        let layer = Plot::line(times, NumericValues::new("y", [0., 1.]));
        Plot::scatter(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("y", [0., 1.]),
        )
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .options(AxisOptions::default().time_generation(
                    TimeTicks::calendar(CalendarUnit::Minute).format(TimeFormat::concise()),
                ))
                .unwrap(),
        )
        .unwrap()
        .overlay_with(layer, Overlay::default().x_axis(AxisSide::Top))
        .unwrap()
    };
    let error = Canvas::grid(1, 2)
        .unwrap()
        .panel(0, 0, panel(TimeZone::utc()))
        .unwrap()
        .panel(0, 1, panel(TimeZone::iana("Asia/Tokyo").unwrap()))
        .unwrap()
        .range_group_with(
            AxisRef::secondary(AxisSide::Top, 0),
            RangeShare::Ticks,
            [(0, 0), (0, 1)],
        )
        .unwrap()
        .size(1100, 400)
        .render()
        .unwrap_err();
    assert!(error.to_string().contains("display zones"), "{error}");
}

#[test]
fn concise_secondary_right_reserves_the_full_measured_stack() {
    let layer = Plot::line(ys(), leap_dates()).y_limits(
        Date::new(2024, 2, 28).unwrap(),
        Date::new(2024, 3, 2).unwrap(),
    );
    let format = TimeFormat::concise()
        .formats([(TimeGranularity::Day, "Observation %m-%d")])
        .unwrap()
        .zero_formats([(TimeGranularity::Day, "Observation %m-%d")])
        .unwrap();
    let frame = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Right)
            .options(AxisOptions::default().time_generation(daily(format)))
            .unwrap()
            .label("Date"),
    )
    .unwrap()
    .overlay_with(layer, Overlay::default().y_axis(AxisSide::Right))
    .unwrap()
    .size(800, 460)
    .render_for_picking()
    .unwrap();
    let note = context_bounds(&frame, &AxisRef::secondary(AxisSide::Right, 0));
    let area = frame
        .output()
        .layout_report()
        .unwrap()
        .rect(&RectRef::plot_area(PanelPath::root()))
        .unwrap();
    assert!(note.left() + note.width() <= 800.);
    assert!(note.left() > area.left() + area.width() + note.height());
    assert!(svg(frame.output()).contains("Observation 02-29"));
}

#[test]
fn concise_stride_skips_unselected_glyphs() {
    use lichtung_plot::plots::LabelEndpoints;
    use lichtung_plot::text::{TextLayout, TextVisibility};
    let format = TimeFormat::concise()
        .formats([(TimeGranularity::Day, "\u{10ffff}")])
        .unwrap();
    let out = Plot::line(leap_dates(), ys())
        .x_limits(
            Date::new(2024, 2, 28).unwrap(),
            Date::new(2024, 3, 2).unwrap(),
        )
        .x_tick_generation(daily(format))
        .x_tick_text_layout(
            TextLayout::default()
                .visibility(TextVisibility::every(2, 0, LabelEndpoints::None).unwrap()),
        )
        .render()
        .unwrap();
    let text = svg(&out);
    assert!(text.contains("02-28") && text.contains("03-01"));
}
