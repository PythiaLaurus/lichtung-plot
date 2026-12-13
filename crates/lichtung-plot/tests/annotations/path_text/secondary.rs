//! Path guides bind the same axes and effective windows as authored marks.

use super::path_metrics;
use lichtung_plot::{
    coordinates::{
        Affine2D, AxisInterval, AxisRef, AxisScale, AxisSide, SecondaryAxis, Transform2D,
        UnitTransform,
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

#[test]
fn negative_conversion_uses_the_primary_log_branch_and_freezes_its_offset() -> Result<()> {
    use kurbo::Shape;
    use lichtung_plot::{elements::ElementRole, output::Format, Text, TextRun, TextRunStyle};
    let panel = Plot::drawing()
        .size(400, 300)
        .x_limits(1., 64.)
        .y_limits(0., 80.)
        .x_scale(AxisScale::log(2.)?)
        .x_reversed(true)
        .x_breaks([AxisInterval::open(4., 8.)?])?
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Top, UnitTransform::affine(-3., 14.)?)?
                .visible(false),
        )?;
    // Shear into secondary units (14 - 3t), then invert to primary t.
    // The selected run spans 8..64 after clipping, three of five octaves.
    let tf = Transform2D::data()
        .before(Affine2D::matrix(1., 0., -4., 1., 14., 0.)?)
        .after(Affine2D::translate(0., -3.)?);
    let guide = Path2D::from_points([(-1., -1.), (128., 128.)], false)?;
    let spaces = Text::runs(vec![
        TextRun::from("      ").style(TextRunStyle::default().font_size(32.)?.underline(true))
    ]);
    let item = Element::pathtext(guide, spaces)
        .normal_offset(6.)?
        .align(PathAlign::Center);
    let bind = |el| {
        Layer::new([el])
            .transform(tf.clone())?
            .x_axis(AxisRef::secondary(AxisSide::Top, 0))
    };
    let err = path_metrics(&panel.clone().add(bind(item.clone().into())?)?)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("unbounded") && err.contains("x=0") && err.contains("command 1"),
        "{err}"
    );
    let plot = panel.add(bind(item.part(1).visible_only(true).into())?)?;
    let layer = plot.element_ref(ElementQuery::root())?;
    let leaf = plot.element_ref(ElementQuery::children(&layer).role(ElementRole::PathText))?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let metrics = out.text_metrics(&leaf)?;
    let path = metrics.path().unwrap();
    let log_scale = 0.96 * area.width() / (5. * 2_f64.ln());
    let slope = area.height() / 80.;
    let angle = |x: f64| (-slope).atan2(-log_scale / x);
    let distance = |x| {
        super::log_line_primitive(x, log_scale, slope)
            - super::log_line_primitive(8., log_scale, slope)
            + 6. * (angle(x) - angle(8.))
    };
    assert_eq!((path.part(), path.source_contour()), (1, 0));
    assert!((path.length() - distance(64.)).abs() < 1e-7, "{path:?}");
    let (x, y) = path.page_samples()[1];
    let (tx, ty) = path.tangent();
    let t = log_scale * ty / (slope * tx);
    assert!((distance(t) - path.length() / 2.).abs() < 2e-7);
    assert!(
        (x - area.left() - log_scale * (64. / t).ln() - 6. * ty)
            .hypot(y - area.top() - area.height() + slope * t + 3. + 6. * tx)
            < 2e-7
    );

    // The underline is four CSS pixels below Q. Hit geometry, both SVG
    // modes and raster replay must use that same parallel.
    let ink = (x - 4. * ty, y + 4. * tx);
    assert!(frame
        .hit_test(ink)?
        .iter()
        .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&leaf)));
    let replay = Plot::drawing()
        .size(400, 300)
        .add(out.drawn_element(&leaf)?)?
        .render()?;
    for (output, preserve) in [(out, true), (&replay, false)] {
        let bytes = output.encode(Format::svg().preserve_text(preserve))?;
        let svg = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
        assert!(svg
            .descendants()
            .filter(|n| n.has_tag_name("path"))
            .filter_map(|n| n.attribute("d"))
            .filter(|d| d.contains('C'))
            .any(|d| kurbo::BezPath::from_svg(d).unwrap().contains(ink.into())));
    }
    assert_eq!(replay.encode(Format::png())?, out.encode(Format::png())?);
    Ok(())
}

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

#[test]
fn converted_reflection_changes_the_offset_side_on_a_mixed_axis_circle() -> Result<()> {
    let panel = Plot::drawing()
        .size(400, 400)
        .y_limits(0., 10.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 10.)?
                .visible(false),
        )?
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Right, UnitTransform::affine(-3., 15.)?)?
                .visible(false),
        )?;
    // Reflection by the inverse cancels the upward data axis. Choose
    // the source scale for equal CSS radii on the actual panel.
    let area = panel
        .render()?
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let tf = Transform2D::data()
        .x_axis(AxisRef::secondary(AxisSide::Top, 0))
        .y_axis(AxisRef::secondary(AxisSide::Right, 0))
        .before(Affine2D::scale(1., 3. * area.width() / area.height())?);
    let item = Element::pathtext(Path2D::circle(5., 0., 2.)?, "X")
        .transform(tf)
        .normal_offset(5.)?
        .align(PathAlign::Center);
    let p = path_metrics(&panel.add(item)?)?;
    let radius = area.width() / 5. + 5.;
    assert!(p.is_closed() && (p.length() - std::f64::consts::TAU * radius).abs() < 1e-7);
    let (x, y) = p.page_samples()[1];
    assert!(
        (x - area.left() - area.width() / 2. + radius).hypot(y - area.top() - area.height() / 2.)
            < 1e-7
    );
    assert!(p.tangent().1 < -0.999);
    Ok(())
}

#[test]
fn non_affine_units_project_marks_but_only_bounded_inverses_project_guides() -> Result<()> {
    let tf = Transform2D::data().y_axis(AxisRef::secondary(AxisSide::Right, 0));
    for transform in [
        UnitTransform::function(Ok, Ok),
        UnitTransform::reciprocal(4.)?,
    ] {
        let callback = transform.is_function();
        let panel = Plot::drawing()
            .size(400, 300)
            .x_limits(0., 1.)
            .y_limits(1., 4.)
            .secondary_axis(SecondaryAxis::converted(AxisSide::Right, transform)?.visible(false))?
            .add(Element::text("mark").at((0.5, 2.), tf.clone())?)?;
        let mark = panel.element_ref(ElementQuery::root())?;
        assert!(panel
            .render()?
            .text_metrics(&mark)?
            .page_ink_bounds()
            .is_some());
        let guide = Path2D::from_points([(0., 1.), (1., 4.)], false)?;
        let plot = panel.add(Element::pathtext(guide, "X").transform(tf.clone()))?;
        if !callback {
            plot.render()?;
            continue;
        }
        let err = plot.render().unwrap_err().to_string();
        assert!(
            err.contains("part 0")
                && err.contains("command 0")
                && err.contains("y projection")
                && err.contains("Right[0]")
                && err.contains("Function inverse has no derivative bounds"),
            "{err}"
        );
    }
    Ok(())
}
