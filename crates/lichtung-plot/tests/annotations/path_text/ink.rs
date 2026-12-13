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
fn curved_cubic_mask_slices_pathtext_glyphs_fraction_and_underline() -> Result<()> {
    use lichtung_plot::{
        coordinates::DataClip,
        text::{FontFamily, FontStack, PathAlign, TextWeight},
        theme::TextTheme,
        Color, Text, TextRun, TextRunStyle,
    };

    let style = TextTheme::new(
        FontStack::new([FontFamily::named("DejaVu Sans")?])?,
        Color::rgb(29, 40, 115),
        32.,
        TextWeight::Normal,
        1.2,
    )?;
    let words = Text::runs(vec![
        TextRun::from("Ogj").style(TextRunStyle::default().underline(true)),
        TextRun::Math(r"\frac{p}{q}".into()),
        TextRun::from("ffice"),
    ])
    .style(style);
    let road = Path2D::new()
        .move_to(22., 100.)?
        .quad_to(103., 22., 218., 114.)?;
    let mask = Path2D::new()
        .move_to(25., 36.)?
        .cubic_to(105., 70., 157., 18., 199., 66.)?
        .line_to(199., 115.)?
        .line_to(25., 115.)?
        .close();
    let item = Element::from(
        Element::pathtext(road, words)
            .align(PathAlign::Center)
            .transform(Transform2D::figure_px()),
    )
    .clip(DataClip::path(mask)?.transform(Transform2D::figure_px())?);

    let plot = Plot::drawing().size(240, 150).add_named(item, "curved")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let id = plot.element_ref("curved")?;
    let metrics = out.text_metrics(&id)?;

    let full = metrics.page_ink_bounds().expect("full page ink");
    let vis = metrics.visible_bounds().expect("clipped visible ink");
    // The cubic mask's bounding box starts at y = 36, but its wave cuts
    // across the upper glyphs/fraction down to ~44.625 px.
    assert!(
        vis.top() > full.top() + 8.0 && vis.top() > 44.0 && vis.top() < 46.0,
        "expected curved cut near top ~44.625 (full={full:?}, vis={vis:?})"
    );
    assert!(
        vis.left() >= 48.0 && vis.left() + vis.width() <= 193.0,
        "unexpected horizontal bounds: {vis:?}"
    );
    assert_eq!(out.drawn_element(&id)?.ink_bounds(), Some(vis));
    // Above the carved cubic wave there is no pickable ink; inside the clipped
    // glyphs there is positive hit support.
    assert!(frame.hit_test((120.375, 40.625))?.is_empty());
    assert!(
        (45..88).any(|y| (52..188).any(|x| !frame
            .hit_test((f64::from(x) + 0.375, f64::from(y) + 0.625))
            .unwrap()
            .is_empty())),
        "expected pickable clipped text ink inside visible bounds"
    );
    Ok(())
}

fn append_cubic_circle(p: Path2D, cx: f64, cy: f64, r: f64) -> Result<Path2D> {
    let k = 0.552_284_749_830_793_6 * r;
    p.move_to(cx + r, cy)?
        .cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r)?
        .cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy)?
        .cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r)?
        .cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy)
        .map(Path2D::close)
}

#[test]
fn curved_holed_evenodd_mask_and_rect_clip_distinguish_fill_rules_and_slice_text() -> Result<()> {
    use lichtung_plot::{
        coordinates::DataClip,
        layout::Anchor,
        style::FillRule,
        text::{FontFamily, FontStack, TextWeight},
        theme::TextTheme,
        Color, Text, TextRun, TextRunStyle,
    };

    let style = TextTheme::new(
        FontStack::new([FontFamily::named("DejaVu Sans")?])?,
        Color::rgb(0, 0, 0),
        36.,
        TextWeight::Normal,
        1.2,
    )?;
    let label = Text::runs(vec![
        TextRun::from("H").style(TextRunStyle::default().underline(true))
    ])
    .style(style);

    let make_base = || -> Result<Element> {
        Ok(Element::text(label.clone())
            .at((100., 100.), Transform2D::figure_px())?
            .anchor(Anchor::Center))
    };
    let render_vis = |item: Element, size: (u32, u32), name: &str| -> Result<_> {
        let plot = Plot::drawing().size(size.0, size.1).add_named(item, name)?;
        let metrics = plot.render()?.text_metrics(plot.element_ref(name)?)?;
        Ok((metrics.page_ink_bounds(), metrics.visible_bounds()))
    };

    let (full, _) = render_vis(make_base()?, (200, 200), "t")?;
    let full = full.expect("unclipped H ink");
    let cx = full.left() + full.width() * 0.5;
    let cy = full.top() + full.height() * 0.5;

    // Same-winding concentric cubic circles: inner hole swallows text under
    // EvenOdd, but fills solidly under NonZero.
    let ring = append_cubic_circle(
        append_cubic_circle(Path2D::new(), cx, cy, 80.)?,
        cx,
        cy,
        40.,
    )?;
    let eo_clip = DataClip::path(ring.clone().fill_rule(FillRule::EvenOdd))?
        .transform(Transform2D::figure_px())?;
    let (_, eo_vis) = render_vis(make_base()?.clip(eo_clip), (200, 200), "eo")?;
    assert!(eo_vis.is_none(), "EvenOdd hole must exclude inner text");

    let nz_clip =
        DataClip::path(ring.fill_rule(FillRule::NonZero))?.transform(Transform2D::figure_px())?;
    let (_, nz_vis) = render_vis(make_base()?.clip(nz_clip), (200, 200), "nz")?;
    assert_eq!(nz_vis, Some(full));

    // EvenOdd curved hole slicing across the upper half of "H".
    let top_hole = append_cubic_circle(
        append_cubic_circle(Path2D::new(), cx, cy, 80.)?,
        cx,
        full.top(),
        full.height() * 0.45,
    )?;
    let eo_cut = DataClip::path(top_hole.fill_rule(FillRule::EvenOdd))?
        .transform(Transform2D::figure_px())?;
    let (_, eo_cut_vis) = render_vis(make_base()?.clip(eo_cut), (200, 200), "eo_cut")?;
    let eo_cut_vis = eo_cut_vis.expect("EvenOdd curved hole leaves lower glyph + underline");
    assert!(
        eo_cut_vis.top() > full.top() + 5.0,
        "EvenOdd curved hole must slice upper ink (full={full:?}, vis={eo_cut_vis:?})"
    );

    // Curved circle slicing upper-right + ancestor rect clip on left + tight
    // viewport cutting lower stems and underline simultaneously.
    let slicer = Path2D::circle(
        full.left() - 6.0,
        full.top() + full.height() + 6.0,
        full.width() + full.height() * 0.35,
    )?;
    let left_cut = full.left() + full.width() * 0.35;
    let rect_clip = DataClip::path(Path2D::rect(left_cut, 0.0, 200.0 - left_cut, 200.0)?)?
        .transform(Transform2D::figure_px())?;
    let cut_item = Element::group([
        make_base()?.clip(DataClip::path(slicer)?.transform(Transform2D::figure_px())?)
    ])
    .clip(rect_clip);
    let cut_plot = Plot::drawing().size(200, 102).add_named(cut_item, "cut")?;
    let cut_frame = cut_plot.render_for_picking()?;
    let cut_vis = cut_frame
        .output()
        .text_metrics(cut_plot.element_ref("cut")?)?
        .visible_bounds()
        .expect("partially sliced glyph");
    assert!(cut_vis.left() >= left_cut - 1e-6 && cut_vis.top() > full.top() + 4.0);
    assert!(cut_vis.top() + cut_vis.height() <= 102.0 + 1e-9);
    assert!(cut_frame
        .hit_test((full.left() + full.width() * 0.85, full.top() + 2.0))?
        .is_empty());
    Ok(())
}
