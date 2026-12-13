//! The first encounter numbers the run. Only a real MoveTo resets travel.
use lichtung_plot::{
    coordinates::AxisInterval,
    elements::Path2D,
    style::{LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn a_cut_loop_turns_through_its_seam_and_restarts_dashes_only_at_reentry() -> Result<()> {
    let rect = Path2D::new()
        .move_to(1., 1.)?
        .line_to(1., 4.)?
        .line_to(9., 4.)?
        .line_to(9., 1.)?
        .close();
    let plot = Plot::drawing()
        .size(400, 240)
        .x_limits(0., 10.)
        .y_limits(0., 5.)
        .x_breaks([AxisInterval::open(4., 6.)?])?
        .add_named(
            Element::path(rect).no_fill().stroke(
                Stroke::new(Color::rgb(0, 0, 0), 6.)?.pattern(LinePattern::dashes([10., 10.], 3.)?),
            ),
            "rect",
        )?;
    let road = plot.element_ref("rect")?;
    // Part 0 runs left from (192,192), through the original seam at
    // station 144, then up and right. Part 1 starts anew at (208,48).
    let plot = plot.add_named(
        Element::pathtext(&road, " ")
            .align(PathAlign::End)
            .at(50.)?
            .gap(12.)?,
        "label",
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    let m = metrics.path().unwrap();
    assert!(!m.is_closed() && (m.length() - 432.).abs() < 1e-7);
    for (point, hit) in [
        ((150., 192.), false),
        ((110., 192.), true),
        ((48., 184.), false),
        ((48., 174.), true),
        ((210., 48.), true),
        ((220., 48.), false),
    ] {
        assert_eq!(!frame.hit_test(point)?.is_empty(), hit, "{point:?}");
    }
    Ok(())
}
