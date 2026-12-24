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
    // Keep the underline outside the small circle's centre of curvature.
    let text = Text::runs(vec![TextRun::from("O").style(
        TextRunStyle::default()
            .font_size(32.)?
            .offset(0., 8.)?
            .underline(true),
    )]);
    let pen = text.outline()?;
    let advance = text.measure()?.lines()[0].advance();
    let length = 14.;
    let radius = length / std::f64::consts::TAU;
    let guide = Path2D::circle(100., 100., radius)?;
    let item = Element::pathtext(guide, clipped(text))
        .transform(Transform2D::figure_px())
        .bend(true)
        .reverse(true)
        .upright(true)
        .align(PathAlign::Center)
        .at(PathStation::Fraction(0.25))?;
    let plot = Plot::drawing().size(200, 200).add_named(item, "pen")?;
    let frame = plot.render_for_picking()?;
    let metrics = frame.output().text_metrics(plot.element_ref("pen")?)?;
    let unit = &metrics.path().unwrap().units()[0];
    assert!((unit.advance() - advance).abs() < 1e-7);
    let (start, end) = unit.interval();
    assert!((end - start - length).abs() < 1e-7);

    // Each cut discards ink that would otherwise wrap into the counter.
    for x in [-5_f64, 5.] {
        let (s, c) = (x / radius).sin_cos();
        let mut would_wrap = false;
        for i in -33..0 {
            let y = f64::from(i) + 0.25;
            let point = (100. + (radius - y) * s, 100. - (radius - y) * c);
            let ink = |u| pen.contains_point((u + advance / 2., y), pen.get_fill_rule());
            let hit = ink(x);
            would_wrap |= !hit && ink(x - length.copysign(x));
            assert_eq!(!frame.hit_test(point)?.is_empty(), hit, "{x} {y}");
        }
        assert!(would_wrap, "missing overlap from the opposite port at {x}");
    }
    let excess = (advance - length) / 2.;
    let [(x, y), _] = unit.page_baseline();
    assert!((x - (100. + excess)).hypot(y - (100. + radius)) < 1e-7);
    Ok(())
}

#[test]
fn arc_uses_both_endpoint_normals_on_the_unsplit_shifted_cluster() -> Result<()> {
    let guide = Path2D::arc(
        (120., 140.),
        60.,
        -96.,
        ArcEnd::sweep(12.),
        AngleUnit::Degree,
    )?;
    let run = TextRun::from("O").style(TextRunStyle::default().font_size(48.)?.offset(3., 2.)?);
    let text = Text::runs(vec![run]);
    let pen = text.outline()?;
    let item = Element::pathtext(guide, clipped(text))
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .reverse(true)
        .upright(true)
        .normal_offset(5.)?;
    let clip =
        DataClip::path(Path2D::rect(0., 0., 126., 180.)?)?.transform(Transform2D::figure_px())?;
    let plot = Plot::drawing()
        .size(240, 180)
        .add_named(Element::from(item).clip(clip), "arc")?;
    let reference = plot.element_ref("arc")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(&reference)?;
    let path = m.path().unwrap();
    assert!(path.is_flipped());
    assert!((path.length() - 55. * 12_f64.to_radians()).abs() < 1e-7);
    assert_eq!(path.units()[0].interval(), (0., path.length()));
    // The full pen reads rightwards at the top of the radius-55 arc.
    // A constant-width strip in that frame would miss the upper flares.
    let left = 120. - m.lines()[0].advance() / 2.;
    let mut counts = [0; 3];
    for x in (100..127).step_by(3) {
        for y in (43..90).step_by(3) {
            let p = (f64::from(x) + 0.25, f64::from(y) + 0.25);
            let inside = (p.0 - 120.).abs() < (140. - p.1) * 6_f64.to_radians().tan();
            let hit =
                p.0 < 126. && pen.contains_point((p.0 - left, p.1 - 85.), pen.get_fill_rule());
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
fn clipping_the_returning_port_preserves_the_outgoing_branch() -> Result<()> {
    // End inside the return box. A global mask through x=60 would
    // also cut the first box on the outgoing leg.
    let guide = Path2D::from_points([(40., 40.), (73., 40.), (73., 70.), (60., 70.)], false)?;
    let label = clipped(Text::runs(vec![red_box()?; 4]));
    let item = Element::pathtext(guide, label).transform(Transform2D::figure_px());
    let frame = Plot::drawing()
        .size(120, 120)
        .add(item)?
        .render_for_picking()?;
    assert!(!frame.hit_test((55., 35.))?.is_empty());
    assert!(frame.hit_test((55., 75.))?.is_empty());
    assert!(!frame.hit_test((65., 75.))?.is_empty());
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
    // Reverse from the second vertex. Only four pixels of the last
    // advance remain; the first box overhangs the departing port.
    let item = Element::pathtext(
        Path2D::rect(60., 60., 42., 40.)?,
        clipped(Text::runs(boxes)),
    )
    .transform(Transform2D::figure_px())
    .reverse(true)
    .at(122.)?;
    let plot = Plot::drawing().size(180, 160).add_named(item, "corner")?;
    let frame = plot.render_for_picking()?;
    let m = frame.output().text_metrics(plot.element_ref("corner")?)?;
    let units = m.path().unwrap().units();
    assert_eq!(units[0].tangent(), (-1., 0.));
    assert_eq!(units[8].interval(), (282., 286.));
    assert_eq!(units[8].page_baseline(), [(102., 64.), (102., 44.)]);
    for p in [(99., 65.), (95., 62.)] {
        assert!(!frame.hit_test(p)?.is_empty(), "{p:?}");
    }
    for p in [(105., 65.), (95., 55.)] {
        assert!(frame.hit_test(p)?.is_empty(), "{p:?}");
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
    let out = closed.render()?;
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
    // Compare the two overhanging pen ends at the selected cut.
    let control = opened
        .render()?
        .text_metrics(opened.element_ref("label")?)?;
    let other = control.path().unwrap().units();
    for (i, end) in [(0, 0), (19, 1)] {
        let (x, y) = units[i].page_baseline()[end];
        let (p, q) = other[i].page_baseline()[end];
        assert!((x - p).hypot(y - q) < 1e-7);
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
