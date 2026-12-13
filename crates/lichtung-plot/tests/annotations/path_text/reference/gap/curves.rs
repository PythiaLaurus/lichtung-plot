use super::dash::png;
use kurbo::{ParamCurve, ParamCurveArclen};
use lichtung_plot::{
    coordinates::Transform2D,
    elements::Path2D,
    style::{LineCap, LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn only_the_first_visit_to_a_cubic_crossing_is_cut() -> Result<()> {
    // B(1/4) = B(3/4) = (100,100), with different tangents.
    let path = Path2D::new()
        .move_to(190., 10.)?
        .cubic_to(30., 230., 30., -30., 190., 190.)?;
    let kurbo::PathSeg::Cubic(cubic) = path.to_kurbo().segments().next().unwrap() else {
        unreachable!()
    };
    let plot = Plot::drawing().size(240, 200).add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .stroke(Stroke::new(Color::rgb(0, 0, 0), 4.)?.cap(LineCap::Round)),
        "loop",
    )?;
    let road = plot.element_ref("loop")?;
    let first = cubic.subsegment(0. ..0.25).arclen(1e-9);
    let plot = plot.add_named(
        Element::pathtext(&road, "   ")
            .align(PathAlign::Center)
            .at(first)?
            .gap(12.)?,
        "label",
    )?;
    let frame = plot.render_for_picking()?;
    let m = frame.output().text_metrics(plot.element_ref("label")?)?;
    let cut = m.path().unwrap().interval().0 - 12.;
    for delta in [-0.5, 0.5] {
        let p = cubic.eval(cubic.inv_arclen(cut + delta, 1e-9));
        assert_eq!(frame.hit_test(p.into())?.is_empty(), delta > 0.);
    }
    assert!(!frame.hit_test((191., 9.))?.is_empty());
    let pixels = png(frame.output(), 240)?;
    // t=.28 and .72 pass x=93.232 at y=102.978 and 97.022.
    assert_eq!(pixels.pixel(93, 103), pixels.pixel(5, 5));
    assert_ne!(pixels.pixel(93, 97), pixels.pixel(5, 5));
    Ok(())
}

#[test]
fn curved_dash_paints_apply_alpha_once_at_uncut_crossings() -> Result<()> {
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
            .stroke(Stroke::new(Color::rgba(0, 0, 0, 0.5)?, 6.)?.pattern(
                LinePattern::dashes([10., 10.], 3.)?.gap_paint(Color::rgba(200, 0, 0, 0.25)?),
            )),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let label = Element::pathtext(&road, " ")
        .align(PathAlign::Center)
        .gap(10.)?;
    let original = plot.render()?;
    let both = plot
        .add(label.clone())?
        .add(label.part(1))?
        .render_for_picking()?;
    assert!(both.hit_test((74., 54.))?.is_empty());
    assert!(both.hit_test((144., 120.))?.is_empty());
    assert!(both.hit_test((151., 120.))?.is_empty());
    assert!(!both.hit_test((44., 120.))?.is_empty());
    let out = both.output();
    let before = png(&original, 640)?;
    let after = png(out, 640)?;
    // Each crossing must have the same opacity as a single pass of its color.
    assert_eq!(after.pixel(88, 240), after.pixel(128, 240));
    assert_eq!(after.pixel(104, 240), after.pixel(144, 240));
    assert_ne!(after.pixel(104, 240), after.pixel(88, 240));
    assert_eq!(after.pixel(302, 240), after.pixel(0, 0));
    assert_eq!(after.pixel(88, 240), before.pixel(88, 240));
    assert_eq!(after.pixel(104, 240), before.pixel(104, 240));
    Ok(())
}
