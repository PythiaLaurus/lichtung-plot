//! A reciprocal guide lives on the open arms of its source denominator.

use super::{log_line_primitive, path_metrics};
use lichtung_plot::{
    coordinates::{
        Affine2D, AxisInterval, AxisRef, AxisScale, AxisSide, SecondaryAxis, Transform2D,
        UnitTransform,
    },
    elements::{ElementQuery, ElementRole, Layer, Path2D},
    layout::{PanelPath, RectRef},
    output::Format,
    text::PathAlign,
    Element, Plot, Result, Text, TextRun, TextRunStyle,
};

fn axis(side: AxisSide, c: f64) -> Result<SecondaryAxis> {
    Ok(SecondaryAxis::converted(side, UnitTransform::reciprocal(c)?)?.visible(false))
}

#[test]
fn pole_splits_both_arms_before_selection_and_css_clipping() -> Result<()> {
    let panel = Plot::drawing()
        .size(400, 240)
        .x_limits(1., 5.)
        .y_limits(0., 1.)
        .secondary_axis(axis(AxisSide::Top, 4.)?)?;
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
    let item = Element::pathtext(guide, "X")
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

#[test]
fn reciprocal_logit_keeps_only_the_primary_domain_and_break_branches() -> Result<()> {
    let panel = Plot::drawing()
        .size(400, 240)
        .x_limits(0.2, 0.8)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Logit)
        .x_reversed(true)
        .x_breaks([AxisInterval::open(0.4, 0.5)?])?
        .secondary_axis(axis(AxisSide::Top, 1.)?)?;
    let area = panel
        .render()?
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let item = Element::pathtext(Path2D::from_points([(-2., 0.5), (10., 0.5)], false)?, "X")
        .transform(Transform2D::data().x_axis(AxisRef::secondary(AxisSide::Top, 0)))
        .align(PathAlign::Center);
    let err = path_metrics(&panel.clone().add(item.clone())?)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("unbounded logit") && err.contains("x=1"),
        "{err}"
    );
    let scale = 0.96 * area.width() / (4_f64.ln() + (8_f64 / 3.).ln());
    for (part, length) in [(0, scale * 4_f64.ln()), (1, scale * (8_f64 / 3.).ln())] {
        let path = path_metrics(
            &panel
                .clone()
                .add(item.clone().part(part).visible_only(true))?,
        )?;
        assert!(
            (path.length() - length).abs() < 1e-7 && path.tangent().0 > 0.,
            "{path:?}"
        );
    }
    // Ordinary clipping does not truncate the finite second arm at u=5.
    let full = path_metrics(&panel.add(item.part(1))?)?;
    assert!((full.length() - scale * 6_f64.ln()).abs() < 1e-7);
    Ok(())
}

#[test]
fn negative_reciprocal_log_quadratic_freezes_the_selected_displaced_arm() -> Result<()> {
    use kurbo::Shape;
    // x=t, u=-t², t=-2..2. The positive middle control is invalid
    // for Log(-8/u); the source itself only touches zero at t=0.
    let panel = Plot::drawing()
        .size(500, 300)
        .x_limits(-2., 2.)
        .y_limits(2., 8.)
        .y_scale(AxisScale::Log10)
        .secondary_axis(axis(AxisSide::Right, -8.)?)?;
    let guide = Path2D::new().move_to(-2., -4.)?.quad_to(0., 4., 2., -4.)?;
    let spaces = Text::runs(vec![
        TextRun::from("      ").style(TextRunStyle::default().font_size(32.)?.underline(true))
    ]);
    let item = Element::pathtext(guide, spaces)
        .part(1)
        .align(PathAlign::Center)
        .normal_offset(6.)?;
    let bind = |el| Layer::new([el]).y_axis(AxisRef::secondary(AxisSide::Right, 0));
    let err = path_metrics(&panel.clone().add(bind(item.clone().into())?)?)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("reciprocal") && err.contains("y=0 at t=0.5"),
        "{err}"
    );
    let plot = panel.add(bind(item.visible_only(true).into())?)?;
    let layer = plot.element_ref(ElementQuery::root())?;
    let leaf = plot.element_ref(ElementQuery::children(&layer).role(ElementRole::PathText))?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let metrics = out.text_metrics(&leaf)?;
    let path = metrics.path().unwrap();
    let slope = area.width() / 4.;
    let log_scale = area.height() / 2_f64.ln();
    let angle = |t: f64| (log_scale / t).atan2(slope);
    let distance = |t| {
        log_line_primitive(t, log_scale, slope) - log_line_primitive(1., log_scale, slope)
            + 6. * (angle(t) - angle(1.))
    };
    assert_eq!((path.part(), path.source_contour()), (1, 0));
    assert!((path.length() - distance(2.)).abs() < 1e-7, "{path:?}");
    let (x, y) = path.page_samples()[1];
    let (tx, ty) = path.tangent();
    let t = log_scale * tx / (slope * ty);
    assert!((distance(t) - path.length() / 2.).abs() < 2e-7);
    assert!(
        (x - area.left() - slope * (t + 2.) - 6. * ty)
            .hypot(y - area.top() - log_scale * t.ln() + 6. * tx)
            < 2e-7
    );
    let ink = (x - 4. * ty, y + 4. * tx);
    assert!(frame
        .hit_test(ink)?
        .iter()
        .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&leaf)));
    let replay = Plot::drawing()
        .size(500, 300)
        .add(out.drawn_element(&leaf)?)?
        .render()?;
    let svg = replay.encode(Format::svg().preserve_text(false))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    assert!(doc
        .descendants()
        .filter(|n| n.has_tag_name("path"))
        .filter_map(|n| n.attribute("d"))
        .filter(|d| d.contains('C'))
        .any(|d| kurbo::BezPath::from_svg(d).unwrap().contains(ink.into())));
    assert_eq!(out.encode(Format::png())?, replay.encode(Format::png())?);
    Ok(())
}

#[test]
fn mixed_reciprocal_symlog_rows_clip_a_pole_and_cross_the_threshold_together() -> Result<()> {
    let scale = AxisScale::symlog(2., 1., 2.)?;
    let panel = Plot::drawing()
        .size(400, 400)
        .x_limits(1., 4.)
        .y_limits(1., 4.)
        .x_scale(scale.clone())
        .y_scale(scale)
        .secondary_axis(axis(AxisSide::Top, 4.)?)?
        .secondary_axis(axis(AxisSide::Right, -8.)?)?;
    let area = panel
        .render()?
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let (width, height) = (area.width(), area.height());
    // For f = (S(4/u)-1)/2, post-affines give fractions
    // (1.25 f - .125, 1 - .75 f). Only .1..=.9 survives, with a single
    // straight offset crossing both derivative changes at f=.5.
    let base = Transform2D::data()
        .x_axis(AxisRef::secondary(AxisSide::Top, 0))
        .y_axis(AxisRef::secondary(AxisSide::Right, 0))
        .before(Affine2D::scale(1., -2.)?);
    let tf = base
        .clone()
        .after(Affine2D::translate(-area.left(), -area.top())?)
        .after(Affine2D::matrix(
            1.,
            -0.25 * height / width,
            -0.25 * width / height,
            0.5,
            area.left() + width / 8.,
            area.top() + height / 2.,
        )?);
    let item = Element::pathtext(Path2D::from_points([(0., 0.), (4., 4.)], false)?, "X")
        .transform(tf)
        .visible_only(true)
        .normal_offset(5.)?
        .align(PathAlign::Center);
    let path = path_metrics(&panel.clone().add(item.clone())?)?;
    let length = width.hypot(0.6 * height);
    assert!((path.length() - length).abs() < 1e-7, "{path:?}");
    let (x, y) = path.page_samples()[1];
    assert!(
        (x - area.left() - width / 2. - 3. * height / length)
            .hypot(y - area.top() - 0.625 * height - 5. * width / length)
            < 2e-7
    );
    // 4/u == -8/(-2u). Their opposite CSS weights cancel exactly
    // even at a coincident panel edge.
    let edge = base.after(Affine2D::matrix(
        height / 256.,
        0.,
        width / 256.,
        1.,
        area.left() - (area.left() * height + width * (area.top() + height)) / 256.,
        0.,
    )?);
    let path = path_metrics(&panel.add(item.transform(edge))?)?;
    assert!((path.length() - height).abs() < 1e-7);
    Ok(())
}
