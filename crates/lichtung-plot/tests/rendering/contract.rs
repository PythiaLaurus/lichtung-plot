use lichtung_plot::{NumericValues, Plot};

fn rendered_axes<K: lichtung_plot::kind::Marker>(plot: &Plot<K>) -> String {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("axes.svg");
    plot.svg_preserve_text(&path).unwrap();
    std::fs::read_to_string(path).unwrap()
}

fn tick_corner_gaps(svg: &str) -> [[f64; 2]; 2] {
    let panel = super::parse_first_clip_rect(svg);
    let bottom = panel.y + panel.height;
    let document = roxmltree::Document::parse(svg).unwrap();
    let axes = document
        .descendants()
        .find(|node| node.attribute("id") == Some("axes"))
        .unwrap();
    let mut gaps = [[f64::INFINITY; 2]; 2];
    for line in axes.children().filter(|node| node.has_tag_name("polyline")) {
        let points = line.attribute("points").unwrap();
        let (start, end) = points.split_once(' ').unwrap();
        let point = |text: &str| {
            let (x, y) = text.split_once(',').unwrap();
            (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())
        };
        let (x0, y0) = point(start);
        let (x1, y1) = point(end);
        if x0.total_cmp(&x1).is_eq() && y0 >= bottom && y1 > y0 {
            gaps[0][0] = gaps[0][0].min(x0 - panel.x);
            gaps[0][1] = gaps[0][1].min(panel.x + panel.width - x0);
        }
        if y0.total_cmp(&y1).is_eq() && x0 <= panel.x && x1 < x0 {
            gaps[1][0] = gaps[1][0].min(bottom - y0);
            gaps[1][1] = gaps[1][1].min(y0 - panel.y);
        }
    }
    assert!(gaps.iter().flatten().all(|gap| gap.is_finite()), "{gaps:?}");
    gaps
}

#[test]
fn continuous_ticks_and_grid_follow_log_and_broken_axes_in_both_directions() {
    use lichtung_plot::coordinates::{
        AxisInterval, AxisScale, TickGeneration, TickRequirement, TickSpace,
    };

    let chart = Plot::scatter(
        NumericValues::new("stimulus", [10., 100., 1000.]),
        NumericValues::new("response", [20., 80., 40.]),
    )
    .x_scale(AxisScale::Log10)
    .size(990, 630)
    .x_limits(1., 10000.)
    .y_limits(0., 100.)
    .y_breaks([AxisInterval::open(40., 70.).unwrap()])
    .unwrap();
    // At a compact height automatic fitting can select a step of 20.
    // Require both break endpoints on a ten-unit lattice with room for both.
    let fixed = chart.clone().size(990, 900).y_tick_generation(
        TickGeneration::interval(10., 0., TickSpace::Data, TickRequirement::Fixed).unwrap(),
    );
    for (chart, require_endpoints) in [(chart, false), (fixed, true)] {
        for reversed in [false, true] {
            let svg = rendered_axes(&chart.clone().x_reversed(reversed).y_reversed(reversed));
            let doc = roxmltree::Document::parse(&svg).unwrap();
            let group = |id| {
                doc.descendants()
                    .find(|n| n.attribute("id") == Some(id))
                    .unwrap()
            };
            // Match the actual tick stroke, not a potentially inset text origin.
            let lines = |id, axis: usize| {
                group(id)
                    .children()
                    .filter(|n| n.has_tag_name("polyline"))
                    .filter_map(move |n| {
                        let mut points = n
                            .attribute("points")?
                            .split_whitespace()
                            .map(|p| p.split(',').nth(axis).unwrap().parse::<f64>().unwrap());
                        let start = points.next()?;
                        (start.to_bits() == points.next()?.to_bits()).then_some((n, start))
                    })
            };
            let tick = |axis, label: &str| {
                lines("axes", axis).find_map(|(n, pos)| {
                    (n.next_sibling_element()?.text() == Some(label)).then_some(pos)
                })
            };
            let panel = super::parse_first_clip_rect(&svg);
            let marks = super::support::parse_circles(&svg);
            assert_eq!(marks.len(), 3);
            for (i, ((x, y), (lx, ly))) in marks
                .into_iter()
                .zip([("10", "20"), ("100", "80"), ("1000", "40")])
                .enumerate()
            {
                let fraction = [0.25, 0.5, 0.75][i];
                let fraction = if reversed { 1. - fraction } else { fraction };
                assert!((x - (panel.x + panel.width * fraction)).abs() < 0.001);
                for (axis, label, pos) in [(0, lx, x), (1, ly, y)] {
                    assert_eq!(tick(axis, label), Some(pos));
                    assert!(lines("grid", axis).any(|(_, p)| p.to_bits() == pos.to_bits()));
                }
            }
            assert!(tick(0, "1").is_none() && tick(0, "10k").is_none());
            assert!(tick(1, "50").is_none() && tick(1, "60").is_none());
            if require_endpoints {
                let end = tick(1, "70").expect("upper endpoint of an open break");
                assert!(lines("grid", 1).any(|(_, p)| p.to_bits() == end.to_bits()));
            }
        }
    }
}

fn tick_count(svg: &str, channel: usize) -> usize {
    let panel = super::parse_first_clip_rect(svg);
    let bottom = panel.y + panel.height;
    let doc = roxmltree::Document::parse(svg).unwrap();
    let axes = doc
        .descendants()
        .find(|node| node.attribute("id") == Some("axes"))
        .unwrap();
    axes.children()
        .filter(|node| node.has_tag_name("polyline"))
        .filter(|line| {
            let points = line.attribute("points").unwrap();
            let (start, end) = points.split_once(' ').unwrap();
            let point = |text: &str| {
                let (x, y) = text.split_once(',').unwrap();
                (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())
            };
            let (x0, y0) = point(start);
            let (x1, y1) = point(end);
            if channel == 0 {
                x0.total_cmp(&x1).is_eq() && y0 >= bottom && y1 > y0
            } else {
                y0.total_cmp(&y1).is_eq() && x0 <= panel.x && x1 < x0
            }
        })
        .count()
}

fn assert_explicit_and_target_corner_avoidance(values: [f64; 5]) {
    use lichtung_plot::coordinates::{AxisScale, TickGeneration};
    use lichtung_plot::theme::{FrameSides, FrameTheme};
    use lichtung_plot::Theme;

    let limited = Plot::scatter(
        NumericValues::new("x", values),
        NumericValues::new("y", values),
    )
    .size(1200, 800)
    .x_limits(0., 10.)
    .y_limits(0., 10.);
    let limited_svg = rendered_axes(&limited);
    let gaps = tick_corner_gaps(&limited_svg);
    assert!(gaps.iter().flatten().all(|gap| *gap >= 5.8), "{gaps:?}");
    let lpanel = super::parse_first_clip_rect(&limited_svg);
    let lmarks = super::support::parse_circles(&limited_svg);
    assert_eq!(lmarks.len(), values.len());
    for (value, (x, y)) in values.into_iter().zip(lmarks) {
        let fraction = value / 10.0;
        assert!((x - (lpanel.x + fraction * lpanel.width)).abs() < 0.002);
        assert!((y - (lpanel.y + (1.0 - fraction) * lpanel.height)).abs() < 0.002);
    }

    for (x_gen, y_gen, x_cap, y_cap) in [
        (
            TickGeneration::maximum(3).unwrap(),
            TickGeneration::maximum(1).unwrap(),
            3usize,
            1usize,
        ),
        (
            TickGeneration::target(5).unwrap(),
            TickGeneration::target(5)
                .unwrap()
                .maximum_count(Some(3))
                .unwrap(),
            usize::MAX,
            3usize,
        ),
    ] {
        let svg = rendered_axes(
            &limited
                .clone()
                .x_tick_generation(x_gen)
                .y_tick_generation(y_gen),
        );
        let gaps = tick_corner_gaps(&svg);
        assert!(gaps.iter().flatten().all(|gap| *gap >= 5.8), "{gaps:?}");
        assert!(tick_count(&svg, 0) <= x_cap);
        assert!(tick_count(&svg, 1) <= y_cap);
    }

    let base_theme = Theme::publication();
    let frame_stroke = base_theme.axes().get_frame().unwrap().get_stroke().clone();
    let bl_frame = FrameTheme::new(
        FrameSides::new(false, false, true, true).unwrap(),
        frame_stroke,
    )
    .unwrap();
    let bl_only = base_theme
        .customize()
        .axes(base_theme.axes().clone().frame(Some(bl_frame)).unwrap())
        .build()
        .unwrap();
    let bl_svg = rendered_axes(
        &limited
            .clone()
            .theme(bl_only)
            .x_tick_generation(TickGeneration::target(5).unwrap())
            .y_tick_generation(TickGeneration::target(5).unwrap()),
    );
    let bl_gaps = tick_corner_gaps(&bl_svg);
    assert!(bl_gaps[0][0] >= 5.8 && bl_gaps[1][0] >= 5.8, "{bl_gaps:?}");
    assert!(bl_gaps[0][1] < 0.01 && bl_gaps[1][1] < 0.01, "{bl_gaps:?}");

    let log_limited = Plot::scatter(
        NumericValues::new("x", [10., 100., 1000.]),
        NumericValues::new("y", [20., 40., 60.]),
    )
    .x_scale(AxisScale::Log10)
    .x_limits(1., 10_000.)
    .size(990, 630);
    for (gen, cap) in [
        (TickGeneration::target(5).unwrap(), usize::MAX),
        (TickGeneration::maximum(4).unwrap(), 4usize),
        (
            TickGeneration::target(5)
                .unwrap()
                .maximum_count(Some(3))
                .unwrap(),
            3usize,
        ),
    ] {
        let svg = rendered_axes(&log_limited.clone().x_tick_generation(gen));
        let gaps = tick_corner_gaps(&svg);
        assert!(gaps[0].iter().all(|gap| *gap >= 5.8), "{gaps:?}");
        assert!(tick_count(&svg, 0) <= cap);
    }
}

fn assert_preserved_endpoint_semantics(values: [f64; 5]) {
    use lichtung_plot::coordinates::{
        AxisTick, CalendarUnit, TickGeneration, TickRequirement, TickSingleton, TickSpace,
        TimeTicks,
    };
    use lichtung_plot::data::{Date, DateValues};

    let limited = Plot::scatter(
        NumericValues::new("x", values),
        NumericValues::new("y", values),
    )
    .size(1200, 800)
    .x_limits(0., 10.)
    .y_limits(0., 10.);

    let exact = limited
        .clone()
        .x_tick_generation(TickGeneration::exact_count(2, TickSpace::Data))
        .y_tick_generation(
            TickGeneration::exact_count(1, TickSpace::Data)
                .singleton(TickSingleton::Lower)
                .unwrap(),
        );
    let exact_count_svg = rendered_axes(&exact);
    let out = exact.render().unwrap();
    let area = super::parse_first_clip_rect(&exact_count_svg);
    let ink = |axis, index| {
        out.text_metrics(lichtung_plot::TextTarget::tick_label(axis, index))
            .unwrap()
            .page_text_ink_bounds()
            .unwrap()
    };
    for (index, x) in [(0, area.x), (1, area.x + area.width)] {
        let bounds = ink(lichtung_plot::coordinates::AxisRef::X, index);
        assert!(
            (bounds.left() + bounds.width() / 2. - x).abs() < 0.01,
            "{bounds:?} at {x}"
        );
    }
    let bounds = ink(lichtung_plot::coordinates::AxisRef::Y, 0);
    assert!((bounds.top() + bounds.height() / 2. - area.y - area.height).abs() < 0.01);
    let gaps = tick_corner_gaps(&exact_count_svg);
    assert!(gaps[0].iter().all(|gap| gap.abs() < 0.001), "{gaps:?}");
    assert!(gaps[1][0].abs() < 0.001, "{gaps:?}");

    let explicit_ticks_svg = rendered_axes(
        &limited
            .clone()
            .x_ticks(vec![AxisTick::new(0., "0"), AxisTick::new(10., "10")])
            .y_tick_generation(TickGeneration::additive(5.).unwrap()),
    );
    let gaps = tick_corner_gaps(&explicit_ticks_svg);
    assert!(
        gaps.iter().flatten().all(|gap| gap.abs() < 0.001),
        "{gaps:?}"
    );

    let mult_fn_svg = rendered_axes(
        &limited
            .clone()
            .x_limits(1., 8.)
            .x_tick_generation(
                TickGeneration::multiplicative(1., 2., TickRequirement::Fixed).unwrap(),
            )
            .y_tick_generation(TickGeneration::function(|_| Ok(vec![0., 5., 10.].into()))),
    );
    let gaps = tick_corner_gaps(&mult_fn_svg);
    assert!(
        gaps.iter().flatten().all(|gap| gap.abs() < 0.001),
        "{gaps:?}"
    );

    let dates = DateValues::new(
        "day",
        [
            Date::new(2024, 1, 1).unwrap(),
            Date::new(2024, 1, 5).unwrap(),
        ],
    )
    .unwrap();
    let calendar_svg = rendered_axes(
        &Plot::line(dates, NumericValues::new("y", [1., 2.]))
            .size(900, 600)
            .x_limits(
                Date::new(2024, 1, 1).unwrap(),
                Date::new(2024, 1, 5).unwrap(),
            )
            .x_tick_generation(TimeTicks::calendar(CalendarUnit::Day)),
    );
    let gaps = tick_corner_gaps(&calendar_svg);
    assert!(
        gaps[0][0].abs() < 0.001 && gaps[0][1].abs() < 0.001,
        "{gaps:?}"
    );

    let histogram = Plot::histogram(lichtung_plot::plots::HistogramInput::samples(
        NumericValues::new("x", values),
    ))
    .size(800, 600);
    let gaps = tick_corner_gaps(&rendered_axes(&histogram));
    assert!(gaps[1][0] < 5.8, "anchored zero tick: {gaps:?}");
}

#[test]
fn default_ticks_avoid_both_frame_corners_without_changing_the_display_domain() {
    let values = [0., 2.5, 5., 7.5, 10.];
    let plot = Plot::scatter(
        NumericValues::new("x", values),
        NumericValues::new("y", values),
    )
    .size(2400, 1500);
    let svg = rendered_axes(&plot);
    let gaps = tick_corner_gaps(&svg);
    assert!(gaps.iter().flatten().all(|gap| *gap >= 5.8), "{gaps:?}");

    // Verify the marks still use the original automatic [-0.5, 10.5] window.
    let panel = super::parse_first_clip_rect(&svg);
    let marks = super::support::parse_circles(&svg);
    assert_eq!(marks.len(), values.len());
    for (value, (x, y)) in values.into_iter().zip(marks) {
        let fraction = (value + 0.5) / 11.0;
        assert!((x - (panel.x + fraction * panel.width)).abs() < 0.002);
        assert!((y - (panel.y + (1.0 - fraction) * panel.height)).abs() < 0.002);
    }

    // On this reversed log axis the automatic margins put 1 and 1000
    // within one pixel of the frame. The interior decades remain legal.
    let log = Plot::scatter(
        NumericValues::new("x", [1.36, 735.]),
        NumericValues::new("y", [20., 40.]),
    )
    .x_scale(lichtung_plot::coordinates::AxisScale::Log10)
    .x_reversed(true)
    .size(990, 630);
    let gaps = tick_corner_gaps(&rendered_axes(&log));
    assert!(gaps[0].iter().all(|gap| *gap >= 5.8), "{gaps:?}");

    assert_explicit_and_target_corner_avoidance(values);
    assert_preserved_endpoint_semantics(values);
}

fn tick_theme_with(
    length: u32,
    x_major: lichtung_plot::theme::TickDirection,
    x_minor: lichtung_plot::theme::TickDirection,
    y_major: lichtung_plot::theme::TickDirection,
    y_minor: lichtung_plot::theme::TickDirection,
) -> lichtung_plot::Theme {
    let base = lichtung_plot::Theme::publication();
    let ticks = base
        .axes()
        .get_ticks()
        .unwrap()
        .clone()
        .length(length)
        .unwrap()
        .x_major_direction(x_major)
        .unwrap()
        .x_minor_direction(x_minor)
        .unwrap()
        .y_major_direction(y_major)
        .unwrap()
        .y_minor_direction(y_minor)
        .unwrap();
    base.customize()
        .axes(base.axes().clone().ticks(Some(ticks)).unwrap())
        .build()
        .unwrap()
}

#[test]
fn primary_and_secondary_ticks_follow_their_axis_and_keep_labels_outside() {
    use lichtung_plot::coordinates::{
        AxisOptions, AxisSide, AxisTick, MajorTicks, MinorTicks, SecondaryAxis,
    };
    use lichtung_plot::theme::TickDirection;

    // Distinct X (major Inward, minor Both) and Y (major Both, minor Inward).
    let mixed_xy = tick_theme_with(
        6,
        TickDirection::Inward,
        TickDirection::Both,
        TickDirection::Both,
        TickDirection::Inward,
    );
    let outward_default = tick_theme_with(
        6,
        TickDirection::Outward,
        TickDirection::Outward,
        TickDirection::Outward,
        TickDirection::Outward,
    );

    let make_sec = |side, label: &str| {
        let opts = AxisOptions::new()
            .major(MajorTicks::exact(vec![AxisTick::new(5., label)]))
            .unwrap()
            .minor_ticks(MinorTicks::positions([2.5]).unwrap());
        SecondaryAxis::independent(side)
            .options(opts.limits(0., 10.).unwrap())
            .unwrap()
    };
    let make_plot = |theme: lichtung_plot::Theme| {
        Plot::scatter(
            NumericValues::new("x", [2., 5., 8.]),
            NumericValues::new("y", [2., 5., 8.]),
        )
        .size(900, 620)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .x_ticks(vec![AxisTick::new(5., "5")])
        .y_ticks(vec![AxisTick::new(5., "5")])
        .x_minor_ticks(MinorTicks::positions([2.5]).unwrap())
        .y_minor_ticks(MinorTicks::positions([2.5]).unwrap())
        .secondary_axis(make_sec(AxisSide::Top, "T5"))
        .unwrap()
        .secondary_axis(make_sec(AxisSide::Right, "R5"))
        .unwrap()
        .theme(theme)
    };

    let mixed_plot = make_plot(mixed_xy);
    let outward_svg = rendered_axes(&make_plot(outward_default));
    let mixed_svg = rendered_axes(&mixed_plot);

    let out_panel = super::parse_first_clip_rect(&outward_svg);
    let mix_panel = super::parse_first_clip_rect(&mixed_svg);
    assert!(mix_panel.height > out_panel.height && mix_panel.width > out_panel.width);

    check_tick_segments(&mixed_svg, mix_panel);
    check_large_secondary_labels();

    let base = lichtung_plot::Theme::publication();
    let hidden = base
        .customize()
        .axes(base.axes().clone().ticks(None).unwrap())
        .build()
        .unwrap();
    let no_ticks = rendered_axes(&make_plot(hidden));
    let labels = super::parse_text_elements(&no_ticks);
    for label in ["T5", "R5"] {
        assert!(labels.iter().any(|t| t.content == label));
    }
    // The two secondary spines remain. No short or zero-length polylines
    // should be emitted in place of suppressed marks.
    let doc = roxmltree::Document::parse(&no_ticks).unwrap();
    for line in doc.descendants().filter(|n| {
        n.has_tag_name("polyline") && !n.ancestors().any(|a| a.has_attribute("clip-path"))
    }) {
        let coords = line
            .attribute("points")
            .unwrap()
            .split_whitespace()
            .map(|p| {
                let (x, y) = p.split_once(',').unwrap();
                (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())
            })
            .collect::<Vec<_>>();
        if let [(x, y), (u, v)] = coords.as_slice() {
            assert!((x - u).hypot(y - v) > 6.);
        }
    }
}

fn check_large_secondary_labels() {
    use lichtung_plot::coordinates::{
        AxisOptions, AxisRef, AxisSide, AxisTick, MajorTicks, SecondaryAxis,
    };
    use lichtung_plot::layout::{PanelPath, RectRef};
    use lichtung_plot::{theme::ReadingContext, TextTarget, Theme};
    let theme = Theme::publication()
        .for_reading(ReadingContext::Poster)
        .unwrap();
    let length = f64::from(theme.axes().get_ticks().unwrap().get_length());
    let axis = SecondaryAxis::independent(AxisSide::Top)
        .options(
            AxisOptions::new()
                .limits(0., 10.)
                .unwrap()
                .major(MajorTicks::exact(vec![AxisTick::new(5., "gyp")]))
                .unwrap(),
        )
        .unwrap()
        .label("Example");
    let output = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [1., 2.]),
    )
    .theme(theme)
    .secondary_axis(axis)
    .unwrap()
    .size(1600, 1000)
    .render()
    .unwrap();
    let panel = output
        .layout_report()
        .unwrap()
        .rect(&RectRef::plot_area(PanelPath::root()))
        .unwrap();
    let ink = |target| {
        output
            .text_metrics(target)
            .unwrap()
            .page_text_ink_bounds()
            .unwrap()
    };
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let label = ink(TextTarget::tick_label(top.clone(), 0));
    let title = ink(TextTarget::axis_title(top));
    assert!(title.top() + title.height() < label.top());
    assert!(label.top() + label.height() < panel.top() - length);
}

fn check_tick_segments(mixed_svg: &str, panel: super::support::SvgRect) {
    // Express each mark as distances along the local outward normal. Matching
    // both ends rules out grid lines, frame segments and neighboring marks.
    let doc = roxmltree::Document::parse(mixed_svg).unwrap();
    let check = |vertical: bool, at: f64, spine: f64, sign: f64, ends: [f64; 2]| {
        let matches = doc
            .descendants()
            .filter(|n| n.has_tag_name("polyline"))
            .any(|line| {
                let points = line.attribute("points").unwrap();
                let mut offsets = Vec::new();
                for p in points.split_whitespace() {
                    let (x, y) = p.split_once(',').unwrap();
                    let (a, b) = if vertical { (x, y) } else { (y, x) };
                    if (a.parse::<f64>().unwrap() - at).abs() > 0.002 {
                        return false;
                    }
                    offsets.push((b.parse::<f64>().unwrap() - spine) * sign);
                }
                offsets.sort_by(f64::total_cmp);
                offsets.len() == 2
                    && offsets.iter().zip(ends).all(|(a, b)| (a - b).abs() < 0.002)
                    && !line.ancestors().any(|n| n.has_attribute("clip-path"))
            });
        assert!(
            matches,
            "missing unclipped tick at {at}, spine {spine}, ends {ends:?}"
        );
    };
    let bottom = panel.y + panel.height;
    let right = panel.x + panel.width;
    let x = |f: f64| panel.x + panel.width * f;
    let y = |f: f64| bottom - panel.height * f;
    check(true, x(0.5), bottom, 1., [-6.4, -0.4]);
    check(true, x(0.25), bottom, 1., [-1.8, 1.8]);
    check(false, y(0.5), panel.x, -1., [-3., 3.]);
    check(false, y(0.25), panel.x, -1., [-3.6, 0.]);
    check(true, x(0.5), panel.y, -1., [-6., 0.]);
    check(true, x(0.25), panel.y, -1., [-1.8, 1.8]);
    check(false, y(0.5), right, 1., [-3., 3.]);
    check(false, y(0.25), right, 1., [-3.6, 0.]);
    let texts = super::parse_text_elements(mixed_svg);
    assert!(texts.iter().any(|t| t.content == "T5" && t.y < panel.y));
    assert!(texts.iter().any(|t| t.content == "R5" && t.x > right));
}

fn fixed_rotated_y_ticks_center_footprints_and_keep_author_anchors() {
    use lichtung_plot::{
        coordinates::AxisRef,
        layout::{PanelPath, RectRef},
        text::{TextAnchor, TextLayout, TextRotation},
        Text, TextTarget,
    };

    let rotation = TextRotation::degrees(90.).unwrap();
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2., 3.]),
        NumericValues::new("y", [2., 5., 8.]),
    )
    .size(700, 500)
    .y_limits(0., 10.)
    .y_tick_text_layout(TextLayout::default().rotation(rotation))
    .y_ticks(vec![
        (2., Text::new("lower tick")),
        (8., Text::new("upper tick")),
    ]);
    let out = plot.render().unwrap();
    let panel = out
        .layout_report()
        .unwrap()
        .rect(&RectRef::plot_area(PanelPath::root()))
        .unwrap();
    let tick_y = |value: f64| panel.top() + panel.height() * (1. - value / 10.);
    let label = out
        .text_metrics(TextTarget::tick_label(AxisRef::Y, 0))
        .unwrap();
    let bounds = label.page_ink_bounds().unwrap();
    assert!(
        (bounds.top() + bounds.height() / 2. - tick_y(2.)).abs() < 0.01,
        "{bounds:?}"
    );
    assert!(bounds.left() + bounds.width() <= panel.left() + 1. / 1024.);

    for (anchor, at_top) in [
        (TextAnchor::top_left(), true),
        (TextAnchor::bottom_right(), false),
    ] {
        let layout = TextLayout::default().rotation(rotation).anchor(anchor);
        let tick = |label: &str| Text::new(label).layout(layout.clone());
        let plot = Plot::scatter(
            NumericValues::new("x", [1., 2., 3.]),
            NumericValues::new("y", [2., 5., 8.]),
        )
        .size(700, 500)
        .y_limits(0., 10.)
        .y_tick_text_layout(layout.clone())
        .y_ticks(vec![(2., tick("lower tick")), (8., tick("upper tick"))]);
        let out = plot.render().unwrap();
        let panel = out
            .layout_report()
            .unwrap()
            .rect(&RectRef::plot_area(PanelPath::root()))
            .unwrap();
        let bounds = out
            .text_metrics(TextTarget::tick_label(AxisRef::Y, 0))
            .unwrap()
            .page_ink_bounds()
            .unwrap();
        let expected = panel.top() + panel.height() * 0.8;
        let edge = if at_top {
            bounds.top()
        } else {
            bounds.top() + bounds.height()
        };
        assert!((edge - expected).abs() < 0.01, "{anchor:?}: {bounds:?}");
        assert!(bounds.left() + bounds.width() <= panel.left() + 1. / 1024.);
    }
}

#[test]
fn generated_labels_keep_the_fitted_numeric_request() {
    use lichtung_plot::coordinates::AxisRef;
    use lichtung_plot::formatting::{NumericUnit, NumericUnitPlacement};
    use lichtung_plot::text::{TextLayout, TextOrientation, TextRotation};
    use lichtung_plot::NumericFormat;
    use lichtung_plot::TextTarget;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("formatted.svg");
    Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [0.125, 0.875]),
    )
    .size(600, 480)
    .y_tick_format(NumericFormat::default().value_function(|context| {
        let label = context.format_builtin()?;
        Ok(if context.index() == 0 {
            format!("start: {label}")
        } else {
            label
        })
    }))
    .svg_preserve_text(&path)
    .unwrap();
    let svg = std::fs::read_to_string(path).unwrap();
    let labels = super::parse_text_elements(&svg);
    assert!(labels.iter().any(|label| {
        label
            .content
            .strip_prefix("start: ")
            .is_some_and(|value| value.parse::<f64>().is_ok())
    }));

    for (lower, upper) in [(1000., 2500.), (900., 1300.)] {
        let unit = NumericUnit::new("m", NumericUnitPlacement::PerLabel);
        let format = NumericFormat::from_specifier(".3s")
            .unwrap()
            .unit(Some(unit))
            .unwrap();
        for width in [430, 620, 1120] {
            let out = Plot::scatter(
                NumericValues::new("x", [lower, upper]),
                NumericValues::new("y", [1., 2.]),
            )
            .size(width, 360)
            .x_tick_format(format.clone())
            .render()
            .unwrap();
            let mut count = 0;
            while let Ok(label) = out.text_metrics(TextTarget::tick_label(AxisRef::X, count)) {
                assert_eq!(label.lines().len(), 1, "width {width}, tick {count}");
                count += 1;
            }
            assert!(count >= 2);
        }
    }
    // Neighbouring metre and kilometre labels differ in width. Rotation
    // belongs to the complete group, even when one shorter label fits flat.
    let format = NumericFormat::from_specifier(".3s")
        .unwrap()
        .unit(Some(NumericUnit::new("m", NumericUnitPlacement::PerLabel)))
        .unwrap();
    let layout = TextLayout::default().orientation(TextOrientation::automatic_ticks(vec![
        TextRotation::horizontal(),
        TextRotation::vertical_up(),
    ]));
    let page = Plot::scatter(
        NumericValues::new("x", [900., 1300.]),
        NumericValues::new("y", [1., 2.]),
    )
    .size(355, 430)
    .x_limits(900., 1300.)
    .x_tick_generation(lichtung_plot::coordinates::TickGeneration::exact_count(
        5,
        lichtung_plot::coordinates::TickSpace::Data,
    ))
    .x_tick_text_layout(layout)
    .x_tick_format(format)
    .render()
    .unwrap();
    for i in 0..5 {
        let label = page
            .text_metrics(TextTarget::tick_label(AxisRef::X, i))
            .unwrap();
        let [start, end] = label.lines()[0].page_baseline().unwrap();
        assert!((end.0 - start.0).abs() < 0.002, "{i} was not rotated");
    }
    let empty = TextLayout::default().orientation(TextOrientation::automatic_ticks(Vec::new()));
    let result = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [3., 4.]),
    )
    .y_tick_text_layout(empty)
    .render();
    assert!(matches!(result, Err(lichtung_plot::Error::Render(_))));
    fixed_rotated_y_ticks_center_footprints_and_keep_author_anchors();
}
