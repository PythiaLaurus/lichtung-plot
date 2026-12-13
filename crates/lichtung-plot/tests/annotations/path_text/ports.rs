//! Terminal cuts are local to one visit; the selected pen remains intact.
use super::*;
use lichtung_plot::{
    coordinates::DataClip,
    elements::{AngleUnit, ArcEnd},
    text::{TextLayout, TextOverflow},
    TextRunStyle,
};

fn clipped(text: Text) -> Text {
    text.layout(TextLayout::default().overflow(TextOverflow::clip()))
}

#[test]
fn bent_ports_cut_one_glyph_and_its_counter_before_wrapping() -> Result<()> {
    // One cluster straddles both ports. Raise its underline clear of
    // the centre of curvature even on the short, complete turn.
    let text = Text::runs(vec![TextRun::from("O").style(
        TextRunStyle::default()
            .font_size(32.)?
            .offset(0., 8.)?
            .underline(true),
    )]);
    let pen = text.outline()?;
    let advance = text.measure()?.lines()[0].advance();
    let length = 14.;
    for closed in [false, true] {
        let radius = if closed {
            length / std::f64::consts::TAU
        } else {
            48.
        };
        let sweep = (length / radius).to_degrees();
        let guide = if closed {
            Path2D::circle(100., 100., radius)?
        } else {
            Path2D::arc(
                (100., 100.),
                radius,
                -90. - sweep / 2.,
                ArcEnd::sweep(sweep),
                AngleUnit::Degree,
            )?
        };
        let item = Element::pathtext(guide, clipped(text.clone()))
            .transform(Transform2D::figure_px())
            .bend(true)
            .reverse(true)
            .upright(true)
            .align(PathAlign::Center)
            .at(PathStation::Fraction(if closed { 0.25 } else { 0.5 }))?;
        let plot = Plot::drawing().size(200, 200).add_named(item, "pen")?;
        let frame = plot.render_for_picking()?;
        let metrics = frame.output().text_metrics(plot.element_ref("pen")?)?;
        let unit = &metrics.path().unwrap().units()[0];
        assert!((unit.advance() - advance).abs() < 1e-7);
        let (start, end) = unit.interval();
        assert!((end - start - length).abs() < 1e-7);
        let excess = (advance - length) / 2.;
        for x in [-9., -6.75, -2., 0., 2., 6.75, 9.] {
            let inside = (-7.0..7.0).contains(&x);
            if closed && !inside {
                continue; // another station owns this page point
            }
            let (s, c) = (x / radius).sin_cos();
            for i in -33..0 {
                let y = f64::from(i) + 0.25;
                let point = (100. + (radius - y) * s, 100. - (radius - y) * c);
                let hit = pen.contains_point((x + advance / 2., y), pen.get_fill_rule());
                assert_eq!(
                    !frame.hit_test(point)?.is_empty(),
                    inside && hit,
                    "{closed} {x} {y}"
                );
            }
        }
        let (s, c) = (7. / radius).sin_cos();
        let [(x, y), _] = unit.page_baseline();
        assert!(
            (x - (100. - radius * s - excess * c)).hypot(y - (100. - radius * c + excess * s))
                < 1e-7
        );
        if !closed {
            assert!(
                metrics.page_ink_bounds().unwrap().width()
                    > metrics.visible_bounds().unwrap().width()
            );
        }
    }
    Ok(())
}

#[test]
fn arc_uses_both_endpoint_normals_on_the_unsplit_shifted_cluster() -> Result<()> {
    let make = |half: f64| -> Result<_> {
        let path = Path2D::arc(
            (120., 140.),
            60.,
            -90. - half,
            ArcEnd::sweep(2. * half),
            AngleUnit::Degree,
        )?;
        let run = TextRun::from("O").style(TextRunStyle::default().font_size(48.)?.offset(3., 2.)?);
        let text = clipped(Text::runs(vec![run]));
        let item = Element::pathtext(path, text)
            .transform(Transform2D::figure_px())
            .align(PathAlign::Center)
            .reverse(true)
            .upright(true)
            .normal_offset(5.)?;
        let clip = DataClip::path(Path2D::rect(0., 0., 126., 180.)?)?
            .transform(Transform2D::figure_px())?;
        Plot::drawing()
            .size(240, 180)
            .add_named(Element::from(item).clip(clip), "arc")
    };
    let short = make(6.)?;
    let long = make(60.)?;
    let reference = short.element_ref("arc")?;
    let frame = short.render_for_picking()?;
    let full = long.render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(&reference)?;
    let uncut = full.output().text_metrics(long.element_ref("arc")?)?;
    assert_eq!(
        m.lines()[0].logical_bounds(),
        uncut.lines()[0].logical_bounds()
    );
    assert_eq!(m.lines()[0].ink_bounds(), uncut.lines()[0].ink_bounds());
    let path = m.path().unwrap();
    assert!(path.is_flipped());
    assert!((path.length() - 55. * 12_f64.to_radians()).abs() < 1e-7);
    assert_eq!(path.units()[0].interval(), (0., path.length()));
    // A constant-width strip in the middle frame would miss the upper flares.
    let mut counts = [0; 3];
    for x in 100..127 {
        for y in 43..90 {
            let p = (f64::from(x) + 0.25, f64::from(y) + 0.25);
            let inside = (p.0 - 120.).abs() < (140. - p.1) * 6_f64.to_radians().tan();
            let hit = !full.hit_test(p)?.is_empty();
            if hit {
                counts[if !inside {
                    0
                } else if p.0 < 114. {
                    1
                } else {
                    2
                }] += 1;
            }
            assert_eq!(!frame.hit_test(p)?.is_empty(), hit && inside, "{p:?}");
        }
    }
    assert!(counts.iter().all(|&n| n > 0), "{counts:?}");
    let piece = out.drawn_element(&reference)?;
    assert_eq!(piece.ink_bounds(), m.visible_bounds());
    let b = m.visible_bounds().unwrap();
    assert!((b.left() + b.width() - 126.).abs() < 1e-6);
    assert!(m.page_ink_bounds().unwrap().width() > b.width());
    Ok(())
}

fn red_box() -> Result<TextRun> {
    let asset = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/></svg>"#)?;
    let object = FormulaBox::with_metrics(asset, 20., 10., 0., Rect::new(0., -10., 20., 10.)?)?;
    Ok(TextRun::formula(object).alt_text("box"))
}

#[test]
fn bent_formula_port_splits_the_stroke_and_ring_at_shared_vertices() -> Result<()> {
    use lichtung_plot::output::PixelOptions;
    let asset = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="24">
      <defs><clipPath id="window"><rect x="2" width="23" height="24"/></clipPath>
      <clipPath id="inner"><rect width="40" height="24"/></clipPath></defs>
      <g opacity=".5" clip-path="url(#window)">
       <g clip-path="url(#inner)">
        <path fill="red" fill-rule="evenodd" d="M0 1H40V23H0Z M9 6H31V18H9Z"/>
        <path stroke="blue" stroke-width="2" d="M20 1V23" fill="none"/>
       </g>
      </g></svg>"#,
    )?;
    let formula = FormulaBox::with_metrics(asset, 86., 37., 11., Rect::new(-3., -37., 80., 48.)?)?;
    // Pen window 37..49 cuts through both paints. The SVG clip ends at 47.
    let guide = Path2D::arc(
        (150., 145.),
        64.,
        -90. - (6_f64 / 64.).to_degrees(),
        ArcEnd::sweep((12_f64 / 64.).to_degrees()),
        AngleUnit::Degree,
    )?;
    let item = Element::pathtext(guide, clipped(Text::runs(vec![TextRun::formula(formula)])))
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .bend(true);
    let plot = Plot::drawing().size(300, 260).add_named(item, "symbol")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let id = plot.element_ref("symbol")?;
    let metrics = out.text_metrics(&id)?;
    assert!((metrics.lines()[0].ink_bounds().unwrap().width() - 46.).abs() < 1e-7);
    assert!(metrics.page_ink_bounds().unwrap().width() > metrics.visible_bounds().unwrap().width());
    let outline = out.text_outline(&id)?;
    // The two horizontal strips and the exposed bar have centroid y=-13.
    assert!((outline.filled_area() - (10. * 20. + 2. * 24.) * (1. + 13. / 64.)).abs() < 1e-5);
    let pixels = out.pixels_with_options(
        PixelOptions::default()
            .transparent(true)
            .sizing(PngSizing::Width(1200)),
    )?;
    for (x, y, expected) in [
        (36., -30., [0; 4]),
        (38., -30., [0, 0, 255, 128]),
        (38., -10., [0, 0, 255, 128]),
        (43., -10., [0; 4]),
        (43., -30., [255, 0, 0, 128]),
        (48., -30., [0; 4]),
    ] {
        let (sin, cos) = ((x - 43.) / 64_f64).sin_cos();
        let point = (150. + (64. - y) * sin, 145. - (64. - y) * cos);
        assert_eq!(!frame.hit_test(point)?.is_empty(), expected[3] != 0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "interior of the test canvas"
        )]
        let at = (4. * point.1) as usize * pixels.stride() + 4 * (4. * point.0) as usize;
        assert_eq!(&pixels.as_bytes()[at..at + 4], &expected, "{x},{y}");
    }
    Ok(())
}

#[test]
fn a_coincident_pass_between_open_turns_escapes_both_port_cuts() -> Result<()> {
    let path = Path2D::arc(
        (100., 100.),
        100. / std::f64::consts::PI,
        0.,
        ArcEnd::sweep(720.),
        AngleUnit::Degree,
    )?;
    let spaces = TextRun::from(" ".repeat(24)).style(TextRunStyle::default().font_size(32.)?);
    let item = Element::pathtext(path, clipped(Text::runs(vec![red_box()?, spaces])))
        .transform(Transform2D::figure_px())
        .at(190.)?;
    let plot = Plot::drawing().size(200, 200).add_named(item, "turns")?;
    let frame = plot.render_for_picking()?;
    let m = frame.output().text_metrics(plot.element_ref("turns")?)?;
    assert!(m.lines()[0].advance() > 210.);
    // The two opposite half-planes through y=100 would erase this box.
    for y in [95., 105.] {
        assert!(!frame.hit_test((137., y))?.is_empty());
    }
    Ok(())
}

#[test]
fn returning_port_extends_the_full_box_frame_but_never_cuts_the_earlier_branch() -> Result<()> {
    let mut boxes = vec![red_box()?; 8];
    // This entire pen is past the end. Its displaced ink returns through it.
    boxes.push(red_box()?.style(TextRunStyle::default().offset(-20., 14.)?));
    let path = Path2D::from_points([(40., 80.), (126., 80.), (126., 120.), (106., 120.)], false)?;
    let item =
        Element::pathtext(path, clipped(Text::runs(boxes))).transform(Transform2D::figure_px());
    let plot = Plot::drawing().size(200, 180).add_named(item, "boxes")?;
    let reference = plot.element_ref("boxes")?;
    let frame = plot.render_for_picking()?;
    let m = frame.output().text_metrics(&reference)?;
    let path = m.path().unwrap();
    assert_eq!(path.interval(), (0., 146.));
    let units = path.units();
    assert_eq!(units.len(), 9);
    assert_eq!(units[7].interval(), (140., 146.));
    assert_eq!(units[7].page_baseline(), [(112., 120.), (92., 120.)]);
    assert_eq!(units[8].interval(), (146., 146.));
    assert_eq!(units[8].page_baseline(), [(92., 120.), (72., 120.)]);
    let png = frame
        .output()
        .encode(Format::png().sizing(PngSizing::Width(400)))?;
    let pix = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
    for (x, y, red) in [
        (45, 75, true),
        (109, 125, true),
        (103, 125, false),
        (80, 125, false),
        (109, 139, true),
        (103, 139, false),
    ] {
        let p = (f64::from(x), f64::from(y));
        assert_eq!(!frame.hit_test(p)?.is_empty(), red, "{p:?}");
        let c = pix.pixel(2 * x, 2 * y).unwrap();
        assert_eq!(c.red() > c.green(), red, "{x},{y}");
    }
    Ok(())
}

#[test]
fn displaced_rule_keeps_its_full_ink_but_caps_only_the_available_arc() -> Result<()> {
    for dx in [4., 60.] {
        let path = Path2D::arc(
            (120., 140.),
            60.,
            -90.,
            ArcEnd::sweep(30.),
            AngleUnit::Degree,
        )?;
        let run = TextRun::from("      ").style(
            TextRunStyle::default()
                .font_size(32.)?
                .offset(dx, 2.)?
                .underline(true),
        );
        let item = Element::pathtext(path, clipped(Text::runs(vec![run])))
            .transform(Transform2D::figure_px());
        let plot = Plot::drawing().size(240, 180).add_named(item, "rule")?;
        let frame = plot.render_for_picking()?;
        let reference = plot.element_ref("rule")?;
        let m = frame.output().text_metrics(&reference)?;
        let point = |s: f64| (120. + 58. * (s / 60.).sin(), 140. - 58. * (s / 60.).cos());
        assert!(frame.hit_test(point(3.))?.is_empty() && frame.hit_test(point(32.))?.is_empty());
        assert_eq!(frame.hit_test(point(30.))?.is_empty(), dx > 32.);
        assert!(m.page_ink_bounds().unwrap().width() > 40.);
        assert_eq!(m.visible_bounds().is_none(), dx > 32.);
        assert_eq!(
            frame.output().drawn_element(&reference)?.ink_bounds(),
            m.visible_bounds()
        );
    }
    Ok(())
}

#[test]
fn closed_corner_uses_the_departing_and_arriving_frames_at_the_selected_cut() -> Result<()> {
    let mut boxes = vec![red_box()?; 9];
    boxes[0] = red_box()?.style(TextRunStyle::default().offset(-4., 0.)?);
    // Start at the second vertex. A=180, L=164. The first box overhangs
    // the outgoing port; just four pixels of the last advance remain.
    for reverse in [false, true] {
        let s = if reverse { 122. } else { 42. };
        let item = Element::pathtext(
            Path2D::rect(60., 60., 42., 40.)?,
            clipped(Text::runs(boxes.clone())),
        )
        .transform(Transform2D::figure_px())
        .reverse(reverse)
        .at(s)?;
        let plot = Plot::drawing().size(180, 160).add_named(item, "corner")?;
        let frame = plot.render_for_picking()?;
        let m = frame.output().text_metrics(plot.element_ref("corner")?)?;
        let path = m.path().unwrap();
        assert_eq!(path.interval(), (s, s + 164.));
        assert_eq!(path.page_samples(), [(102., 60.), (60., 100.), (102., 60.)]);
        let units = path.units();
        assert_eq!(units[8].interval(), (s + 160., s + 164.));
        let (head, tail, inside, outside) = if reverse {
            (
                (-1., 0.),
                [(102., 64.), (102., 44.)],
                [(99., 65.), (95., 62.)],
                [(105., 65.), (95., 55.)],
            )
        } else {
            (
                (0., 1.),
                [(98., 60.), (118., 60.)],
                [(107., 63.), (100., 55.)],
                [(107., 58.), (104., 55.)],
            )
        };
        assert_eq!(units[0].tangent(), head);
        assert_eq!(units[8].page_baseline(), tail);
        for p in inside {
            assert!(!frame.hit_test(p)?.is_empty(), "{p:?}");
        }
        for p in outside {
            assert!(frame.hit_test(p)?.is_empty(), "{p:?}");
        }
    }
    // Centering puts the reporting midpoint at the opposite corner,
    // between two units, and extends the pen beyond both ports.
    let centered = |s| {
        let item = Element::pathtext(
            Path2D::rect(60., 60., 42., 40.)?,
            clipped(Text::runs(vec![red_box()?; 10])),
        )
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .at(s)?;
        path_metrics(&Plot::drawing().size(180, 160).add(item)?)
    };
    let path = centered(124.)?;
    let units = path.units();
    assert_eq!(units[0].page_baseline(), [(102., 42.), (102., 62.)]);
    assert_eq!(units[9].page_baseline(), [(100., 60.), (120., 60.)]);
    // The unwrapped tail rounds to 206 on both sides of the cut.
    // Only the exact corner has distinct departing and arriving frames.
    for (s, dir) in [
        (124_f64.next_down(), (1., 0.)),
        (124_f64.next_up(), (0., 1.)),
    ] {
        let path = centered(s)?;
        assert_eq!(path.units()[0].tangent(), dir);
        assert_eq!(path.units()[9].tangent(), dir);
    }
    Ok(())
}

fn offset_turn(closed: bool) -> Result<Plot<lichtung_plot::kind::Drawing>> {
    let run = TextRun::from("O".repeat(20)).style(
        TextRunStyle::default()
            .font_size(32.)?
            .offset(1., 2.)?
            .underline(true),
    );
    let text = clipped(Text::runs(vec![run]).alt_text("one loop"));
    let guide = if closed {
        Path2D::circle(120., 120., 56.)?
    } else {
        Path2D::arc(
            (120., 120.),
            56.,
            61.2,
            ArcEnd::sweep(360.),
            AngleUnit::Degree,
        )?
    };
    let plot = Plot::drawing().size(240, 240).add_named(
        Element::path(guide)
            .no_fill()
            .stroke(lichtung_plot::style::Stroke::new(
                lichtung_plot::Color::rgb(255, 0, 0),
                4.,
            )?)
            .transform(Transform2D::figure_px()),
        "road",
    )?;
    let item = Element::pathtext(plot.element_ref("road")?, text)
        .reverse(true)
        .upright(true)
        .normal_offset(5.)?
        .align(PathAlign::Center)
        .at(PathStation::Fraction(if closed { 0.33 } else { 0.5 }))?
        .gap(0.)?;
    plot.add_named(item, "label")
}

#[test]
fn closed_center_clip_matches_one_open_offset_turn_and_reserves_the_whole_source() -> Result<()> {
    // Reverse Q has radius 51. At s=0.33L the middle reads leftwards
    // and the cut is at 61.2 degrees. Subtracting the two unwrapped
    // endpoints loses one ulp of travel, enough to leave a stroke cap.
    let closed = offset_turn(true)?;
    let opened = offset_turn(false)?;
    let frame = closed.render_for_picking()?;
    let out = frame.output();
    let reference = closed.element_ref("label")?;
    let metrics = out.text_metrics(&reference)?;
    let path = metrics.path().unwrap();
    let length = 51. * std::f64::consts::TAU;
    let (start, end) = path.interval();
    assert!(path.is_closed() && path.is_flipped());
    assert!((start + 0.17 * length).abs() < 1e-7 && (end - 0.83 * length).abs() < 1e-7);
    let units = path.units();
    assert_eq!(units.len(), 20);
    assert_eq!(units[0].interval(), (end, end));
    assert_eq!(units[19].interval(), (start, start));
    let expected = opened.render_for_picking()?;
    let control = expected
        .output()
        .text_metrics(opened.element_ref("label")?)?;
    for (actual, expected_unit) in units.iter().zip(control.path().unwrap().units()) {
        for ((x, y), (p, q)) in actual
            .page_baseline()
            .into_iter()
            .zip(expected_unit.page_baseline())
        {
            assert!((x - p).hypot(y - q) < 1e-7);
        }
    }
    for x in 115..175 {
        for y in 146..192 {
            let p = (f64::from(x) + 0.25, f64::from(y) + 0.25);
            assert_eq!(
                frame.hit_test(p)?.is_empty(),
                expected.hit_test(p)?.is_empty(),
                "{p:?}"
            );
        }
    }
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&svg).unwrap();
    assert_eq!(svg.matches("aria-label=\"one loop\"").count(), 1);
    let doc = roxmltree::Document::parse(svg).unwrap();
    assert!(!doc
        .descendants()
        .any(|n| n.has_tag_name("path")
            && n.attribute("stroke").is_some_and(|paint| paint != "none")));
    assert_eq!(svg.matches(">O</").count(), 20);
    Ok(())
}
