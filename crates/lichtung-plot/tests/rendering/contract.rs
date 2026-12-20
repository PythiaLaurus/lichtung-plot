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
    use lichtung_plot::coordinates::{AxisInterval, AxisScale};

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
        assert!(tick(1, "70").is_some());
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

    let exact_count_svg = rendered_axes(
        &limited
            .clone()
            .x_tick_generation(TickGeneration::exact_count(2, TickSpace::Data))
            .y_tick_generation(
                TickGeneration::exact_count(1, TickSpace::Data)
                    .singleton(TickSingleton::Lower)
                    .unwrap(),
            ),
    );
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

fn assert_primary_and_secondary_tick_directions() {
    use lichtung_plot::coordinates::{
        AxisOptions, AxisRef, AxisSide, AxisTick, FloatingAxis, MajorTicks, MinorTicks,
        SecondaryAxis,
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
            .limits(0., 10.)
            .unwrap()
            .options(opts)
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
        .floating_axis(
            FloatingAxis::at(AxisRef::X, 5.)
                .unwrap()
                .tick_side_positive(false)
                .options(
                    AxisOptions::new()
                        .major(MajorTicks::exact(vec![AxisTick::new(5., "F5")]))
                        .unwrap(),
                ),
        )
        .unwrap()
        .theme(theme)
    };

    let mixed_plot = make_plot(mixed_xy);
    let outward_svg = rendered_axes(&make_plot(outward_default));
    let mixed_svg = rendered_axes(&mixed_plot);

    let out_panel = super::parse_first_clip_rect(&outward_svg);
    let mix_panel = super::parse_first_clip_rect(&mixed_svg);
    assert!(mix_panel.height > out_panel.height && mix_panel.width > out_panel.width);

    assert_inward_secondary_svg_geometry(&mixed_svg, mix_panel);
    assert_tick_direction_recipe_and_axis_panels(&mixed_plot);
}

fn assert_inward_secondary_svg_geometry(svg: &str, panel: super::support::SvgRect) {
    let doc = roxmltree::Document::parse(svg).unwrap();
    let bottom = panel.y + panel.height;
    let right = panel.x + panel.width;
    // [primary X inward, primary X minor both, primary Y both, sec top inward, sec right both]
    let mut found = [false; 5];
    for line in doc.descendants().filter(|n| n.has_tag_name("polyline")) {
        let Some((a, b)) = line.attribute("points").and_then(|p| p.split_once(' ')) else {
            continue;
        };
        if b.contains(' ') {
            continue;
        }
        let parse = |s: &str| {
            let (x, y) = s.split_once(',').unwrap();
            (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())
        };
        let ((x0, y0), (x1, y1)) = (parse(a), parse(b));
        let clipped = line
            .ancestors()
            .any(|anc| anc.attribute("clip-path").is_some());
        if x0.total_cmp(&x1).is_eq() && (x0 - (panel.x + panel.width * 0.5)).abs() < 1.0 {
            let (lo, hi) = (y0.min(y1), y0.max(y1));
            if (hi - lo - 6.0).abs() < 0.2 && hi < bottom && lo > panel.y {
                assert!(!clipped, "primary X inward tick must not be data-clipped");
                found[0] = true;
            }
            if (hi - lo - 4.5).abs() < 0.2 && lo >= panel.y - 0.1 && hi > panel.y + 4.0 {
                assert!(!clipped, "secondary top inward tick must not be clipped");
                found[3] = true;
            }
        }
        if x0.total_cmp(&x1).is_eq() && (x0 - (panel.x + panel.width * 0.25)).abs() < 1.0 {
            let (lo, hi) = (y0.min(y1), y0.max(y1));
            if lo < bottom && hi > bottom && ((bottom - lo) - (hi - bottom)).abs() < 0.2 {
                found[1] = true;
            }
        }
        if y0.total_cmp(&y1).is_eq() && (y0 - (panel.y + panel.height * 0.5)).abs() < 1.0 {
            let (lo, hi) = (x0.min(x1), x0.max(x1));
            if (hi - lo - 6.0).abs() < 0.2
                && lo < panel.x
                && hi > panel.x
                && ((panel.x - lo) - (hi - panel.x)).abs() < 0.2
            {
                assert!(!clipped, "primary Y both tick must not be data-clipped");
                found[2] = true;
            }
            if (hi - lo - 4.5).abs() < 0.2
                && lo < right
                && hi > right
                && ((right - lo) - (hi - right)).abs() < 0.2
            {
                assert!(!clipped, "secondary right both tick must not be clipped");
                found[4] = true;
            }
        }
    }
    assert!(found.into_iter().all(|ok| ok), "{found:?}");
    let texts = super::parse_text_elements(svg);
    assert!(texts.iter().any(|t| t.content == "T5" && t.y < panel.y));
    assert!(texts.iter().any(|t| t.content == "R5" && t.x > right));
    assert!(texts.iter().any(|t| t.content == "F5"));
}

fn assert_tick_direction_recipe_and_axis_panels<K: lichtung_plot::kind::Marker>(plot: &Plot<K>) {
    use lichtung_plot::coordinates::{Axis as PublicAxis, AxisTick, MajorTicks};
    use lichtung_plot::theme::TickDirection;
    use lichtung_plot::Canvas;

    let directory = tempfile::tempdir().unwrap();
    let recipe_path = directory.path().join("ticks.toml");
    let recipe = plot.get_recipe().unwrap();
    recipe.write(&recipe_path).unwrap();
    let toml = std::fs::read_to_string(&recipe_path).unwrap();
    assert!(toml.contains("x_major_direction = \"inward\""));
    assert!(toml.contains("x_minor_direction = \"both\""));
    assert!(toml.contains("y_major_direction = \"both\""));
    assert!(toml.contains("y_minor_direction = \"inward\""));
    let parsed = lichtung_plot::recipe::Recipe::read(&recipe_path).unwrap();
    let roundtrip_path = directory.path().join("ticks-rt.toml");
    parsed.write(&roundtrip_path).unwrap();
    assert_eq!(std::fs::read_to_string(&roundtrip_path).unwrap(), toml);

    let canvas = Canvas::grid(2, 2)
        .unwrap()
        .theme(tick_theme_with(
            6,
            TickDirection::Inward,
            TickDirection::Both,
            TickDirection::Both,
            TickDirection::Inward,
        ))
        .panel(
            0,
            0,
            PublicAxis::top((0., 10.))
                .unwrap()
                .major(MajorTicks::exact(vec![AxisTick::new(5., "AT")])),
        )
        .unwrap()
        .panel(
            1,
            1,
            PublicAxis::right((0., 10.))
                .unwrap()
                .major(MajorTicks::exact(vec![AxisTick::new(5., "AR")])),
        )
        .unwrap()
        .size(600, 400);
    let path = directory.path().join("axis-panels.svg");
    canvas.svg_preserve_text(&path).unwrap();
    let panel_svg = std::fs::read_to_string(path).unwrap();
    let panel_texts = super::parse_text_elements(&panel_svg);
    assert!(panel_texts.iter().any(|t| t.content == "AT"));
    assert!(panel_texts.iter().any(|t| t.content == "AR"));
}

#[test]
fn generated_vertical_labels_keep_the_fitted_numeric_request() {
    use lichtung_plot::NumericFormat;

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
    assert_primary_and_secondary_tick_directions();
}
