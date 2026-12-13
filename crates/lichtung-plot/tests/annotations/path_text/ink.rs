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

fn portable_theme() -> Result<(lichtung_plot::Theme, lichtung_plot::text::FontStack)> {
    use lichtung_plot::text::{font_families, FontFamily, FontStack, GenericFontFamily};
    let mut families: Vec<FontFamily> = ["Noto Sans", "DejaVu Sans", "Liberation Sans", "Arial"]
        .into_iter()
        .map(FontFamily::named)
        .collect::<Result<_>>()?;
    families.push(FontFamily::generic(GenericFontFamily::SansSerif));
    for selection in font_families()? {
        if let Ok(family) = FontFamily::parse_selection(&selection) {
            families.push(family);
        }
    }
    let stack = FontStack::new(families)?;
    let theme = lichtung_plot::Theme::publication()
        .customize()
        .font_stack(stack.clone())?
        .build()?;
    Ok((theme, stack))
}

#[test]
fn curved_mask_slices_plain_text_metrics_and_extracted_ink() -> Result<()> {
    use lichtung_plot::{
        coordinates::DataClip, layout::Anchor, style::FillRule, text::TextWeight, theme::TextTheme,
        Color, Text, TextRun, TextRunStyle,
    };

    let tf = Transform2D::figure_px();
    let (theme, stack) = portable_theme()?;
    let style = TextTheme::new(stack, Color::rgb(24, 32, 64), 40., TextWeight::Normal, 1.2)?;
    let label = Text::runs(vec![
        TextRun::from("H").style(TextRunStyle::default().underline(true))
    ])
    .style(style.clone());
    let local = label.measure_with(&style, None)?.ink_bounds().unwrap();
    let (w, h) = (local.width(), local.height());

    // Quadratic valley mask: bbox top `100 - h` sits above H, while the parabola
    // vertex dips to `y = 100` (H's vertical center).
    let valley = Path2D::new()
        .move_to(100. - 2. * w, 100. - h)?
        .quad_to(100., 100. + h, 100. + 2. * w, 100. - h)?
        .line_to(100. + 2. * w, 100. + h)?
        .line_to(100. - 2. * w, 100. + h)?
        .close();
    let place = |text: Text, pos: (f64, f64), mask: Path2D| -> Result<Element> {
        Ok(Element::text(text)
            .at(pos, tf.clone())?
            .anchor(Anchor::Center)
            .clip(DataClip::path(mask)?.transform(tf.clone())?))
    };
    let sliced = place(label.clone(), (100., 100.), valley)?;
    let hole_mask = Path2D::circle(280., 100., (w + h) * 2.)?
        .extend_path(&Path2D::circle(280., 100., (w + h) * 0.9)?)
        .fill_rule(FillRule::EvenOdd);
    let holed = place(label, (280., 100.), hole_mask)?;
    let clear = place(
        Text::new("H").style(style.clone().color(Color::rgba(0, 0, 0, 0.)?)?),
        (100., 100.),
        Path2D::circle(100., 100., h)?,
    )?;
    // Isolated blended group containing curved-mask text renders cleanly before fonts freeze.
    let grouped = Element::group([
        place(
            Text::new("H").style(style),
            (180., 100.),
            Path2D::circle(180., 100., h)?,
        )?,
        Element::rect(170., 95., 20., 20.)?.transform(tf),
    ])
    .opacity(0.5)?;

    let plot = Plot::drawing()
        .theme(theme)
        .size(380, 200)
        .add_named(sliced, "sliced")?
        .add_named(holed, "holed")?
        .add_named(clear, "clear")?
        .add_named(grouped, "grouped")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();

    let sliced_ref = plot.element_ref("sliced")?;
    let m = out.text_metrics(&sliced_ref)?;
    let full = m.page_ink_bounds().unwrap();
    let vis = m.visible_bounds().unwrap();
    assert!(
        vis.top() > full.top() + full.height() * 0.25
            && vis.top() < full.top() + full.height() * 0.75,
        "expected curved valley cut across H (full={full:?}, vis={vis:?})"
    );
    assert_eq!(out.drawn_element(&sliced_ref)?.ink_bounds(), Some(vis));
    let above_cut = full.top() + (vis.top() - full.top()) * 0.5;
    assert!((0..8).all(|k| {
        let x = full.left() + full.width() * (f64::from(k) + 0.5) / 8.;
        frame.hit_test((x, above_cut)).unwrap().is_empty()
    }));
    assert!((0..24).any(|k| {
        let x = vis.left() + vis.width() * (f64::from(k) + 0.5) / 24.;
        !frame
            .hit_test((x, vis.top() + vis.height() * 0.25))
            .unwrap()
            .is_empty()
    }));

    for name in ["holed", "clear"] {
        let r = plot.element_ref(name)?;
        assert!(out.text_metrics(&r)?.visible_bounds().is_none(), "{name}");
        assert!(out.drawn_element(&r)?.is_empty(), "{name}");
    }
    assert!(out
        .drawn_element(&plot.element_ref("grouped")?)?
        .ink_bounds()
        .is_some());
    Ok(())
}

#[test]
fn curved_cubic_mask_slices_pathtext_glyphs_rule_and_decoration() -> Result<()> {
    use lichtung_plot::{coordinates::DataClip, text::PathAlign, Text, TextRun, TextRunStyle};

    let tf = Transform2D::figure_px();
    let (theme, _) = portable_theme()?;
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
    let rect_clip = DataClip::path(Path2D::rect(35., 0., 170., 135.)?)?.transform(tf.clone())?;
    let item = Element::group([Element::from(
        Element::pathtext(road, words)
            .align(PathAlign::Center)
            .transform(tf.clone()),
    )
    .clip(DataClip::path(wave)?.transform(tf)?)])
    .clip(rect_clip);

    let plot = Plot::drawing()
        .theme(theme)
        .size(240, 150)
        .add_named(item, "curved")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let id = plot.element_ref("curved")?;
    let metrics = out.text_metrics(&id)?;

    let full = metrics.page_ink_bounds().expect("full pathtext ink");
    let vis = metrics.visible_bounds().expect("clipped pathtext ink");
    assert!(
        vis.top() > full.top() + 3.0 && vis.top() > 55.0,
        "cubic wave must slice upper glyphs/fraction below mask bbox y=20 (full={full:?}, vis={vis:?})"
    );
    assert!(vis.left() >= 35.0 - 1e-6 && vis.left() + vis.width() <= 205.0 + 1e-6);
    assert_eq!(out.drawn_element(&id)?.ink_bounds(), Some(vis));
    assert!(frame.hit_test((120., full.top() + 2.0))?.is_empty());
    assert!(
        (0..24).any(|j| {
            let y = vis.top() + vis.height() * (f64::from(j) + 0.5) / 24.;
            (0..32).any(|i| {
                let x = vis.left() + vis.width() * (f64::from(i) + 0.5) / 32.;
                !frame.hit_test((x, y)).unwrap().is_empty()
            })
        }),
        "expected pickable clipped pathtext ink inside visible bounds"
    );
    Ok(())
}
