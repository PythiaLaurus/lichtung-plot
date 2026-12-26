//! Gap ownership is by traversal, not by page coordinates or paint.
mod breaks;
mod closed;
mod curves;
mod dash;
mod effects;
mod material;
mod nonlinear;
mod offset;
mod records;
mod visible;

use super::super::ink::{distance, stroke};
use lichtung_plot::{
    coordinates::{DataClip, Transform2D},
    elements::{ElementEdit, ElementQuery, Layer, Path2D},
    style::{LinePattern, Stroke},
    Canvas, Color, Element, Plot, Result,
};

fn line(y: f64) -> Result<Element> {
    Ok(
        Element::path(Path2D::from_points([(20., y), (280., y)], false)?)
            .transform(Transform2D::figure_px()),
    )
}

#[test]
fn a_hidden_label_does_not_cut_the_same_road_in_another_panel() -> Result<()> {
    let plot = Plot::drawing().add_named(
        Element::path(Path2D::from_points([(20., 90.), (280., 90.)], false)?)
            .transform(Transform2D::panel_px()),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let plot = plot.add_named(Element::pathtext(&road, "I").gap(500.)?, "labels")?;
    let canvas = Canvas::grid(1, 2)?
        .size(640, 180)
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?;
    let group = super::child(&canvas, 1, "labels")?;
    let left = super::child(&canvas, 0, "road")?;
    let right = super::child(&canvas, 1, "road")?;
    let out = canvas
        .edit_elements([group], [ElementEdit::opacity(0.)?])?
        .render()?;
    assert!(out.drawn_element(&left)?.is_empty());
    assert!((out.drawn_element(&right)?.width() - 260.).abs() < 1e-6);
    Ok(())
}

#[test]
fn mapped_width_sets_both_dash_clocks_before_cutting_one_visit() -> Result<()> {
    use lichtung_plot::{scales::WidthScale, style::DashUnit, NumericValues};
    let pattern = LinePattern::dashes([2., 3.], 2.5)?
        .dash_unit(DashUnit::LineWidth)
        .gap_paint(Color::rgba(0, 0, 210, 0.75)?);
    let path = Element::line_xy([20., 260., 260., 140., 140.], [90., 90., 140., 140., 58.])?
        .stroke(Stroke::new(Color::rgba(210, 0, 0, 0.5)?, 1.)?.pattern(pattern));
    let layer = Layer::new([path])
        .clip(DataClip::Visible)?
        .line_width(
            NumericValues::new("w", [4.; 5]),
            WidthScale::linear(2., 6.)?.domain(2., 6.)?,
        )?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(320, 180).add_named(layer, "lines")?;
    let root = plot.element_ref("lines")?;
    let road = plot.element_ref(ElementQuery::children(&root))?;
    let out = plot
        .add(Element::pathtext(&road, " ").at(120.)?.gap(16.)?)?
        .render()?;
    let after = dash::png(&out, 320)?;
    // The width-4 clock is [8,12] at phase 10. Station 460
    // returns vertically through the gap in the complementary color.
    assert_eq!(after.pixel(133, 90), after.pixel(0, 0));
    let crossing = after.pixel(140, 90).unwrap();
    assert!(crossing.blue() > crossing.red());
    // At station 471.5 the width-4 cycle is red; the base width would still be blue.
    let beyond = after.pixel(140, 78).unwrap();
    assert!(beyond.red() > beyond.blue());
    Ok(())
}
