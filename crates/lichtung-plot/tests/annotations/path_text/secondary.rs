//! Path guides bind the same axes and effective windows as authored marks.

use lichtung_plot::{
    coordinates::{
        Affine2D, AxisInterval, AxisRef, AxisSide, SecondaryAxis, Transform2D, UnitTransform,
    },
    elements::{ElementQuery, Path2D},
    layout::{PanelPath, RectRef},
    text::PathAlign,
    Element, Plot, Result,
};

#[test]
fn converted_break_edge_is_exact_before_mixed_viewport_cuts() -> Result<()> {
    let panel = Plot::drawing()
        .size(400, 300)
        .x_limits(0., 4.)
        .y_limits(0., 10.)
        .x_breaks([AxisInterval::open(1., 2.)?])?
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Top, UnitTransform::affine(-3., 14.)?)?
                .visible(false),
        )?
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Right, UnitTransform::affine(5., 8.)?)?
                .visible(false),
        )?;
    // (11 - 14) / -3 is exactly the retained edge 1. Multiplying by
    // the rounded reciprocal instead would put the whole line in the gap.
    let tf = Transform2D::data()
        .x_axis(AxisRef::secondary(AxisSide::Top, 0))
        .y_axis(AxisRef::secondary(AxisSide::Right, 0))
        .after(Affine2D::matrix(1., 0., 1., 1., 0., 0.)?);
    let plot = panel.add(
        Element::pathtext(Path2D::from_points([(11., -2.), (11., 68.)], false)?, "X")
            .transform(tf)
            .visible_only(true)
            .align(PathAlign::Center),
    )?;
    let out = plot.render()?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let metrics = out.text_metrics(plot.element_ref(ElementQuery::root())?)?;
    let p = metrics.path().unwrap();
    let x = area.left() + 0.32 * area.width();
    let bottom = area.left() + area.width() - x;
    let top = area.top();
    assert!(bottom < top + area.height());
    assert!(
        (p.length() - (bottom - top) * 2_f64.sqrt()).abs() < 1e-7,
        "{p:?}"
    );
    let (u, v) = p.page_samples()[1];
    assert!((u - x - v).hypot(v - top.midpoint(bottom)) < 1e-7);
    Ok(())
}
