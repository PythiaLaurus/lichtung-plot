//! A closed traversal has one real seam; coincident endpoints need not.
use lichtung_plot::{
    coordinates::{DataClip, Transform2D},
    elements::Path2D,
    style::{LineCap, LineJoin, LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn padding_wraps_only_on_a_real_close_even_with_coincident_endpoints() -> Result<()> {
    let open = Path2D::from_points(
        [
            (30., 30.),
            (130., 30.),
            (130., 130.),
            (30., 130.),
            (30., 30.),
        ],
        false,
    )?;
    let clip =
        DataClip::path(Path2D::rect(31., 31., 1., 1.)?)?.transform(Transform2D::figure_px())?;
    for closed in [false, true] {
        let path = if closed {
            open.clone().close()
        } else {
            open.clone()
        };
        let plot = Plot::drawing().size(160, 160).add_named(
            Element::path(path)
                .no_fill()
                .transform(Transform2D::figure_px())
                .stroke(Stroke::new(Color::rgb(0, 0, 0), 12.)?)
                .clip(clip.clone()),
            "loop",
        )?;
        let road = plot.element_ref("loop")?;
        let plot = plot.add_named(
            Element::pathtext(&road, " ")
                .align(PathAlign::End)
                .at(390.)?
                .gap(24.)?,
            "label",
        )?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let metrics = out.text_metrics(plot.element_ref("label")?)?;
        assert_eq!(metrics.path().unwrap().is_closed(), closed);
        // Only padding crosses station 400. In the open case the other
        // endpoint still inks the clip, despite sharing its position.
        assert_eq!(frame.hit_test((31.5, 31.5))?.is_empty(), closed);
        assert_eq!(out.drawn_element(&road)?.is_empty(), closed);
    }
    Ok(())
}

#[test]
fn translucent_dashes_share_one_paint_across_a_real_seam_and_independent_moves() -> Result<()> {
    // At the seam the final five and initial seven pixels form one
    // mitered dash. The open sibling restarts at the original phase.
    let mixed = Path2D::rect(30., 30., 101., 100.)?
        .move_to(54., 8.)?
        .line_to(54., 8.)?
        .line_to(54., 145.)?
        .move_to(156., 155.)?
        .line_to(156., 155.)?;
    let pen = Stroke::new(Color::rgba(0, 0, 0, 0.5)?, 12.)?
        .cap(LineCap::Round)
        .join(LineJoin::Miter)
        .pattern(LinePattern::dashes([10., 10., 10., 10., 0., 10.], 3.)?);
    let plot = Plot::drawing().size(180, 180).add_named(
        Element::path(mixed)
            .transform(Transform2D::figure_px())
            .no_fill()
            .stroke(pen),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let plot = plot.add(Element::pathtext(&road, " ").at(55.)?.gap(8.)?)?;
    let frame = plot.render_for_picking()?;
    let after = super::dash::png(frame.output(), 360)?;
    // The seam has a miter; the crossing and the single pass share alpha.
    assert!(!frame.hit_test((25., 25.))?.is_empty());
    assert_ne!(after.pixel(108, 22), after.pixel(0, 0));
    assert_eq!(after.pixel(108, 60), after.pixel(108, 22));
    // A genuine dot, a dot at the exact end, a reserved edge and a zero-length contour.
    assert!(!frame.hit_test((67., 30.))?.is_empty());
    assert!(frame.hit_test((54., 145.))?.is_empty());
    assert!(frame.hit_test((75., 30.))?.is_empty());
    assert!(frame.hit_test((156., 155.))?.is_empty());

    // A cut starting exactly at the seam must flatten the incoming cap.
    let cut = plot
        .add(Element::pathtext(&road, " ").at(0.)?.gap(0.)?)?
        .render_for_picking()?;
    assert!(cut.hit_test((25., 25.))?.is_empty());
    assert!(cut.hit_test((30., 27.))?.is_empty());
    assert!(!cut.hit_test((30., 32.))?.is_empty());
    Ok(())
}
