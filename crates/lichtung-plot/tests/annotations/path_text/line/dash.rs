//! The original operation, not a retained piece, owns dash travel.
use super::{line, numbers};
use lichtung_plot::{
    elements::{ElementEdit, ElementRef, LayerSlot, PickFrame},
    layout::{PanelPath, RectRef},
    output::{Format, PngSizing},
    style::{DashUnit, LineCap, LineJoin, LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn exact_dash_edges_lose_caps_without_restarting_the_remaining_pattern() -> Result<()> {
    let base = Plot::line_path(numbers("x", [1., 3., 9.]), numbers("y", [5.; 3]))
        .size(640, 300)
        .x_limits(1., 9.)
        .y_limits(0., 10.)
        .show_markers(false);
    let root = base.element_ref(LayerSlot::Primary)?;
    let road = base.element_ref(line(&root))?;
    let pattern = LinePattern::dashes([12., 9., 7., 8.], 3.5)?;
    let base = base.edit_elements(
        [road.clone()],
        [
            ElementEdit::line_width(4.)?,
            ElementEdit::line_pattern(Some(pattern)),
        ],
    )?;
    let original = base.render_for_picking()?;
    // Overlap two labels, ending exactly at an on-start. Also cut
    // at an on-end and entirely inside a natural space.
    let plot = base
        .clone()
        .add(Element::pathtext(&root, " ").at(210.5)?.gap(25.)?)?
        .add(
            Element::pathtext(&road, " ")
                .align(PathAlign::End)
                .at(244.5)?
                .gap(25.)?,
        )?
        .add(Element::pathtext(&road, " ").at(80.5)?.gap(0.)?)?
        .add_named(Element::pathtext(&road, " ").at(11.)?.gap(0.)?, "space")?;
    let wrapped = plot
        .clone()
        .edit_elements([road.clone()], [ElementEdit::line_cap(LineCap::Round)])?;
    let two_color = [
        ElementEdit::stroke(
            Stroke::new(Color::rgba(130, 0, 0, 0.5)?, 4.)?
                .cap(LineCap::Round)
                .pattern(
                    LinePattern::dashes([3., 2.25, 1.75, 2.], 0.875)?
                        .dash_unit(DashUnit::LineWidth)
                        .gap_paint(Color::rgba(0, 0, 190, 0.75)?),
                ),
        ),
        ElementEdit::opacity(0.75)?,
    ];
    let colored = plot
        .clone()
        .edit_elements([road.clone()], two_color.clone())?;
    let uncut = base
        .edit_elements([road.clone()], two_color)?
        .render_for_picking()?;
    for (case, original, colored) in [
        (plot, &original, false),
        (wrapped, &original, false),
        (colored, &uncut, true),
    ] {
        check_dash_positions(&case, original, &road, colored)?;
    }
    Ok(())
}

fn check_dash_positions(
    case: &Plot<lichtung_plot::kind::LinePath>,
    original: &PickFrame,
    road: &ElementRef,
    colored: bool,
) -> Result<()> {
    let area = original
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let y = area.top() + area.height() / 2.;
    let x = area.left();

    let frame = case.render_for_picking()?;
    let out = frame.output();
    let space = out.text_metrics(case.element_ref("space")?)?;
    let (a, b) = space.path().unwrap().interval();
    let end = 80.5 + (b - a);
    let frozen = Plot::drawing()
        .size(640, 300)
        .add(out.drawn_element(road)?)?
        .render()?;
    let pixels = |out: &lichtung_plot::Output| -> Result<_> {
        Ok(resvg::tiny_skia::Pixmap::decode_png(
            &out.encode(Format::png().sizing(PngSizing::Width(1280)))?,
        )
        .unwrap())
    };
    let image = pixels(&frozen)?;
    let before = pixels(original.output())?;
    let after = pixels(out)?;
    let row = (0..600).find(|&i| f64::from(i) >= 2. * y).unwrap();
    for col in 0..1280 {
        let station = f64::midpoint(f64::from(col), 0.5) - x;
        if !(1.0..area.width() - 1.).contains(&station) {
            continue;
        }
        let at = (x + station, y);
        let has = |hits: Vec<lichtung_plot::elements::Hit>| {
            hits.iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(road))
        };
        let plain = has(original.hit_test(at)?);
        let gap = (185.5..269.5).contains(&station)
            || (80.5..end).contains(&station)
            || (a..b).contains(&station);
        if colored {
            assert!(plain);
        }
        // The label within a natural space cuts the second paint.
        // The untouched round cap at station 17.5 still projects
        // back to 15.5, even if the advance overlaps its tip.
        let expected = plain && (!gap || (a..b).contains(&station) && station >= 15.5);
        assert_eq!(
            has(frame.hit_test(at)?),
            expected,
            "station {station}, span {a}..{b}, colored={colored}"
        );
        // Only the pixels straddling a fractional cut are ambiguous.
        if (station - end).abs() < 0.25 || (station - b).abs() < 0.25 {
            continue;
        }
        let pixel = image.pixel(col, row);
        assert_eq!(pixel != image.pixel(0, 0), expected, "station {station}");
        if !gap && plain && pixel == image.pixel(col, row + 1) {
            assert_eq!(
                after.pixel(col, row),
                before.pixel(col, row),
                "station {station}"
            );
        }
    }
    Ok(())
}

fn dot_theme(pattern: LinePattern) -> Result<lichtung_plot::Theme> {
    let theme = lichtung_plot::Theme::publication();
    let lines = theme.marks().get_data_lines();
    let dots = lines.get_path_line().clone().width(4.)?.pattern(pattern)?;
    let marks = theme
        .marks()
        .clone()
        .data_lines(lines.clone().path_line(dots)?)?;
    theme.customize().marks(marks).build()
}

#[test]
fn installed_path_keeps_its_theme_dots_and_member_dash_across_the_corner() -> Result<()> {
    use lichtung_plot::CategoryValues;
    let src = Plot::line_path_grouped(
        numbers("x", [0., 1., 0., 0.5, 0.5]),
        numbers("y", [0.2, 0.2, 0.5, 0.5, 0.9]),
        CategoryValues::new("route", ["dots", "dots", "bend", "bend", "bend"])?,
    )
    .show_markers(false);
    let plot = Plot::line(numbers("x", [0., 1.]), numbers("y", [0.05; 2]))
        .theme(dot_theme(LinePattern::dashes([0., 16.], 4.)?)?)
        .size(640, 360)
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .overlay(src)?;
    let root = plot.element_ref(LayerSlot::Added(0))?;
    let road = plot.element_ref(line(&root))?;
    let dots = road.group("dots");
    let bend = road.group("bend");
    let area = plot
        .render()?
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let corner = area.width() / 2.;
    let plot = plot
        .edit_elements(
            [bend.clone()],
            [
                ElementEdit::line_width(10.)?,
                ElementEdit::line_pattern(Some(LinePattern::dashes([corner + 15., 25.], 5.)?)),
            ],
        )?
        .add(
            Element::pathtext(&root, " ")
                .repeat_groups(true)
                .at(44.)?
                .gap(6.)?,
        )?;
    let frame = plot.render_for_picking()?;
    let picks = |f: &PickFrame, r: &ElementRef, dx, dy| -> Result<_> {
        Ok(f.hit_test((area.left() + dx, area.top() + dy))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(r)))
    };
    let hit = |r, dx, dy| picks(&frame, r, dx, dy);
    for (x, expected) in [(12., true), (16., false), (44., false), (60., true)] {
        assert_eq!(hit(&dots, x, 0.8 * area.height())?, expected, "station {x}");
    }
    let y = area.height() / 2.;
    assert!(hit(&bend, corner + 3., y + 3.)? && !hit(&bend, corner + 4., y + 4.)?);
    for (dy, expected) in [(14., true), (16., false), (29., false), (31., true)] {
        assert_eq!(hit(&bend, corner, y - dy)?, expected, "corner + {dy}");
    }
    for (cap, join, limit, miter) in [
        (LineCap::Square, LineJoin::Miter, 2., true),
        (LineCap::Square, LineJoin::Miter, 1.2, false),
        (LineCap::Butt, LineJoin::Bevel, 4., false),
    ] {
        let edited = plot
            .clone()
            .edit_elements(
                [bend.clone()],
                [
                    ElementEdit::line_cap(cap),
                    ElementEdit::line_join(join),
                    ElementEdit::miter_limit(limit)?,
                ],
            )?
            .render_for_picking()?;
        let has = |x, y| picks(&edited, &bend, x, y);
        assert_eq!(has(corner + 3., y + 3.)?, miter);
        assert_eq!(has(corner + 4., y - 14.)?, cap == LineCap::Square);
        assert!(has(37.8, y)? && !has(38.2, y)?);
    }
    for key in [&dots, &root] {
        let replay = Plot::drawing()
            .size(640, 360)
            .add(frame.output().drawn_element(key)?)?
            .render()?;
        let covers = |s| replay_covers(&replay, area.left() + s, area.top() + 0.8 * area.height());
        assert!(covers(12.)? && !covers(44.)? && covers(60.)?);
    }
    check_gap_only(
        plot,
        &dots,
        &root,
        area.left(),
        area.top() + 0.8 * area.height(),
    )
}

fn check_gap_only(
    plot: Plot<lichtung_plot::kind::Line>,
    dots: &ElementRef,
    root: &ElementRef,
    x: f64,
    y: f64,
) -> Result<()> {
    // Transparent main dots leave only the theme pattern's spaces.
    // The installed member and layer must capture the same cut.
    let pattern = LinePattern::dashes([0., 16.], 4.)?.gap_paint(Color::rgb(40, 100, 200));
    let edited = plot
        .theme(dot_theme(pattern)?)
        .edit_elements(
            [dots.clone()],
            [ElementEdit::line_alpha(Some(
                lichtung_plot::scales::AlphaEncoding::fixed(0.)?,
            ))],
        )?
        .render_for_picking()?;

    for (s, expected) in [(16., true), (39., false), (44., false), (56., true)] {
        assert_eq!(
            edited
                .hit_test((x + s, y))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(dots)),
            expected
        );
    }
    for key in [dots, root] {
        let replay = Plot::drawing()
            .size(640, 360)
            .add(edited.output().drawn_element(key)?)?
            .render()?;
        assert!(replay_covers(&replay, x + 16., y)?);
        assert!(!replay_covers(&replay, x + 39., y)?);
    }
    Ok(())
}

fn replay_covers(replay: &lichtung_plot::Output, x: f64, y: f64) -> Result<bool> {
    let svg = replay.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    Ok(doc
        .descendants()
        .filter(|n| n.has_tag_name("path") && n.attribute("fill").is_some_and(|v| v != "none"))
        .any(|n| {
            use kurbo::Shape;
            kurbo::BezPath::from_svg(n.attribute("d").unwrap())
                .unwrap()
                .contains((x, y).into())
        }))
}
