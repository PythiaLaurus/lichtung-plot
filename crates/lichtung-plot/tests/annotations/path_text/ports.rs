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
        let text = clipped(Text::runs(vec![run]).alt_text("original"));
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
    for native in [true, false] {
        let svg = out.encode(Format::svg().preserve_text(native))?;
        let svg = std::str::from_utf8(&svg).unwrap();
        assert_eq!(svg.matches("aria-label=\"original\"").count(), 1);
        assert_eq!(svg.contains(">O</"), native);
    }
    let replay = Plot::drawing().size(240, 180).add(piece)?.render()?;
    assert_eq!(out.encode(Format::png())?, replay.encode(Format::png())?);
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
fn returning_port_extends_the_full_box_frame_but_never_cuts_the_earlier_branch() -> Result<()> {
    let mut boxes = vec![red_box()?; 8];
    // This entire pen is past the end. Its displaced ink returns through it.
    boxes.push(red_box()?.style(TextRunStyle::default().offset(-20., 14.)?));
    let path = Path2D::from_points([(40., 80.), (126., 80.), (126., 120.), (106., 120.)], false)?
        .move_to(40., 160.)?
        .line_to(180., 160.)?;
    let plot = Plot::drawing().size(200, 180).add_named(
        Element::path(path).transform(Transform2D::figure_px()),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let item = Element::pathtext(&road, clipped(Text::runs(boxes))).gap(0.)?;
    let plot = plot.add_named(item, "boxes")?;
    let reference = plot.element_ref(ElementQuery::children(&plot.element_ref("boxes")?))?;
    let road = plot.element_ref(ElementQuery::children(&road))?;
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
    let hit = |p| -> Result<bool> {
        Ok(frame
            .hit_test(p)?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&reference)))
    };
    assert!(hit((45., 75.))? && hit((109., 125.))?);
    assert!(!hit((103., 125.))? && !hit((80., 125.))?);
    assert!(hit((109., 139.))? && !hit((103., 139.))?);
    let png = frame
        .output()
        .encode(Format::png().sizing(PngSizing::Width(400)))?;
    let pix = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
    for (x, y, red) in [
        (45, 75, true),
        (109, 125, true),
        (103, 125, false),
        (109, 139, true),
        (103, 139, false),
    ] {
        let c = pix.pixel(2 * x, 2 * y).unwrap();
        assert_eq!(c.red() > c.green(), red, "{x},{y}");
    }
    assert!(frame
        .hit_test((60., 80.))?
        .iter()
        .all(|h| h.element().and_then(|e| e.reference()) != Some(&road)));
    assert!(!frame.hit_test((60., 160.))?.is_empty());
    let piece = frame.output().drawn_element(&reference)?;
    assert_eq!(piece.ink_bounds(), m.visible_bounds());
    let replay = Plot::drawing()
        .size(200, 180)
        .add(piece)?
        .render_for_picking()?;
    assert!(!replay.hit_test((45., 75.))?.is_empty() && replay.hit_test((103., 125.))?.is_empty());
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
