//! A reciprocal guide lives on the open arms of its source denominator.

use super::path_metrics;
use lichtung_plot::{
    coordinates::{Affine2D, AxisRef, AxisSide, SecondaryAxis, Transform2D, UnitTransform},
    elements::Path2D,
    layout::{PanelPath, RectRef},
    text::{PathAlign, TextLayout, TextOverflow},
    Element, Plot, Result, Text,
};

#[test]
fn pole_splits_both_arms_before_selection_and_css_clipping() -> Result<()> {
    let panel = Plot::drawing()
        .size(400, 240)
        .x_limits(1., 5.)
        .y_limits(0., 1.)
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Top, UnitTransform::reciprocal(4.)?)?.visible(false),
        )?;
    let area = panel
        .render()?
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    // CSS fraction .5+1/u after translation, including the arm outside
    // the primary window. The first command meets each side of zero.
    let tf = Transform2D::data()
        .x_axis(AxisRef::secondary(AxisSide::Top, 0))
        .after(Affine2D::translate(0.75 * area.width(), 0.)?);
    let guide = Path2D::new()
        .move_to(-4., 0.5)?
        .line_to(4., 0.5)?
        .move_to(0., 0.)?
        .line_to(0., 1.)?
        // This last arm is wholly invisible even though its midpoint
        // inverse overflows. Only full measurement counts it.
        .line_to(1e-310, 1.)?
        .move_to(4., 0.5)?
        .line_to(2., 0.5)?;
    // A pole remains a projection error even with spatial hiding enabled.
    let text = Text::new("X").layout(TextLayout::default().overflow(TextOverflow::hide()));
    let item = Element::pathtext(guide, text)
        .transform(tf)
        .align(PathAlign::Center);
    for (part, fraction) in [(0, 0.125), (1, 0.875)] {
        let arm = item.clone().part(part);
        let err = path_metrics(&panel.clone().add(arm.clone())?)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("source contour 0")
                && err.contains("command 1")
                && err.contains("reciprocal")
                && err.contains("x=0 at t=0.5"),
            "{err}"
        );
        let path = path_metrics(&panel.clone().add(arm.visible_only(true).reverse(true))?)?;
        assert_eq!((path.part(), path.source_contour()), (part, 0));
        assert!((path.length() - area.width() / 4.).abs() < 1e-7 && path.tangent().0 > 0.);
        assert!((path.page_samples()[1].0 - area.left() - area.width() * fraction).abs() < 1e-7);
    }
    let visible = path_metrics(&panel.clone().add(item.clone().visible_only(true).part(2))?)?;
    assert_eq!(visible.source_contour(), 2);
    let finite = path_metrics(&panel.add(item.part(3))?)?;
    assert_eq!(finite.source_contour(), 2);
    assert!((finite.length() - area.width() / 4.).abs() < 1e-7);
    Ok(())
}
