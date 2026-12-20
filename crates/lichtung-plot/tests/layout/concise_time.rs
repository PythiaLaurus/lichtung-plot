use std::sync::Arc;

use lichtung_plot::coordinates::{
    AxisOptions, AxisRef, AxisSide, CalendarUnit, SecondaryAxis, TimeFormat, TimeGranularity,
    TimeTickPositions, TimeTicks,
};
use lichtung_plot::data::{Date, DateValues, TimeValues, Timestamp};
use lichtung_plot::elements::Overlay;
use lichtung_plot::layout::{PanelPath, RectRef};
use lichtung_plot::output::Format;
use lichtung_plot::{NumericValues, Plot, TextTarget};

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
    text_positions(svg, needle, "y")
}

fn text_positions(svg: &str, needle: &str, coordinate: &str) -> Vec<f64> {
    let mut positions = Vec::new();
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
            if let Some(position) = node
                .attribute(coordinate)
                .and_then(|v| v.parse::<f64>().ok())
            {
                positions.push(position);
            }
        }
    }
    positions
}

#[test]
fn concise_leap_day_clearance_and_show_context_toggle() {
    let plot = Plot::line(leap_dates(), ys())
        .x_limits(
            Date::new(2024, 2, 28).unwrap(),
            Date::new(2024, 3, 2).unwrap(),
        )
        .x_label("Date")
        .size(900, 380);
    let format = TimeFormat::concise().locale("fr").unwrap();
    let frame = plot
        .clone()
        .x_tick_generation(daily(format.clone()))
        .render_for_picking()
        .unwrap();
    let with_ctx = frame.output();
    let bounds = context_bounds(&frame, &AxisRef::X);
    let svg_ctx = svg(with_ctx);
    let frame_box = panel(with_ctx);
    for (index, x) in [
        (0, frame_box.left()),
        (3, frame_box.left() + frame_box.width()),
    ] {
        let ink = with_ctx
            .text_metrics(TextTarget::tick_label(AxisRef::X, index))
            .unwrap()
            .page_text_ink_bounds()
            .unwrap();
        assert!(
            (ink.left() + ink.width() / 2. - x).abs() < 0.01,
            "{ink:?} at {x}"
        );
    }
    // SVG y increases downwards: tick, then title, then context.
    let tick_ys = text_y_positions(&svg_ctx, "29");
    let title_ys = text_y_positions(&svg_ctx, "Date");
    let ctx_ys = text_y_positions(&svg_ctx, "2024");
    assert_eq!(tick_ys.len(), 1);
    assert_eq!(title_ys.len(), 1);
    assert_eq!(ctx_ys.len(), 1);
    assert!(tick_ys[0] < title_ys[0] && title_ys[0] < ctx_ys[0]);

    let without_ctx = plot
        .x_tick_generation(daily(format.show_context(false)))
        .render()
        .unwrap();
    let svg_no_ctx = svg(&without_ctx);
    assert!(svg_no_ctx.contains("28 févr. 2024"));
    assert!(text_y_positions(&svg_no_ctx, "2024").is_empty());

    let area_with = panel(with_ctx);
    assert!(bounds.top() > area_with.top() + area_with.height());
    assert!(area_with.height() < panel(&without_ctx).height());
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
    render(TimeGranularity::Day).unwrap();
    let before = calls.lock().unwrap().clone();
    assert!(!before.is_empty());
    assert_eq!(
        before
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        before.len()
    );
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
    let axis = AxisRef::secondary(AxisSide::Top, 0);
    let note = context_bounds(&frame, &axis);
    let text = svg(frame.output());
    for (target, source) in [
        (TextTarget::time_context(axis.clone()), "Année 2024"),
        (TextTarget::tick_label(axis, 0), "28 févr."),
    ] {
        let metrics = frame.output().text_metrics(target).unwrap();
        let y = metrics.lines()[0].page_baseline().unwrap()[0].1;
        assert_eq!(text_y_positions(&text, source), [y]);
    }
    let title = text_y_positions(&text, "Top Date");
    assert_eq!(title.len(), 1);
    assert!(note.top() + note.height() < title[0]);
}

fn month_starts(format: TimeFormat) -> TimeTicks {
    TimeTicks::function(|_| {
        Ok(TimeTickPositions::Dates(vec![
            Date::new(2024, 1, 1)?,
            Date::new(2024, 2, 1)?,
            Date::new(2024, 3, 1)?,
        ]))
    })
    .format(format)
}

fn year_data() -> DateValues {
    DateValues::ymd("d", [(2024, 1, 1), (2024, 12, 31)]).unwrap()
}

fn month_anchors(output: &lichtung_plot::Output, horizontal: bool) -> [f64; 3] {
    let text = svg(output);
    let coord = if horizontal { "x" } else { "y" };
    ["01", "02", "03"].map(|label| {
        let positions = text_positions(&text, label, coord);
        assert_eq!(positions.len(), 1, "expected one {label} label");
        positions[0]
    })
}

fn panel(output: &lichtung_plot::Output) -> lichtung_plot::layout::Rect {
    output
        .layout_report()
        .unwrap()
        .rect(&RectRef::plot_area(PanelPath::root()))
        .unwrap()
}

#[test]
fn temporal_callback_keeps_month_spacing_on_x_and_reversed_y() {
    let lo = Date::new(2024, 1, 1).unwrap();
    let hi = Date::new(2024, 12, 31).unwrap();
    let values = NumericValues::new("y", [8.5, 9.]);
    let check = |positions: [f64; 3], span: f64| {
        let [jan, feb, mar] = positions;
        // The endpoint keeps the same date projection as its neighbors.
        assert!((feb - jan - span * 31. / 365.).abs() < 2., "{positions:?}");
        assert!((mar - feb - span * 29. / 365.).abs() < 2., "{positions:?}");
    };
    let render_x = |format: TimeFormat| {
        let out = Plot::line(year_data(), values.clone())
            .x_limits(lo, hi)
            .x_tick_generation(month_starts(format))
            .size(800, 320)
            .render()
            .unwrap();
        let xs = month_anchors(&out, true);
        check(xs, panel(&out).width());
        xs
    };
    let pattern = render_x(TimeFormat::pattern("%m").unwrap());
    let concise = render_x(TimeFormat::concise());
    for (a, b) in pattern.into_iter().zip(concise) {
        assert!((a - b).abs() < 1., "{pattern:?} vs {concise:?}");
    }
    let y = Plot::line(values, year_data())
        .y_limits(lo, hi)
        .y_tick_generation(month_starts(TimeFormat::pattern("%m").unwrap()))
        .y_reversed(true)
        .size(480, 800)
        .render()
        .unwrap();
    check(month_anchors(&y, false), panel(&y).height());
}

#[test]
fn temporal_secondary_projects_months_on_its_own_spine() {
    let lo = Date::new(2024, 1, 1).unwrap();
    let hi = Date::new(2024, 12, 31).unwrap();
    let layer = Plot::line(year_data(), NumericValues::new("v", [1., 2.]));
    let out = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 2.]),
    )
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Top)
            .options(
                AxisOptions::default()
                    .axis_limits(lo.into(), hi.into())
                    .unwrap()
                    .time_generation(month_starts(TimeFormat::concise())),
            )
            .unwrap(),
    )
    .unwrap()
    .overlay_with(layer, Overlay::default().x_axis(AxisSide::Top))
    .unwrap()
    .size(800, 400)
    .render()
    .unwrap();
    let [jan, feb, mar] = month_anchors(&out, true);
    let span = panel(&out).width();
    assert!(feb - jan > span / 25.);
    assert!((mar - feb - span * 29. / 365.).abs() < 2.);
}

#[test]
fn temporal_only_automatic_may_reduce_density_for_wide_labels() {
    let first = Date::new(2024, 1, 1).unwrap();
    let last = Date::new(2024, 1, 4).unwrap();
    let plot = Plot::line(
        DateValues::new("day", [first, last]).unwrap(),
        NumericValues::new("n", [1., 2.]),
    )
    .x_limits(first, last)
    .size(470, 320);
    // At this width the first automatic lattice is daily. All four ISO
    // dates fit, including the two endpoints that need some gutter space.
    let regular = plot.clone().render().unwrap();
    let dates = svg(&regular);
    for day in 1..=4 {
        assert_eq!(
            text_positions(&dates, &format!("2024-01-{day:02}"), "x").len(),
            1
        );
    }
    // Keep the longer label unbreakable so wrapping cannot hide a fit miss.
    let format = TimeFormat::pattern("Reading%Y%m%d").unwrap();
    let auto = plot
        .clone()
        .x_tick_generation(TimeTicks::automatic().format(format.clone()))
        .render()
        .unwrap();
    let text = svg(&auto);
    let anchors = (1..=4)
        .flat_map(|day| text_positions(&text, &format!("Reading202401{day:02}"), "x"))
        .collect::<Vec<_>>();
    assert!((2..4).contains(&anchors.len()), "{anchors:?}");
    assert!(
        anchors
            .windows(2)
            .all(|pair| pair[1] - pair[0] > panel(&auto).width() / 3.),
        "{anchors:?}"
    );
    let fixed = plot.x_tick_generation(daily(format)).render().unwrap_err();
    assert!(fixed.to_string().contains("tick label"), "{fixed}");
}

const NANO_ORIGIN: i128 = 1_800_000_000_000_000_000;

fn nano_scatter<const N: usize>(
    offsets: [i128; N],
    y: [f64; N],
    concise: bool,
) -> Plot<lichtung_plot::kind::Scatter> {
    let times = TimeValues::unix_ns("t", offsets.map(|ns| Some(NANO_ORIGIN + ns))).unwrap();
    let plot = Plot::scatter(times, NumericValues::new("y", y));
    if concise {
        plot.x_tick_generation(TimeTicks::automatic().format(TimeFormat::concise()))
    } else {
        plot
    }
}

fn clock_labels(output: &lichtung_plot::Output) -> Vec<(String, f64)> {
    let text = svg(output);
    let doc = roxmltree::Document::parse(&text).unwrap();
    doc.descendants()
        .filter(|node| node.has_tag_name("text"))
        .filter_map(|node| {
            let label = node.text()?.trim();
            label.contains(':').then(|| {
                (
                    label.to_owned(),
                    node.attribute("x").unwrap().parse().unwrap(),
                )
            })
        })
        .collect()
}

#[test]
fn temporal_automatic_density_survives_endpoint_and_precision_changes() {
    // Guard the 550 px cycle with both implicit and explicitly formatted automatic ticks.
    // The wider concise axis must recover the 5 ns tick and its extra digit.
    for (width, concise) in [(550, false), (550, true), (680, true)] {
        let plot = nano_scatter([0, 10], [1., 2.], concise);
        let frame = plot.size(width, 360).render_for_picking().unwrap();
        let labels = clock_labels(frame.output());
        let minimum = if width == 680 { 3 } else { 2 };
        assert!(
            labels.len() >= minimum,
            "{width}, concise={concise}: {labels:?}"
        );
        // The automatic domain includes mark padding. Compare against
        // the final scientific projection, not the entire panel width.
        let x = |ns| {
            let t = Timestamp::from_unix_ns(NANO_ORIGIN + ns).unwrap();
            frame.project((t, 1.5)).unwrap().unwrap().0
        };
        let pitch = (x(10) - x(0)) / f64::from(u32::try_from(labels.len() - 1).unwrap());
        for pair in labels.windows(2) {
            assert!(
                (pair[1].1 - pair[0].1 - pitch).abs() < 2.,
                "{width}: {labels:?}"
            );
        }
    }
}
