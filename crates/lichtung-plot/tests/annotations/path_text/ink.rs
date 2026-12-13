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

#[test]
fn curved_mask_slices_plain_text_metrics_and_extracted_ink() -> Result<()> {
    use lichtung_plot::{coordinates::DataClip, layout::Anchor, Text, TextRun, TextRunStyle};

    let tf = Transform2D::figure_px();
    let label = Text::runs(vec![
        TextRun::from("H").style(TextRunStyle::default().font_size(40.)?)
    ]);
    let h = label.measure()?.ink_bounds().unwrap().height();

    // Quadratic valley: bbox top `100 - h` lies above H while the vertex dips
    // to `y = 100` (H's vertical center), independent of glyph advance width.
    let valley = Path2D::new()
        .move_to(20., 100. - h)?
        .quad_to(100., 100. + h, 180., 100. - h)?
        .line_to(180., 100. + h)?
        .line_to(20., 100. + h)?
        .close();
    let item = Element::text(label)
        .at((100., 100.), tf.clone())?
        .anchor(Anchor::Center)
        .clip(DataClip::path(valley)?.transform(tf)?);

    let plot = Plot::drawing().size(200, 200).add_named(item, "H")?;
    let out = plot.render()?;
    let id = plot.element_ref("H")?;
    let m = out.text_metrics(&id)?;
    let full = m.page_ink_bounds().unwrap();
    let vis = m.visible_bounds().unwrap();
    assert!(
        vis.top() > full.top() + full.height() * 0.25
            && vis.top() < full.top() + full.height() * 0.75,
        "expected curved valley cut across H (full={full:?}, vis={vis:?})"
    );
    assert_eq!(out.drawn_element(&id)?.ink_bounds(), Some(vis));
    Ok(())
}

#[test]
fn curved_cubic_mask_slices_pathtext_glyphs_rule_and_decoration() -> Result<()> {
    use lichtung_plot::{coordinates::DataClip, text::PathAlign, Text, TextRun, TextRunStyle};

    let tf = Transform2D::figure_px();
    let words = Text::runs(vec![
        TextRun::from("Og").style(TextRunStyle::default().font_size(28.)?.underline(true)),
        TextRun::Math(r"\frac{p}{q}".into()).style(TextRunStyle::default().font_size(28.)?),
        TextRun::from("H").style(TextRunStyle::default().font_size(28.)?),
    ]);
    // Quadratic guide apex at t = 0.5 is (120, 75); glyphs/fraction rise above y = 75.
    let road = Path2D::new()
        .move_to(20., 110.)?
        .quad_to(120., 40., 220., 110.)?;
    // Cubic mask bbox starts at y = 20, while its wave dips to y ~ 68 across the apex.
    let wave = Path2D::new()
        .move_to(15., 20.)?
        .cubic_to(85., 92., 155., 68., 225., 45.)?
        .line_to(225., 140.)?
        .line_to(15., 140.)?
        .close();
    let item = Element::from(
        Element::pathtext(road, words)
            .align(PathAlign::Center)
            .transform(tf.clone()),
    )
    .clip(DataClip::path(wave)?.transform(tf)?);

    let plot = Plot::drawing().size(240, 150).add_named(item, "curved")?;
    let out = plot.render()?;
    let id = plot.element_ref("curved")?;
    let m = out.text_metrics(&id)?;
    let full = m.page_ink_bounds().unwrap();
    let vis = m.visible_bounds().unwrap();
    assert!(
        vis.top() > full.top() + 3.0 && vis.top() > 55.0,
        "cubic wave must slice upper glyphs/fraction below mask bbox y=20 (full={full:?}, vis={vis:?})"
    );
    assert_eq!(out.drawn_element(&id)?.ink_bounds(), Some(vis));
    Ok(())
}
