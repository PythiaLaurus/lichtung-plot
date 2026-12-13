//! Path guides bind the same axes and effective windows as authored marks.

use super::path_metrics;
use lichtung_plot::{
    coordinates::{
        Affine2D, AxisInterval, AxisRef, AxisScale, AxisSide, SecondaryAxis, Transform2D,
    },
    elements::{ElementQuery, Layer, LayerSlot, Path2D},
    layout::{PanelPath, RectRef},
    text::PathAlign,
    Canvas, Element, Plot, Result,
};

#[test]
fn layer_binding_uses_side_index_own_breaks_and_direction() -> Result<()> {
    let top = AxisRef::secondary(AxisSide::Top, 1);
    let right = AxisRef::secondary(AxisSide::Right, 0);
    let panel = Plot::drawing()
        .size(400, 300)
        .x_limits(0., 100.)
        .y_limits(0., 10.)
        .x_breaks([AxisInterval::open(4., 6.)?])?
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 10.)?
                .visible(false),
        )?
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Right)
                .limits(0., 5.)?
                .visible(false),
        )?
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(1., 64.)?
                .scale(AxisScale::log(2.)?)?
                .reversed(true)?
                .breaks([AxisInterval::open(8., 16.)?])?
                .visible(false),
        )?;
    // u=-1..128 after the shear. The top scale has five retained
    // octaves, then a translation clips 20px off the first run.
    let tf = Transform2D::data()
        .before(Affine2D::matrix(1., 0., 1., 1., 0., 0.)?)
        .after(Affine2D::translate(20., 0.)?);
    let guide = Path2D::from_points([(-3.5, 2.5), (125.5, 2.5)], false)?;
    let item = Element::pathtext(guide, "X")
        .align(PathAlign::Center)
        .visible_only(true);
    for part in 0..2 {
        let layer = Layer::new([item.clone().part(part).into()])
            .transform(tf.clone())?
            .x_axis(top.clone())?
            .y_axis(right.clone())?;
        let plot = panel.clone().add(layer)?;
        let out = plot.render()?;
        let area = out
            .layout_report()?
            .rect(&RectRef::plot_area(PanelPath::root()))?;
        let metrics = out.text_metrics(plot.element_ref(ElementQuery::root())?)?;
        let p = metrics.path().unwrap();
        let len = if part == 0 {
            0.576 * area.width() - 20.
        } else {
            0.384 * area.width() + 20.
        };
        let mid = area.left()
            + if part == 0 {
                area.width() - len / 2.
            } else {
                len / 2.
            };
        assert_eq!((p.part(), p.source_contour()), (part, 0));
        let (x, y) = p.page_samples()[1];
        assert!(
            (p.length() - len).abs() < 1e-7
                && (x - mid).hypot(y - area.top() - area.height() / 2.) < 1e-7,
            "{p:?}"
        );
        assert!(p.tangent().0 < 0.);
    }
    // A complete element transform replaces the layer binding. Inside
    // the blend the x child's explicit top axis overrides the parent.
    let blend = Transform2D::blend(
        Transform2D::data()
            .x_axis(top.clone())
            .after(Affine2D::translate(20., 0.)?),
        Transform2D::data(),
    )?
    .x_axis(AxisRef::X);
    let layer = Layer::new([item.transform(blend).into()])
        .x_axis(top)?
        .y_axis(right)?;
    let plot = panel.add(layer)?;
    let out = plot.render()?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let metrics = out.text_metrics(plot.element_ref(ElementQuery::root())?)?;
    let p = metrics.path().unwrap();
    assert!((p.page_samples()[1].1 - area.top() - 0.75 * area.height()).abs() < 1e-7);
    assert!((p.length() - 0.576 * area.width() + 20.).abs() < 1e-7);
    Ok(())
}

#[test]
fn registered_secondary_auto_range_is_shared_without_training_on_the_guide() -> Result<()> {
    let axis = AxisRef::secondary(AxisSide::Right, 0);
    let child = |lo: f64| -> Result<_> {
        let training =
            Layer::new([Element::line_xy([0., 1.], [lo, lo + 10.])?]).y_axis(axis.clone())?;
        let item = Element::pathtext(Path2D::from_points([(0.5, 0.), (0.5, 40.)], false)?, "X")
            .align(PathAlign::Center)
            .transform(Transform2D::data().y_axis(axis.clone()));
        Plot::drawing()
            .size(400, 300)
            .x_limits(0., 1.)
            .y_limits(0., 1.)
            .secondary_axis(SecondaryAxis::independent(AxisSide::Right).visible(false))?
            .add(training)?
            .add(item)
    };
    let first = child(10.)?;
    let label = first.element_ref(LayerSlot::Added(1))?;
    let output = first.render()?;
    let height = output
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?
        .height();
    let single = output.text_metrics(&label)?;
    assert!(
        (single.path().unwrap().length() - height * 40. / 11.).abs() < 1e-7,
        "{single:?}"
    );
    let canvas = Canvas::grid(1, 2)?
        .size(800, 300)
        .panel(0, 0, first)?
        .panel(0, 1, child(20.)?)?
        .range_group(axis, [(0, 0), (0, 1)])?;
    let out = canvas.render()?;
    for col in 0..2 {
        let at = |slot| {
            ElementQuery::root()
                .panel((0, col).into())
                .slot(LayerSlot::Added(slot))
        };
        let label = canvas.element_ref(at(1))?;
        let metrics = out.text_metrics(&label)?;
        let p = metrics.path().unwrap();
        // The two padded auto windows combine to [9.5,30.5].
        let height = out
            .layout_report()?
            .rect(&RectRef::plot_area((0, col)))?
            .height();
        assert!((p.length() - height * 40. / 21.).abs() < 1e-7, "{p:?}");
    }
    Ok(())
}

#[test]
fn bad_secondary_bindings_identify_the_used_component() -> Result<()> {
    let panel = Plot::drawing()
        .size(400, 300)
        .secondary_axis(SecondaryAxis::independent(AxisSide::Right).visible(false))?
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 1.)?
                .scale(AxisScale::function(Ok, Ok))?
                .visible(false),
        )?;
    let path = Path2D::from_points([(0., 0.), (1., 1.)], false)?;
    for (id, reason) in [
        (
            AxisRef::secondary(AxisSide::Top, 0),
            "custom scale has no derivative bounds",
        ),
        (
            AxisRef::secondary(AxisSide::Top, 2),
            "missing secondary axis Top[2]",
        ),
        (
            AxisRef::secondary(AxisSide::Right, 0),
            "Right[0] has wrong orientation",
        ),
    ] {
        let label = Element::pathtext(path.clone(), "X").transform(Transform2D::data().x_axis(id));
        let err = path_metrics(&panel.clone().add(label)?)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("part 0")
                && err.contains("command 0")
                && err.contains("x projection")
                && err.contains(reason),
            "{err}"
        );
    }
    Ok(())
}
