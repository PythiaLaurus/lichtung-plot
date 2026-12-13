//! The native carrier stroke is projected independently of its label.
use kurbo::{BezPath, ParamCurveNearest, PathEl, Point};
use lichtung_plot::{
    coordinates::{AxisInterval, AxisRef, AxisScale, AxisSide, SecondaryAxis, Transform2D},
    elements::{ElementQuery, GuideRangeEffect, Path2D},
    layout::{PanelPath, RectRef},
    output::Format,
    text::PathAlign,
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
fn projected_native_ink_meets_its_label_and_ends_at_each_break_edge() -> Result<()> {
    for secondary in [true, false] {
        for gap in [None, Some((34., 67.)), Some((31., 32.))] {
            let base = Plot::drawing().size(460, 300).y_limits(0., 1.);
            let (plot, tf) = if secondary {
                let axis = SecondaryAxis::independent(AxisSide::Top)
                    .limits(1., 100.)?
                    .visible(false);
                let axis = if let Some((lo, hi)) = gap {
                    axis.breaks([AxisInterval::open(lo, hi)?])?
                } else {
                    axis.scale(AxisScale::Log10)?
                };
                (
                    base.x_limits(0., 1.).secondary_axis(axis)?,
                    Transform2D::data().x_axis(AxisRef::secondary(AxisSide::Top, 0)),
                )
            } else {
                let base = base.x_limits(1., 100.);
                let plot = if let Some((lo, hi)) = gap {
                    base.x_breaks([AxisInterval::open(lo, hi)?])?
                } else {
                    base.x_scale(AxisScale::Log10)
                };
                (plot, Transform2D::data())
            };
            let shape = Path2D::from_points([(1., 0.), (100., 1.)], false)?;
            let plot = plot.add_named(Element::path(shape).transform(tf), "road")?;
            let unlabelled = stroke(&plot.render()?)?;
            let road = plot.element_ref("road")?;
            let leaf = plot.element_ref(ElementQuery::children(&road))?;
            let plot = plot.add_named(
                Element::pathtext(&road, "R").align(PathAlign::Center),
                "label",
            )?;
            let frame = plot.render_for_picking()?;
            let out = frame.output();
            let ink = stroke(out)?;
            assert_eq!(ink, unlabelled);
            let metrics = out.text_metrics(plot.element_ref("label")?)?;
            let middle = metrics.path().unwrap().page_samples()[1];
            assert!(distance(&ink, middle) <= 0.15);
            assert!(frame
                .hit_test(middle)?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)));
            let area = out
                .layout_report()?
                .rect(&RectRef::plot_area(PanelPath::root()))?;
            let page = |u, x| {
                (
                    area.left() + area.width() * u,
                    area.top() + area.height() * (100. - x) / 99.,
                )
            };
            if let Some((lo, hi)) = gap {
                let end = 0.96 * (lo - 1.) / (99. - hi + lo);
                assert!(distance(&ink, page(end, lo)) <= 0.15);
                assert!(distance(&ink, page(end + 0.04, hi)) <= 0.15);
                assert!(distance(&ink, page(end + 0.02, lo.midpoint(hi))) > 1.);
            } else {
                for i in 0..=100 {
                    let x = 1. + 0.99 * f64::from(i);
                    assert!(distance(&ink, page(x.log10() / 2., x)) <= 0.15);
                }
                let replay = Plot::drawing()
                    .size(460, 300)
                    .add(out.drawn_element(&leaf)?)?
                    .render()?;
                assert_eq!(stroke(&replay)?, ink);
            }
        }
    }
    Ok(())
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
