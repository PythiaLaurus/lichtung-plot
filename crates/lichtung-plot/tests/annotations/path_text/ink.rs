//! The native carrier stroke is projected independently of its label.
use kurbo::{BezPath, ParamCurveNearest, PathEl, Point};
use lichtung_plot::{
    coordinates::{AxisInterval, AxisScale, Transform2D},
    elements::{GuideRangeEffect, Path2D},
    output::Format,
    Element, Output, Plot, Result,
};

pub(super) fn stroke(out: &Output) -> Result<BezPath> {
    let bytes = out.encode(Format::svg().preserve_text(true))?;
    let svg = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let path = svg
        .descendants()
        .find(|n| n.has_tag_name("path") && n.attribute("stroke").is_some_and(|s| s != "none"))
        .unwrap();
    Ok(BezPath::from_svg(path.attribute("d").unwrap()).unwrap())
}

pub(super) fn distance(path: &BezPath, p: impl Into<Point>) -> f64 {
    let p = p.into();
    path.segments()
        .map(|s| s.nearest(p, 1e-5).distance_sq)
        .fold(f64::INFINITY, f64::min)
        .sqrt()
}

#[test]
fn native_projection_keeps_only_uninterrupted_closures_and_does_not_alias_turns() -> Result<()> {
    // Equal endpoints and midpoint hide both lobes from a midpoint test.
    let shape = Path2D::new()
        .move_to(55., 0.5)?
        .cubic_to(145., 1., -35., 0., 55., 0.5)?
        .close()
        .move_to(1., 0.1)?
        .line_to(2., 0.2)?
        .line_to(3., 0.1)?
        .close();
    let base = Plot::drawing()
        .size(460, 300)
        .x_limits(1., 100.)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Log10)
        .add(
            Element::path(shape)
                .no_fill()
                .stroke(lichtung_plot::style::Stroke::new(
                    lichtung_plot::Color::rgb(0, 0, 0),
                    1.,
                )?),
        )?;
    let full = stroke(&base.render()?)?;
    let closed = |p: &BezPath| {
        p.elements()
            .iter()
            .filter(|e| matches!(e, PathEl::ClosePath))
            .count()
    };
    assert_eq!(closed(&full), 2);
    for (x, y) in [(80.3125_f64, 0.640_625), (29.6875, 0.359_375)] {
        assert!(distance(&full, (230. * x.log10(), 300. * (1. - y))) <= 0.15);
    }
    let cut = stroke(&base.x_breaks([AxisInterval::open(31., 32.)?])?.render()?)?;
    assert_eq!(closed(&cut), 1);
    assert_eq!(
        cut.elements()
            .iter()
            .filter(|e| matches!(e, PathEl::MoveTo(_)))
            .count(),
        3
    );
    Ok(())
}

#[test]
fn native_quadratic_is_exact_on_linear_axes_and_splits_at_a_log_pole() -> Result<()> {
    // x(t) = 10(1-2t)^2 touches zero without a sign change.
    let path = Path2D::new()
        .move_to(10., 0.)?
        .quad_to(-10., 0.5, 10., 1.)?;
    let plot = Plot::drawing()
        .size(460, 300)
        .x_limits(1., 10.)
        .y_limits(0., 1.)
        .add(Element::path(path).range_effect(GuideRangeEffect::Exclude))?;
    let affine = stroke(&plot.render()?)?;
    assert!(matches!(
        affine.elements(),
        [PathEl::MoveTo(_), PathEl::QuadTo(..)]
    ));
    let log = stroke(&plot.x_scale(AxisScale::Log10).render()?)?;
    for y in [1. - 0.1_f64.sqrt(), 1. + 0.1_f64.sqrt()] {
        assert!(distance(&log, (0., 150. * y)) <= 0.15);
    }
    assert!(distance(&log, (0., 150.)) > 40.);
    Ok(())
}

#[test]
fn a_clip_between_open_beziers_has_no_frozen_or_pickable_stroke() -> Result<()> {
    use lichtung_plot::coordinates::DataClip;
    let path = Path2D::new()
        .move_to(20., 100.)?
        .quad_to(50., 20., 100., 60.)?
        .move_to(200., 60.)?
        .cubic_to(230., 45., 260., 45., 280., 100.)?;
    let clip =
        DataClip::path(Path2D::rect(120., 30., 60., 80.)?)?.transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(320, 180).add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .clip(clip),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let frame = plot.render_for_picking()?;
    assert!(frame.hit_test((150., 60.))?.is_empty());
    assert!(frame.output().drawn_element(&road)?.is_empty());
    Ok(())
}
