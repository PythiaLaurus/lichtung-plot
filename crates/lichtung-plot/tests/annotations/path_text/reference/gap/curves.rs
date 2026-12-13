use super::{distance, stroke};
use kurbo::{ParamCurve, ParamCurveArclen, PathEl, Point};
use lichtung_plot::{
    coordinates::{Affine2D, Transform2D},
    elements::{AngleUnit, ArcEnd, ElementEdit, ElementQuery, LayerOrder, Overlay, Path2D},
    output::{Format, PngSizing},
    style::{ArrowEnds, ArrowHead, ArrowStyle, LineCap, LinePattern, PathEffect, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

pub(super) fn filled(out: &lichtung_plot::Output) -> Result<Vec<String>> {
    let bytes = out.encode(Format::svg().preserve_text(true))?;
    let svg = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    Ok(svg
        .descendants()
        .filter(|n| n.has_tag_name("path") && n.attribute("fill").is_some_and(|f| f != "none"))
        .filter_map(|n| n.attribute("d").map(str::to_owned))
        .collect())
}

#[test]
fn mixed_beziers_keep_the_original_stations_fill_and_arrowheads() -> Result<()> {
    let quad = Path2D::new()
        .move_to(20., 130.)?
        .quad_to(50., 20., 120., 90.)?;
    let join = quad.arc_length();
    let path = quad.cubic_to(145., 190., 260., 10., 300., 90.)?;
    let total = path.arc_length();
    let road = Element::path(path)
        .transform(Transform2D::figure_px())
        .fill_paint(Color::rgb(10, 200, 10))
        .arrow(ArrowStyle::new(
            ArrowHead::Filled,
            ArrowEnds::Both,
            12.,
            10.,
        )?);
    let plot = Plot::drawing().size(320, 200).add_named(road, "road")?;
    let road = plot.element_ref("road")?;
    let first = Element::pathtext(&road, "I")
        .align(PathAlign::End)
        .at(join - 8.)?;
    let last = Element::pathtext(&road, "I")
        .align(PathAlign::Center)
        .reverse(true)
        .upright(true)
        .at(55.)?;
    let plain = plot
        .clone()
        .add_named(first.clone(), "first")?
        .add_named(last.clone(), "last")?;
    let before = plain.render()?;
    let plot = plot
        .add_with(
            first.gap(31.)?,
            Overlay::default().order(LayerOrder::Below).name("first"),
        )?
        .add_named(last.gap(4.)?, "last")?;
    let out = plot.render()?;
    for name in ["first", "last"] {
        assert_eq!(
            out.text_metrics(plot.element_ref(name)?)?,
            before.text_metrics(plain.element_ref(name)?)?
        );
    }
    let first = out.text_metrics(plot.element_ref("first")?)?;
    let last = out.text_metrics(plot.element_ref("last")?)?;
    let (a, b) = first.path().unwrap().interval();
    let (c, d) = last.path().unwrap().interval();
    assert!(b < join && b + 31. > join);
    let ink = stroke(&out)?;
    let mut lengths = Vec::new();
    let mut segments = ink.segments();
    for el in ink.iter() {
        match el {
            PathEl::MoveTo(_) => lengths.push(0.),
            PathEl::QuadTo(..) | PathEl::CurveTo(..) => {
                *lengths.last_mut().unwrap() += segments.next().unwrap().arclen(1e-9);
            }
            _ => panic!("lost curve: {el:?}"),
        }
    }
    assert_eq!(lengths.len(), 3);
    assert!(matches!(ink.elements()[1], PathEl::QuadTo(..)));
    let expected = [a - 31., total - d - 4. - (b + 31.), c - 4.];
    for (actual, expected) in lengths.iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-4, "{actual} {expected}");
    }
    let fills = filled(&before)?;
    assert_eq!(fills.len(), 3);
    assert_eq!(filled(&out)?, fills);
    let replay = Plot::drawing()
        .size(320, 200)
        .add(out.drawn_element(&road)?)?
        .render()?;
    assert_eq!(stroke(&replay)?, ink);
    assert_eq!(filled(&replay)?, fills);
    Ok(())
}

#[test]
fn only_the_first_visit_to_a_cubic_crossing_is_cut() -> Result<()> {
    // B(1/4) = B(3/4) = (100,100), with different tangents.
    let path = Path2D::new()
        .move_to(190., 10.)?
        .cubic_to(30., 230., 30., -30., 190., 190.)?;
    let kurbo::PathSeg::Cubic(cubic) = path.to_kurbo().segments().next().unwrap() else {
        unreachable!()
    };
    // Both visits fall inside on windows [105,145] and [175,215].
    for (pattern, cap) in [
        (LinePattern::Solid, LineCap::Butt),
        (LinePattern::Solid, LineCap::Round),
        (LinePattern::dashes([40., 30.], 35.)?, LineCap::Butt),
    ] {
        let dashed = pattern != LinePattern::Solid;
        let plot = Plot::drawing().size(240, 200).add_named(
            Element::path(path.clone())
                .transform(Transform2D::figure_px())
                .stroke(
                    Stroke::new(Color::rgb(0, 0, 0), 4.)?
                        .cap(cap)
                        .pattern(pattern),
                ),
            "loop",
        )?;
        let road = plot.element_ref("loop")?;
        let leaf = plot.element_ref(ElementQuery::children(&road))?;
        let first = cubic.subsegment(0. ..0.25).arclen(1e-9);
        let plot = plot.add_named(
            Element::pathtext(&road, "   ")
                .align(PathAlign::Center)
                .at(first)?
                .gap(12.)?,
            "label",
        )?;
        let frame = plot.render_for_picking()?;
        let ink = if cap == LineCap::Round {
            let m = frame.output().text_metrics(plot.element_ref("label")?)?;
            let cut = m.path().unwrap().interval().0 - 12.;
            for delta in [-0.5, 0.5] {
                let p = cubic.eval(cubic.inv_arclen(cut + delta, 1e-9));
                assert_eq!(frame.hit_test(p.into())?.is_empty(), delta > 0.);
            }
            assert!(!frame.hit_test((191., 9.))?.is_empty());
            None
        } else {
            Some(stroke(frame.output())?)
        };
        let png = frame
            .output()
            .encode(Format::png().sizing(PngSizing::Width(240)))?;
        let pixels = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
        // t=.28 and .72 pass x=93.232 at y=102.978 and 97.022.
        assert_eq!(pixels.pixel(93, 103), pixels.pixel(5, 5));
        assert_ne!(pixels.pixel(93, 97), pixels.pixel(5, 5));
        for (t, hit) in [
            (0.22, false),
            (0.28, false),
            (0.72, true),
            (0.75, true),
            (0.78, true),
        ] {
            let p = cubic.eval(t);
            // For dashes even the hidden visit stays in the paint path.
            if let Some(ink) = &ink {
                assert_eq!(distance(ink, p) < 1e-4, dashed || hit, "{t}");
            }
            assert_eq!(
                frame
                    .hit_test(p.into())?
                    .iter()
                    .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)),
                hit,
                "{t}"
            );
        }
    }
    Ok(())
}

#[test]
fn directed_arcs_use_unwrapped_circle_and_ellipse_travel_with_their_connector() -> Result<()> {
    for scale in [1., 2.] {
        let path = Path2D::new().move_to(135., 90.)?.append_arc(
            (80., 90.),
            45.,
            0.,
            ArcEnd::sweep(-450.),
            AngleUnit::Degree,
        )?;
        let plot = Plot::drawing().size(320, 180).add_named(
            Element::path(path)
                .transform(Transform2D::figure_px().after(Affine2D::scale(scale, 1.)?)),
            "arc",
        )?;
        let road = plot.element_ref("arc")?;
        let label = Element::pathtext(&road, "    ")
            .align(PathAlign::Center)
            .at(10. * scale
                + if scale > 1. {
                    43.454_868_490_000_22
                } else {
                    45. * std::f64::consts::FRAC_PI_4
                })?;
        let plain = plot.clone().add_named(label.clone(), "label")?;
        let plot = plot.add_named(label.gap(0.)?, "label")?;
        let out = plot.render()?;
        let metrics = out.text_metrics(plot.element_ref("label")?)?;
        let m = metrics.path().unwrap();
        assert_eq!(
            Some(m),
            plain
                .render()?
                .text_metrics(plain.element_ref("label")?)?
                .path()
        );
        let ink = stroke(&out)?;
        let [start, mid, end] = m.page_samples().map(Point::from);
        let idx = ink
            .elements()
            .iter()
            .rposition(|e| matches!(e, PathEl::MoveTo(_)))
            .unwrap();
        assert!(ink.elements()[idx - 1].end_point().unwrap().distance(start) < 2e-6);
        assert!(ink.elements()[idx].end_point().unwrap().distance(end) < 2e-6);
        // The final quarter-turn revisits the very same point.
        assert!(distance(&ink, mid) < 1e-4);
        assert_eq!(
            ink.iter()
                .filter(|e| matches!(e, PathEl::LineTo(_)))
                .count(),
            1
        );
    }
    Ok(())
}

#[test]
fn dash_reservations_are_local_to_the_cut_contour() -> Result<()> {
    let path = Path2D::new()
        .move_to(20., 90.)?
        .quad_to(80., 20., 140., 90.)?
        .move_to(20., 120.)?
        .line_to(280., 120.)?
        .move_to(52., 28.)?
        .line_to(52., 165.)?
        .move_to(44., 18.)?
        .line_to(44., 165.)?;
    let plot = Plot::drawing().size(320, 180).add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .opacity(0.5)?
            .fill_paint(Color::rgb(10, 200, 10))
            .arrow(ArrowStyle::new(
                ArrowHead::Filled,
                ArrowEnds::Both,
                12.,
                10.,
            )?)
            .stroke(Stroke::new(Color::rgba(0, 0, 0, 0.5)?, 6.)?.pattern(
                LinePattern::dashes([10., 10.], 3.)?.gap_paint(Color::rgba(200, 0, 0, 0.25)?),
            )),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let label = Element::pathtext(&road, " ")
        .align(PathAlign::Center)
        .gap(10.)?;
    let quad = plot.clone().add(label.clone())?.render_for_picking()?;
    assert!(!quad.hit_test((144., 120.))?.is_empty());
    let on_quad = (74., 54.); // t = 0.45, inside the [57,67] dash but outside the fill.
    assert!(quad.hit_test(on_quad)?.is_empty());
    check_displaced_shadow(plot.clone(), label.clone())?;
    let original = plot.render()?;
    let both = plot
        .clone()
        .add(label.clone().visible_only(true))?
        .add(label.clone().part(1))?
        .render_for_picking()?;
    assert!(both.hit_test(on_quad)?.is_empty());
    assert!(both.hit_test((144., 120.))?.is_empty());
    assert!(both.hit_test((151., 120.))?.is_empty());
    assert!(!both.hit_test((44., 120.))?.is_empty());
    let out = both.output();
    let replay = Plot::drawing()
        .size(320, 180)
        .add(out.drawn_element(&road)?)?
        .render()?;
    let before = super::dash::png(&original, 640)?;
    let after = super::dash::png(out, 640)?;
    assert_eq!(after.data(), super::dash::png(&replay, 640)?.data());
    // Stroke alpha applies once at the crossing, independently of
    // the fill and arrows. Element opacity encloses all three.
    assert_eq!(after.pixel(88, 240), after.pixel(128, 240));
    // Both passes also have an uncut crossing within the *same* paint.
    assert_eq!(after.pixel(104, 240), after.pixel(144, 240));
    assert_ne!(after.pixel(104, 240), after.pixel(88, 240));
    assert_eq!(after.pixel(302, 240), after.pixel(0, 0));
    for (x, y) in [
        (44, 120),
        (52, 120),
        (64, 120),
        (72, 120),
        (80, 80),
        (44, 161),
    ] {
        assert_eq!(
            after.pixel(2 * x, 2 * y),
            before.pixel(2 * x, 2 * y),
            "{x},{y}"
        );
    }
    // A projecting cap is expressible when only the straight
    // sibling is cut. The original curve remains a native stroke.
    let leaf = plot.element_ref(ElementQuery::children(&road))?;
    let plot = plot.add(label.part(1))?;
    let round = plot
        .clone()
        .edit_elements([leaf], [ElementEdit::line_cap(LineCap::Round)])?;
    for case in [plot, round] {
        let frame = case.render_for_picking()?;
        assert!(matches!(
            stroke(frame.output())?.elements()[1],
            PathEl::QuadTo(..)
        ));
        assert!(!frame.hit_test(on_quad)?.is_empty());
        assert!(frame.hit_test((144., 120.))?.is_empty());
        assert!(!frame.hit_test((180., 120.))?.is_empty());
        let png = super::dash::png(frame.output(), 640)?;
        assert_eq!(png.pixel(88, 240), before.pixel(88, 240));
        assert_eq!(png.pixel(148, 108), before.pixel(148, 108));
    }
    Ok(())
}

fn check_displaced_shadow(
    plot: lichtung_plot::Drawing,
    label: lichtung_plot::elements::PathText,
) -> Result<()> {
    let road = plot.element_ref("road")?;
    // A shadow retains the main clock, not the complementary paint.
    // Its displaced curve uses the same reservation and original fill.
    let shadow = plot.edit_elements(
        [road],
        [ElementEdit::path_effects([PathEffect::shadow(
            Color::rgba(0, 0, 0, 0.5)?,
            (12., 8.),
        )?])],
    )?;
    let uncut = shadow.render_for_picking()?;
    let cut = shadow.add(label)?.render_for_picking()?;
    for (point, before, after) in [
        ((86., 62.), true, false),
        ((92., 85.), true, true),
        ((76., 128.), true, true),
        ((84., 128.), false, false),
    ] {
        assert_eq!(!uncut.hit_test(point)?.is_empty(), before, "{point:?}");
        assert_eq!(!cut.hit_test(point)?.is_empty(), after, "{point:?}");
    }
    Ok(())
}
