//! Offset reservations belong to the same source occurrence, not the
//! closest point or the same fraction of the unshifted contour.
use super::{dash, distance, stroke};
use kurbo::{ParamCurve, ParamCurveArclen, PathEl, Point, QuadBez};
use lichtung_plot::{
    coordinates::{Affine2D, Transform2D},
    elements::{AngleUnit, ArcEnd, Path2D},
    style::{LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn different_parallels_merge_only_after_inverting_each_padded_advance() -> Result<()> {
    // P has a forward derivative cone on [0,1]. The inward parallel
    // needs extra curvature splits around the vertex (radius 50).
    let curve = QuadBez::new((20., 160.), (120., -40.), (220., 160.));
    let path = Path2D::new()
        .move_to(20., 160.)?
        .quad_to(120., -40., 220., 160.)?;
    let plot = Plot::drawing().size(240, 200).add_named(
        Element::path(path).transform(Transform2D::figure_px()),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    // dy/dx = 4t-2. Integrate ds and the tangent turn independently
    // to place the outside padded cuts at known source parameters.
    let station = |t: f64, d: f64| {
        let primitive = |v: f64| 25. * (v * v.hypot(1.) + v.asinh()) + d * v.atan();
        primitive(4. * t - 2.) - primitive(-2.)
    };
    let first = Element::pathtext(&road, "I")
        .normal_offset(-36.)?
        .align(PathAlign::Start)
        .at(station(0.30, -36.) + 11.)?;
    let last = Element::pathtext(&road, "I")
        .reverse(true)
        .upright(true)
        .normal_offset(-25.)?
        .align(PathAlign::Start)
        .at(station(1., 25.) - station(0.68, 25.) + 38.)?;
    let plain = plot
        .clone()
        .add_named(first.clone(), "first")?
        .add_named(last.clone(), "last")?;
    let before = plain.render()?;
    let plot = plot
        .add_named(last.gap(38.)?, "last")?
        .add_named(first.gap(11.)?, "first")?;
    let out = plot.render()?;
    for name in ["first", "last"] {
        let m = out.text_metrics(plot.element_ref(name)?)?;
        assert_eq!(m, before.text_metrics(plain.element_ref(name)?)?);
        assert_eq!(m.path().unwrap().is_flipped(), name == "last");
    }
    let ink = stroke(&out)?;
    let [PathEl::MoveTo(p0), PathEl::QuadTo(p1, p2), PathEl::MoveTo(q0), PathEl::QuadTo(q1, q2)] =
        ink.elements()
    else {
        panic!("expected two retained quadratic subcurves: {ink:?}");
    };
    for (actual, expected) in [
        (QuadBez::new(*p0, *p1, *p2), curve.subsegment(0. ..0.30)),
        (QuadBez::new(*q0, *q1, *q2), curve.subsegment(0.68..1.)),
    ] {
        for t in [0., 0.5, 1.] {
            assert!(
                actual.eval(t).distance(expected.eval(t)) < 2e-6,
                "{actual:?} != {expected:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn reversed_inward_ellipse_wraps_on_q_but_cuts_and_dashes_on_p() -> Result<()> {
    // For radii (100,50), integrating hypot(100 sin u,50 cos u) from
    // 0 to 0.7 gives 41.70747... . Subtract 20 atan(2 tan 0.7) on Q.
    let pad = 21.005_859_451_94 - 3.;
    let point = |u: f64| (160. + 100. * u.cos(), 80. - 50. * u.sin());
    for dashed in [false, true] {
        let mut pen = Stroke::new(Color::rgb(0, 0, 0), 4.)?;
        if dashed {
            pen = pen.pattern(LinePattern::dashes([10., 10.], 3.)?);
        }
        let ring = Element::path(Path2D::circle(80., 80., 50.)?)
            .transform(Transform2D::figure_px().after(Affine2D::scale(2., 1.)?))
            .no_fill()
            .stroke(pen);
        let plot = Plot::drawing().size(300, 160).add_named(ring, "ring")?;
        let road = plot.element_ref("ring")?;
        let label = Element::pathtext(&road, "    ")
            .align(PathAlign::End)
            .reverse(true)
            .normal_offset(20.)?
            .upright(true)
            .at(3.)?;
        let plain = plot.clone().add_named(label.clone(), "label")?;
        let before = plain.render()?;
        let plot = plot.add_named(label.gap(pad)?, "label")?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let metrics = out.text_metrics(plot.element_ref("label")?)?;
        assert_eq!(metrics, before.text_metrics(plain.element_ref("label")?)?);
        let m = metrics.path().unwrap();
        assert!(m.is_closed() && m.interval().0 < 0.);
        assert!((m.length() - (484.422_411_027_384 - 20. * std::f64::consts::TAU)).abs() < 1e-6);
        assert!(frame.hit_test(point(0.))?.is_empty());
        assert!(frame.hit_test(point(0.6))?.is_empty());
        assert!(!frame.hit_test(point(0.75))?.is_empty());
        if dashed {
            let (original, _, _) = dash::pattern(&before)?;
            let (path, array, offset) = dash::pattern(out)?;
            assert_eq!(original, path);
            let mut s = -offset;
            let mut last_on = 0.;
            for pair in array.chunks_exact(2) {
                if pair[0] > 0. {
                    last_on = s + pair[0];
                }
                s += pair[0] + pair[1];
            }
            assert!(
                (last_on - (484.422_411_027_384 - 41.707_470_101_4)).abs() < 2e-6,
                "{last_on}"
            );
            let replay = Plot::drawing()
                .size(300, 160)
                .add(out.drawn_element(&road)?)?
                .render()?;
            let a = dash::png(&before, 600)?;
            let b = dash::png(out, 600)?;
            assert_eq!(b.data(), dash::png(&replay, 600)?.data());
            for y in 0..b.height() {
                for x in 0..400 {
                    assert_eq!(a.pixel(x, y), b.pixel(x, y), "{x},{y}");
                }
            }
        } else {
            let ink = stroke(out)?;
            let end = ink.elements().last().unwrap().end_point().unwrap();
            assert!(end.distance(Point::from(point(0.7))) < 2e-6, "{end:?}");
            assert!(distance(&ink, point(0.)) > 30.);
        }
    }
    Ok(())
}

#[test]
fn open_multiturn_offset_clamps_only_the_selected_pass_and_rejects_collapse() -> Result<()> {
    let arc = Path2D::arc((90., 90.), 45., 0., ArcEnd::sweep(720.), AngleUnit::Degree)?;
    let plot = Plot::drawing().size(180, 180).add_named(
        Element::path(arc).transform(Transform2D::figure_px()),
        "arc",
    )?;
    let road = plot.element_ref("arc")?;
    let label = Element::pathtext(&road, " ")
        .reverse(true)
        .align(PathAlign::End)
        .at(12.)?
        .gap(18.)?;
    let out = plot
        .clone()
        .add(label.clone().normal_offset(15.)?)?
        .render()?;
    // 30 px on radius 30 removes the final radian, not the first visit.
    let ink = stroke(&out)?;
    let length = ink.segments().map(|s| s.arclen(1e-8)).sum::<f64>();
    assert!(
        (length - 45. * (2. * std::f64::consts::TAU - 1.)).abs() < 0.01,
        "{length}"
    );
    assert!(distance(&ink, (135., 90.)) < 1e-6);
    let end = ink.elements().last().unwrap().end_point().unwrap();
    assert!(end.distance(Point::new(90. + 45. * 1_f64.cos(), 90. - 45. * 1_f64.sin())) < 2e-6);
    assert!(plot
        .add(label.normal_offset(45.)?)?
        .render()
        .is_err_and(|e| e.to_string().contains("degenerate")));
    Ok(())
}
