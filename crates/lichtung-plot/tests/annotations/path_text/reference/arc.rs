//! Directed source arcs, not their chords or painted outlines.
use lichtung_plot::{
    coordinates::{Affine2D, Transform2D},
    data::SourceRows,
    elements::{AngleUnit, ElementEdit, ElementQuery, Layer},
    style::Paint,
    text::PathAlign,
    Color, Element, NumericValues, Plot, Result,
};
use std::f64::consts::PI;

#[test]
fn stop_keeps_negative_turns_through_an_elliptical_map() -> Result<()> {
    let arc = Element::arc();
    let layer =
        Layer::new([Element::group([arc])
            .transform(Transform2D::figure_px().after(Affine2D::scale(2., 1.)?))])
        .arc_stop(
            NumericValues::new("cx", [80.]),
            NumericValues::new("cy", [90.]),
            NumericValues::new("r", [45.]),
            NumericValues::new("start", [90.]),
            NumericValues::new("stop", [-810.]),
            AngleUnit::Degree,
        )?;
    let plot = Plot::drawing().size(320, 180).add_named(layer, "orbit")?;
    let root = plot.element_ref("orbit")?;
    let plot = plot.add_named(
        Element::pathtext(root, "I")
            .align(PathAlign::Center)
            .upright(false),
        "label",
    )?;
    let out = plot.render()?;
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    let p = metrics.path().unwrap();
    // 2.5 negative turns, semi-axes 90 and 45. Halfway is angle -360°.
    assert!(!p.is_closed());
    assert!((p.length() - 2.5 * 435.980_169_924_645_45).abs() < 1e-6);
    let (x, y) = p.page_samples()[1];
    assert!((x - 250.).hypot(y - 90.) < 1e-6 && p.tangent().1 < -0.999);
    Ok(())
}

#[test]
fn sibling_arcs_cannot_share_a_row_owner() -> Result<()> {
    let layer = Layer::new([Element::group([
        Element::arc().name("live")?,
        Element::arc().name("other")?,
    ])
    .transform(Transform2D::figure_px())])
    .arc_sweep(
        NumericValues::new("cx", [80.]),
        NumericValues::new("cy", [70.]),
        NumericValues::new("r", [40.]),
        NumericValues::new("start", [PI]),
        NumericValues::new("sweep", [-PI]),
        AngleUnit::Radian,
    )?
    .source_rows(SourceRows::new([42])?)?;
    let plot = Plot::drawing().size(240, 180).add_named(layer, "marks")?;
    let marks = plot.element_ref("marks")?;
    let branch = plot.element_ref(ElementQuery::children(&marks))?;
    let live = plot.element_ref(ElementQuery::children(&branch).name("live"))?;
    let other = plot.element_ref(ElementQuery::children(&branch).name("other"))?;
    assert!(plot
        .clone()
        .pathtext(marks.row_slot(0), "ambiguous")
        .is_err());
    assert!(plot
        .clone()
        .edit_elements([marks.row_id(42)], [ElementEdit::visible(false)])
        .is_err());
    let plot = plot
        .edit_elements([other.row_slot(0)], [ElementEdit::visible(false)])?
        .edit_elements(
            [live.row_id(42)],
            [
                ElementEdit::line_width(8.)?,
                ElementEdit::fill(Paint::Solid(Color::rgb(80, 40, 10))),
                ElementEdit::transform(
                    Transform2D::figure_px().after(Affine2D::translate(40., 0.)?),
                ),
            ],
        )?;
    let plot = plot.add_named(
        Element::pathtext(live.row_slot(0), "I").align(PathAlign::Center),
        "name",
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    assert!(out.drawn_element(&marks.row_id(42)).is_err());
    assert!(out.drawn_element(&other.row_id(42)).is_err());
    assert!(out.drawn_element(&live.row_slot(0))?.height() > 43.);
    // The fill belongs to this record as well as its stroke.
    for point in [(120., 90.), (120., 112.)] {
        assert!(frame
            .hit_test(point)?
            .iter()
            .filter_map(|h| h.element())
            .any(|e| e.reference() == Some(&live.row_id(42))
                && e.source_rows().unwrap().as_slice() == [42]));
    }
    let metrics = out.text_metrics(plot.element_ref("name")?)?;
    let (x, y) = metrics.path().unwrap().page_samples()[1];
    assert!((x - 120.).hypot(y - 110.) < 1e-6);
    Ok(())
}
