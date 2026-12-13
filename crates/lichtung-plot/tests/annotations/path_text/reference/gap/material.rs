//! Stroke material belongs to the original operation, not a retained piece.
use super::{dash::png, line};
use lichtung_plot::{
    coordinates::{Affine2D, Transform2D},
    elements::Path2D,
    output::Format,
    style::{ColorStop, LineCap, LinePattern, Paint, PaintSpace, Stroke},
    Color, Element, Plot, Result,
};

fn stops(alpha: f64) -> Result<[ColorStop; 2]> {
    Ok([
        ColorStop::new(0., Color::rgba(210, 0, 0, alpha)?)?,
        ColorStop::new(1., Color::rgba(0, 0, 210, 0.5)?)?,
    ])
}

#[test]
fn a_solid_stroke_keeps_its_two_dimensional_box_after_removing_a_leg() -> Result<()> {
    let path = Path2D::from_points([(20., 20.), (20., 90.), (280., 90.)], false)?;
    let paint = Paint::radial((0.5, 1.), 0.5, stops(1.)?)?;
    for cap in [LineCap::Butt, LineCap::Square] {
        let plot = Plot::drawing().size(320, 180).add_named(
            Element::path(path.clone())
                .transform(Transform2D::figure_px())
                .stroke(Stroke::new(paint.clone(), 8.)?.cap(cap)),
            "road",
        )?;
        let road = plot.element_ref("road")?;
        let before = png(&plot.render()?, 320)?;
        let frame = plot
            .add(Element::pathtext(&road, " ").at(60.)?.gap(65.)?)?
            .render_for_picking()?;
        let after = png(frame.output(), 320)?;
        assert!(frame.hit_test((50., 90.))?.is_empty());
        assert!(!frame.hit_test((140., 90.))?.is_empty());
        assert_ne!(after.pixel(140, 90), after.pixel(220, 90));
        let svg = frame.output().encode(Format::svg())?;
        assert!(std::str::from_utf8(&svg)
            .unwrap()
            .contains("gradientTransform=\"matrix(260 0 0 70 20 20)\""));
        // The radial shader can round a channel either way when the
        // painted scanline starts at a different pixel.
        let row = 4 * (90 * 320 + 100)..4 * (90 * 320 + 276);
        for (&a, &b) in after.data()[row.clone()].iter().zip(&before.data()[row]) {
            assert!(a.abs_diff(b) <= 1, "{cap:?}: {a} vs {b}");
        }
    }
    Ok(())
}

#[test]
fn both_gradients_keep_the_box_of_a_removed_bezier_and_their_own_transform() -> Result<()> {
    // The quadratic determines the left and both vertical extrema.
    // Its control point is outside the actual box (20,60)-(280,120).
    let path = Path2D::new()
        .move_to(20., 120.)?
        .quad_to(80., 0., 140., 120.)?
        .move_to(100., 90.)?
        .line_to(280., 90.)?;
    let main = Paint::linear((0., 0.), (1., 0.), stops(0.)?)?
        .transform(Affine2D::matrix(0.5, 0., 0.25, 1., 0.125, 0.)?)?;
    let gap =
        Paint::radial((0.5, 0.5), 0.5, stops(1.)?)?.transform(Affine2D::translate(0.125, 0.25)?)?;
    let pen = Stroke::new(main, 8.)?.pattern(LinePattern::dashes([12., 8.], 2.)?.gap_paint(gap));
    let plot = Plot::drawing().size(320, 180).add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .stroke(pen),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let before = png(&plot.render()?, 320)?;
    let frame = plot
        .add(Element::pathtext(&road, " ").gap(500.)?)?
        .add(Element::pathtext(&road, " ").part(1).at(64.)?.gap(14.)?)?
        .render_for_picking()?;
    let out = frame.output();
    let svg = out.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    for (tag, matrix) in [
        ("linearGradient", "matrix(130 0 65 60 52.5 60)"),
        ("radialGradient", "matrix(260 0 0 60 52.5 75)"),
    ] {
        let gradient = doc.descendants().find(|n| n.has_tag_name(tag)).unwrap();
        assert_eq!(gradient.attribute("gradientUnits"), Some("userSpaceOnUse"));
        assert_eq!(gradient.attribute("gradientTransform"), Some(matrix));
    }
    let after = png(out, 320)?;
    let replay = Plot::drawing()
        .size(320, 180)
        .add(out.drawn_element(&road)?)?
        .render()?;
    assert!(after.data() == png(&replay, 320)?.data());
    for x in 183..279 {
        assert_eq!(before.pixel(x, 90), after.pixel(x, 90), "x={x}");
        assert!(!frame.hit_test((f64::from(x) + 0.5, 90.))?.is_empty());
    }
    for x in [154, 165] {
        assert_eq!(after.pixel(x, 90), after.pixel(0, 0));
        assert!(frame.hit_test((f64::from(x), 90.))?.is_empty());
    }
    Ok(())
}

#[test]
fn a_flat_box_suppresses_only_its_object_gradient_even_after_outlining() -> Result<()> {
    let relative = Paint::linear((0., 0.), (1., 0.), stops(1.)?)?;
    let coordinates = Paint::linear((20., 90.), (280., 90.), stops(0.75)?)?
        .space(PaintSpace::Coordinates(Box::new(Transform2D::figure_px())))?;
    for (main, gap, first) in [
        (relative.clone(), coordinates.clone(), false),
        (coordinates, relative, true),
    ] {
        let pen = Stroke::new(main, 6.)?
            .cap(LineCap::Round)
            .pattern(LinePattern::dashes([16., 16.], 0.)?.gap_paint(gap));
        let plot = Plot::drawing()
            .size(320, 180)
            .add_named(line(90.)?.stroke(pen), "road")?;
        let road = plot.element_ref("road")?;
        let before = plot.render_for_picking()?;
        let frame = plot
            .add(Element::pathtext(&road, " ").at(144.)?.gap(26.)?)?
            .render_for_picking()?;
        for (x, on) in [(28, first), (44, !first), (220, first), (236, !first)] {
            for f in [&before, &frame] {
                assert_eq!(!f.hit_test((f64::from(x), 90.))?.is_empty(), on);
            }
        }
        let original = png(before.output(), 320)?;
        let after = png(frame.output(), 320)?;
        for (x, on) in [(28, first), (44, !first), (220, first), (236, !first)] {
            assert_eq!(original.pixel(x, 90), after.pixel(x, 90));
            assert_eq!(after.pixel(x, 90) != after.pixel(0, 0), on);
        }
        for x in [156, 172] {
            assert_eq!(after.pixel(x, 90), after.pixel(0, 0));
        }
    }
    let single = Paint::linear((0., 0.), (1., 0.), [stops(1.)?[0]])?;
    let plot = Plot::drawing()
        .size(320, 180)
        .add_named(line(90.)?.stroke(Stroke::new(single, 6.)?), "road")?;
    let road = plot.element_ref("road")?;
    assert!(plot
        .add(Element::pathtext(road, " ").gap(8.)?)?
        .render()
        .is_err_and(|e| e.to_string().contains("single-stop gradient")));
    Ok(())
}

#[test]
fn curved_dashes_share_constant_gradient_alpha_but_reject_spatial_overlap() -> Result<()> {
    let path = Path2D::new()
        .move_to(20., 90.)?
        .quad_to(80., 20., 140., 90.)?
        .move_to(20., 120.)?
        .line_to(280., 120.)?
        .move_to(44., 18.)?
        .line_to(44., 165.)?;
    let plot = |paint| -> Result<_> {
        let pen = Stroke::new(paint, 6.)?.pattern(LinePattern::dashes([10., 10.], 3.)?);
        let plot = Plot::drawing().size(320, 180).add_named(
            Element::path(path.clone())
                .transform(Transform2D::figure_px())
                .stroke(pen),
            "road",
        )?;
        let road = plot.element_ref("road")?;
        plot.add(Element::pathtext(road, " ").gap(14.)?)
    };
    let gradient = |a| Paint::linear((0., 0.), (0., 1.), stops(a)?);
    let image = png(&plot(gradient(0.5)?)?.render()?, 320)?;
    assert_eq!(image.pixel(44, 120), image.pixel(64, 120));
    assert_ne!(image.pixel(44, 120), image.pixel(0, 0));
    for paint in [
        gradient(0.)?,
        Paint::hatch(35., 8., 2., Color::rgb(0, 0, 0))?,
    ] {
        assert!(plot(paint)?
            .render()
            .is_err_and(|e| e.to_string().contains("separate curved dash operands")));
    }
    Ok(())
}

#[test]
fn pattern_holes_follow_the_original_grid_and_move_with_frozen_ink() -> Result<()> {
    let tile = Paint::tile_element(
        Element::rect(0., 0., 4., 8.)?
            .no_stroke()
            .fill_paint(Color::rgba(20, 120, 20, 0.5)?),
        (8., 8.),
    )?
    .origin((3., 0.))?
    .transform(Affine2D::translate(1., 0.)?)?;
    let hatch = Paint::hatch(90., 8., 4., Color::rgba(120, 0, 20, 0.75)?)?.origin((2., 0.))?;
    let pen =
        Stroke::new(tile, 10.)?.pattern(LinePattern::dashes([16., 16.], 0.)?.gap_paint(hatch));
    let plot = Plot::drawing()
        .size(320, 180)
        .add_named(line(90.)?.stroke(pen), "road")?;
    let road = plot.element_ref("road")?;
    let before = plot.render_for_picking()?;
    let frame = plot
        .add(Element::pathtext(&road, " ").at(120.)?.gap(20.)?)?
        .render_for_picking()?;
    let frozen = Element::frozen(frame.output().drawn_element(&road)?).offset(13., 9.)?;
    let moved = Plot::drawing()
        .size(320, 180)
        .add(frozen)?
        .render_for_picking()?;
    let original = png(before.output(), 320)?;
    let after = png(frame.output(), 320)?;
    let shifted = png(moved.output(), 320)?;
    for x in (22..280).step_by(4) {
        if (160..170).contains(&x) {
            continue;
        }
        let covered = x % 8 == 6;
        let cut = (120..160).contains(&x);
        let point = f64::from(x);
        assert_eq!(
            !before.hit_test((point, 90.))?.is_empty(),
            covered,
            "original {x}"
        );
        assert_eq!(
            !frame.hit_test((point, 90.))?.is_empty(),
            covered && !cut,
            "cut {x}"
        );
        assert_eq!(
            !moved.hit_test((point + 13., 99.))?.is_empty(),
            covered && !cut,
            "moved {x}"
        );
        let pixel = after.pixel(x, 90);
        assert_eq!(pixel, shifted.pixel(x + 13, 99), "frozen {x}");
        assert_eq!(
            pixel,
            if cut {
                after.pixel(0, 0)
            } else {
                original.pixel(x, 90)
            },
            "x={x}"
        );
        assert_eq!(pixel != after.pixel(0, 0), covered && !cut, "x={x}");
    }
    Ok(())
}
