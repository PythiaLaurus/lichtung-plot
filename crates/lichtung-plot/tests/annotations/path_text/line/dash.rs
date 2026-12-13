//! The original operation, not a retained piece, owns dash travel.
use super::{line, numbers};
use lichtung_plot::{
    elements::{ElementEdit, ElementRef, LayerSlot, PickFrame},
    layout::{PanelPath, RectRef},
    output::{Format, PngSizing},
    style::{DashUnit, LineCap, LineJoin, LinePattern, PathEffect, Stroke},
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
    let wrapped = plot.clone().edit_elements(
        [road.clone()],
        [ElementEdit::path_effects([PathEffect::Normal])],
    )?;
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

#[test]
fn theme_hatch_survives_simple_connectors_with_and_without_label_cuts() -> Result<()> {
    use lichtung_plot::{output::PixelOptions, style::Paint, Theme};
    let hatch = Paint::hatch(45., 13., 6., Color::rgb(20, 218, 54))?
        .background(Color::rgb(82, 40, 181))?
        .origin((7., 11.))?;
    let theme = Theme::publication();
    let lines = theme.marks().get_data_lines();
    let path = lines
        .get_path_line()
        .clone()
        .width(6.)?
        .pattern(LinePattern::dashes([20., 17.], 3.)?.gap_paint(hatch.clone()))?;
    // The installed line inherits its paint but gets its final width
    // from an edit. Both connectors then have the same clock.
    let series = lines.get_series_line().clone().pattern(
        LinePattern::dashes([5., 4.25], 0.75)?
            .dash_unit(DashUnit::LineWidth)
            .gap_paint(hatch),
    )?;
    let marks = theme
        .marks()
        .clone()
        .data_lines(lines.clone().path_line(path)?.series_line(series)?)?;
    let x = || numbers("x", [1., 4., 9.]);
    let base = Plot::line_path(x(), numbers("y", [5.436; 3]))
        .theme(theme.customize().marks(marks).build()?)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .size(840, 380)
        .show_markers(false)
        .overlay(Plot::line(x(), numbers("y", [2.4; 3])).show_markers(false))?;
    let road = |slot| base.element_ref(line(&base.element_ref(slot)?));
    let path = road(LayerSlot::Primary)?;
    let series = road(LayerSlot::Added(0))?;
    let base = base.edit_elements([series.clone()], [ElementEdit::line_width(4.0002)?])?;
    let roads = [(&path, "path"), (&series, "series")];
    let opts = PixelOptions::default()
        .sizing(PngSizing::Width(1680))
        .transparent(true);
    for cut in [false, true] {
        let mut plot = base.clone();
        for (road, name) in roads {
            let label = Element::pathtext(road, "    ")
                .align(PathAlign::Center)
                .at(180.)?;
            // Four spaces plus this padding reserve stations 140..220.
            plot = plot.add_named(if cut { label.gap(29.828_125)? } else { label }, name)?;
        }
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let full = out.pixels_with_options(opts.clone())?;
        for (road, name) in roads {
            let metrics = out.text_metrics(plot.element_ref(name)?)?;
            let (mid, y) = metrics.path().unwrap().page_samples()[1];
            let leaf = Plot::drawing()
                .size(840, 380)
                .add(out.drawn_element(road)?)?
                .render()?
                .pixels_with_options(opts.clone())?;
            let mut colors = [false; 2];
            // One period advances the diagonal hatch by almost two
            // stripes. Sample across each space, clear of the round caps.
            for s in (0..15).flat_map(|cycle| [21., 25., 30.].map(|x| 37. * f64::from(cycle) + x)) {
                let x = mid - 180. + s;
                let visible = !cut || !(140. ..220.).contains(&s);
                let picked = frame
                    .hit_test((x, y))?
                    .iter()
                    .any(|h| h.element().and_then(|e| e.reference()) == Some(road));
                assert_eq!(picked, visible, "{name} at {s}");
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "interior samples on a 2x canvas"
                )]
                let i = (2. * y) as usize * full.stride() + (2. * x) as usize * 4;
                let sample = &full.as_bytes()[i..i + 4];
                assert_eq!(sample, &leaf.as_bytes()[i..i + 4], "{name} at {s}");
                assert_eq!(sample[3], if visible { 255 } else { 0 }, "{name} at {s}");
                if visible {
                    colors[usize::from(sample[1] > sample[2])] = true;
                }
            }
            assert_eq!(
                colors,
                [true, true],
                "{name} needs both hatch and background"
            );
        }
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

#[test]
fn spatial_pens_use_each_unclipped_scientific_operation_before_the_bend_is_cut() -> Result<()> {
    use lichtung_plot::{
        coordinates::{DataClip, Transform2D},
        elements::Path2D,
    };
    let route = |y| {
        Plot::line_path(numbers("x", [0., 0., 1.]), numbers("y", [y + 0.3, y, y]))
            .show_markers(false)
    };
    let mut plot = route(0.65)
        .overlay(route(0.2))?
        .size(640, 360)
        .x_limits(0., 1.)
        .y_limits(0., 1.);
    let area = plot
        .render()?
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let mut roads = Vec::new();
    for (slot, y) in [(LayerSlot::Primary, 0.65), (LayerSlot::Added(0), 0.2)] {
        let root = plot.element_ref(slot)?;
        let road = plot.element_ref(line(&root))?;
        let clip = DataClip::path(Path2D::rect(
            area.left() + 10.,
            0.,
            area.width() - 40.,
            360.,
        )?)?
        .transform(Transform2D::figure_px())?;
        plot = plot.edit_elements(
            [road.clone()],
            [
                ElementEdit::stroke(spatial_pen()?),
                ElementEdit::clip(clip),
                ElementEdit::opacity(0.75)?,
            ],
        )?;
        roads.push((road, area.top() + (1. - y) * area.height()));
    }
    let original = plot.render_for_picking()?;
    let bend = area.height() * 0.3;
    for (road, _) in &roads {
        plot = plot.add(Element::pathtext(road, " ").at(bend)?.gap(bend + 3.)?)?;
    }
    let frame = plot.render_for_picking()?;
    let pixels = |out: &lichtung_plot::Output| -> Result<_> {
        Ok(resvg::tiny_skia::Pixmap::decode_png(
            &out.encode(Format::png().sizing(PngSizing::Width(640)))?,
        )
        .unwrap())
    };
    let before = pixels(original.output())?;
    let after = pixels(frame.output())?;
    for (road, y) in roads {
        let replay = Plot::drawing()
            .size(640, 360)
            .add(frame.output().drawn_element(&road)?)?
            .render()?;
        let image = pixels(&replay)?;
        let row = (0..360).find(|&i| f64::from(i) >= y).unwrap();
        for col in 0..640 {
            let x = f64::from(col) + 0.5;
            let dx = x - area.left();
            if !(15. ..area.width() - 2.).contains(&dx) || (dx - bend).abs() < 12. {
                continue;
            }
            let phase = (dx + bend + 3.).rem_euclid(32.);
            if !(9. ..10.).contains(&phase) && !(25. ..26.).contains(&phase) {
                continue;
            }
            let has = |f: &PickFrame| -> Result<_> {
                Ok(f.hit_test((x, y))?
                    .iter()
                    .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)))
            };
            let visible = dx < area.width() - 30. && (phase > 20. || dx > area.width() * 0.375);
            assert_eq!(has(&original)?, visible, "uncut x={x}");
            let cut = dx < bend;
            assert_eq!(has(&frame)?, visible && !cut, "x={x}");
            if !cut {
                assert_eq!(before.pixel(col, row), after.pixel(col, row), "x={x}");
            }
            if !visible || cut {
                assert_eq!(image.pixel(col, row), image.pixel(0, 0), "frozen x={x}");
            } else if dx > area.width() * 0.5 || phase > 20. {
                assert_ne!(image.pixel(col, row), image.pixel(0, 0), "frozen x={x}");
            }
        }
    }
    Ok(())
}

fn spatial_pen() -> Result<Stroke> {
    use lichtung_plot::{
        coordinates::Affine2D,
        style::{ColorStop, Paint},
    };
    // The first 3/8 of the original path box is transparent.
    let clear = Color::rgba(0, 0, 0, 0.)?;
    let main = Paint::linear(
        (0., 0.),
        (1., 0.),
        [
            ColorStop::new(0., clear)?,
            ColorStop::new(0.25, clear)?,
            ColorStop::new(0.5, Color::rgba(230, 0, 0, 0.75)?)?,
            ColorStop::new(1., Color::rgba(0, 0, 210, 0.5)?)?,
        ],
    )?
    .transform(Affine2D::translate(0.125, 0.)?)?;
    let space = Paint::hatch(0., 8., 4., Color::rgb(0, 160, 30))?
        .background(Color::rgba(0, 35, 80, 0.5)?)?
        .origin((2., 3.))?;
    Ok(Stroke::new(main, 8.)?.pattern(LinePattern::dashes([20., 12.], 3.)?.gap_paint(space)))
}

#[test]
fn only_reserved_scientific_connectors_require_an_effect_stroke() -> Result<()> {
    use lichtung_plot::style::Paint;
    let fill = PathEffect::paint(Some(Paint::Solid(Color::rgb(30, 140, 70))), None)?;
    let x = || numbers("x", [1., 4., 9.]);
    let base = Plot::line_path(x(), numbers("y", [6., 8., 6.]))
        .show_markers(false)
        .primary_path_effects([fill.clone()])
        .overlay(Plot::line(x(), numbers("y", [1., 3., 1.])).show_markers(false))?;
    let added = base.element_ref(line(&base.element_ref(LayerSlot::Added(0))?))?;
    let base = base.edit_elements([added], [ElementEdit::path_effects([fill.clone()])])?;
    for slot in [LayerSlot::Primary, LayerSlot::Added(0)] {
        let road = base.element_ref(line(&base.element_ref(slot)?))?;
        let plot = base
            .clone()
            .add_named(Element::pathtext(&road, " ").gap(5000.)?, "label")?;
        assert!(
            plot.render()
                .is_err_and(|e| e.to_string().contains("gap requires a carrier stroke")),
            "{slot:?}"
        );
        let label = plot.element_ref("label")?;
        plot.clone()
            .edit_elements([label], [ElementEdit::opacity(0.)?])?
            .render()?;
        plot.clone()
            .edit_elements([road.clone()], [ElementEdit::visible(false)])?
            .render()?;
        let disabled = ElementEdit::stroke(lichtung_plot::style::StyleOverride::Disabled);
        assert!(plot
            .clone()
            .edit_elements([road.clone()], [disabled])?
            .render()
            .is_err_and(|e| e.to_string().contains("gap requires a carrier stroke")));
        let pen = PathEffect::stroke(Stroke::new(Color::rgb(80, 120, 140), 4.)?);
        plot.edit_elements([road], [ElementEdit::path_effects([pen, fill.clone()])])?
            .render()?;
    }
    Ok(())
}

#[test]
fn scientific_effects_cut_the_same_stations_in_each_offset_operand() -> Result<()> {
    use lichtung_plot::{
        coordinates::{DataClip, Transform2D},
        elements::Path2D,
        style::Paint,
    };
    let shadow = PathEffect::shadow(Color::rgba(0, 0, 0, 0.5)?, (-30., -22.))?;
    let base = Plot::line_path(numbers("x", [1., 1., 9.]), numbers("y", [9., 7., 7.]))
        .show_markers(false)
        .primary_path_effects([
            shadow.clone(),
            PathEffect::paint(
                Some(Paint::Solid(Color::rgb(60, 160, 40))),
                Some(spatial_pen()?),
            )?
            .offset((29., 48.))?,
        ])
        .overlay(
            Plot::line(numbers("x", [1., 4., 9.]), numbers("y", [2.6; 3])).show_markers(false),
        )?
        .size(720, 400)
        .x_limits(0., 10.)
        .y_limits(0., 10.);
    let path = base.element_ref(line(&base.element_ref(LayerSlot::Primary)?))?;
    let series = base.element_ref(line(&base.element_ref(LayerSlot::Added(0))?))?;
    let base = base
        .edit_elements([path.clone()], [ElementEdit::line_width(6.)?])?
        .edit_elements(
            [series.clone()],
            [
                ElementEdit::stroke(Stroke::new(Color::rgb(150, 70, 0), 6.)?),
                ElementEdit::opacity(0.7)?,
                ElementEdit::clip(
                    DataClip::path(Path2D::rect(20., 0., 500., 400.)?)?
                        .transform(Transform2D::figure_px())?,
                ),
                ElementEdit::path_effects([
                    shadow,
                    PathEffect::stroke(Stroke::new(Color::rgb(0, 40, 200), 12.)?)
                        .offset((29., 28.))?,
                    PathEffect::Normal,
                ]),
            ],
        )?;
    let build = |cut| {
        let mut plot = base.clone();
        for (road, name) in [(&path, "p"), (&series, "s")] {
            let label = Element::pathtext(road, " ")
                .align(PathAlign::Center)
                .at(247.)?;
            plot = plot.add_named(if cut { label.gap(18.)? } else { label }, name)?;
        }
        Ok::<_, lichtung_plot::Error>(plot)
    };
    let original = build(false)?;
    let plain = original.render_for_picking()?;
    let plot = build(true)?;
    let frame = plot.render_for_picking()?;
    for (road, name) in [(&path, "p"), (&series, "s")] {
        let text = frame.output().text_metrics(plot.element_ref(name)?)?;
        assert_eq!(
            text,
            plain.output().text_metrics(original.element_ref(name)?)?
        );
        let (x, y) = text.path().unwrap().page_samples()[1];
        let mut probes = vec![
            ((x - 30., y - 22.), true, false),
            ((x - 70., y - 22.), true, true),
            ((x, y), road == &series, false),
            ((x + 80., y), road == &series, road == &series),
        ];
        if road == &path {
            // The paint closes the triangle for fill only. Station 247
            // lies in a hatch space, 263 on the main gradient.
            probes.extend([
                ((x + 29., y + 38.), true, true),
                ((x + 29., y + 50.), true, false),
                ((x + 45., y + 50.), true, false),
                ((x + 93., y + 50.), true, true),
                ((x + 109., y + 50.), true, true),
            ]);
        } else {
            probes.extend([
                ((x + 29., y + 33.), true, false),
                ((x + 65., y + 33.), true, true),
                ((x + 185., y + 28.), false, false),
            ]);
        }
        check_passes(&plain, &frame, road, &probes)?;
    }
    Ok(())
}

fn check_passes(
    plain: &PickFrame,
    frame: &PickFrame,
    road: &ElementRef,
    probes: &[((f64, f64), bool, bool)],
) -> Result<()> {
    use lichtung_plot::output::PixelOptions;
    let replay = Plot::drawing()
        .size(720, 400)
        .add(frame.output().drawn_element(road)?)?
        .render()?;
    let opts = PixelOptions::default()
        .sizing(PngSizing::Width(1440))
        .transparent(true);
    let frozen = replay.pixels_with_options(opts.clone())?;
    let actual = frame.output().pixels_with_options(opts.clone())?;
    let original = plain.output().pixels_with_options(opts)?;
    for &(point, before, after) in probes {
        for (scene, expected) in [(plain, before), (frame, after)] {
            let hit = scene
                .hit_test(point)?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(road));
            assert_eq!(hit, expected, "{point:?}, {road:?}");
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "interior samples on a 2x canvas"
        )]
        let i = (2. * point.1) as usize * actual.stride() + (2. * point.0) as usize * 4;
        let pixel = &actual.as_bytes()[i..i + 4];
        assert_eq!(pixel, &frozen.as_bytes()[i..i + 4], "frozen {point:?}");
        assert_eq!(pixel[3] > 0, after, "live {point:?}");
        if after {
            assert_eq!(pixel, &original.as_bytes()[i..i + 4], "uncut {point:?}");
        }
    }
    Ok(())
}
