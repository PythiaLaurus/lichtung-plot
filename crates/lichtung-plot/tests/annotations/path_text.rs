//! A path label consumes an already selected advance on a single CSS contour.
use lichtung_plot::{
    composition::ImageAsset,
    coordinates::{Affine2D, Transform2D},
    elements::{ElementQuery, ElementRole, Path2D},
    layout::Rect,
    output::{Format, PngSizing},
    text::{PathAlign, PathStation},
    Element, FormulaBox, Plot, Result, Text, TextRun,
};

#[test]
fn pathtext_reverses_the_offset_part_without_reversing_the_box() -> Result<()> {
    let asset = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="8"><rect width="10" height="8" fill="red"/></svg>"#)?;
    // Asymmetric ink and 30 px advance distinguish the two reading directions.
    let object = FormulaBox::with_metrics(asset, 30., 8., 0., Rect::new(0., -8., 10., 8.)?)?;
    let label = Text::runs(vec![TextRun::formula(object).alt_text("marker")]);
    let guide = Path2D::new()
        .move_to(0., 80.)?
        .line_to(24., 80.)?
        .move_to(124., 80.)?
        .line_to(164., 80.)?;
    let item = Element::pathtext(guide, label)
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .reverse(true)
        .normal_offset(6.)?;
    let drawing = Plot::drawing().size(320, 180);
    let err = drawing
        .clone()
        .add(item.clone())?
        .render()
        .unwrap_err()
        .to_string();
    assert!(err.contains("part 0") && err.contains("24"), "{err}");
    let drawing = drawing.add_named(item.part(1).upright(true), "mark")?;
    let layer = drawing.element_ref("mark")?;
    let leaf = drawing.element_ref(ElementQuery::children(&layer).role(ElementRole::PathText))?;
    let frame = drawing.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&leaf)?;
    let path = metrics.path().unwrap();
    assert!(path.is_flipped());
    assert_eq!(path.interval(), (5., 35.));
    assert_eq!(path.page_samples(), [(159., 86.), (144., 86.), (129., 86.)]);
    assert_eq!(
        metrics.lines()[0].page_baseline(),
        Some([(129., 86.), (159., 86.)])
    );
    assert!(frame
        .hit_test((134., 82.))?
        .iter()
        .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&leaf)));
    assert!(frame.hit_test((154., 82.))?.is_empty());
    let png = out.encode(Format::png().sizing(PngSizing::Width(640)))?;
    assert_eq!(&png[16..20], &640u32.to_be_bytes());
    assert_eq!(out.text_metrics(&layer)?, metrics);
    Ok(())
}

#[test]
fn pathtext_inverts_projected_distance_and_preserves_a_fraction() -> Result<()> {
    // x = 80t³ after projection; t = 1/4 would give only 1.25.
    let carrier = Path2D::new()
        .move_to(0., 80.)?
        .cubic_to(0., 80., 0., 80., 40., 80.)?;
    let item = Element::pathtext(carrier, Text::math(r"\frac{a}{b}").alt_text("ratio"))
        .transform(Transform2D::figure_px().after(Affine2D::scale(2., 1.)?))
        .align(PathAlign::Center)
        .at(20.)?;
    let drawing = Plot::drawing().size(320, 180).add(item)?;
    let root = drawing.element_ref(ElementQuery::root())?;
    let out = drawing.render()?;
    let metrics = out.text_metrics(&root)?;
    let [(x, _), (end, _)] = metrics.lines()[0].page_baseline().unwrap();
    assert!((x.midpoint(end) - 20.).abs() < 0.001);
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let group = doc
        .descendants()
        .find(|n| n.attribute("aria-label") == Some("ratio"))
        .unwrap();
    assert_eq!(
        group
            .descendants()
            .filter(|n| n.has_tag_name("rect"))
            .count(),
        1
    );
    Ok(())
}

#[test]
fn pathtext_stations_follow_the_offset_circle_across_its_seam() -> Result<()> {
    let item = Element::pathtext(Path2D::circle(120., 90., 45.)?, "a\u{301}")
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .normal_offset(5.)?
        .at(PathStation::Px(1.))?;
    let plot = Plot::drawing().size(320, 180).add(item)?;
    let owner = plot.element_ref(ElementQuery::root())?;
    let out = plot.render()?;
    let metrics = out.text_metrics(&owner)?;
    let path = metrics.path().unwrap();
    assert!(path.is_closed() && path.interval().0 < 0.);
    assert!((path.length() - std::f64::consts::TAU * 50.).abs() < 1e-8);
    // Positive sweep travels down from the rightmost point. One CSS
    // pixel on Q subtends 1/50 radian, not 1/45 on the original P.
    let (sin, cos) = (1_f64 / 50.).sin_cos();
    let (tx, ty) = path.tangent();
    assert!((tx + sin).abs() < 1e-9 && (ty - cos).abs() < 1e-9);
    let [(x, y), (u, v)] = metrics.lines()[0].page_baseline().unwrap();
    assert!((x.midpoint(u) - (120. + 50. * cos)).abs() < 0.001);
    assert!((y.midpoint(v) - (90. + 50. * sin)).abs() < 0.001);
    Ok(())
}

#[test]
fn pathtext_distinguishes_a_stationary_tangent_from_a_reversal() -> Result<()> {
    let label = |path| {
        Element::pathtext(path, "x")
            .transform(Transform2D::figure_px())
            .align(PathAlign::Center)
    };
    let drawing = Plot::drawing().size(320, 240);
    // The speed 180(1 - 3t)² vanishes at t = 1/3 without changing direction.
    let stop = Path2D::new()
        .move_to(70., 100.)?
        .cubic_to(130., 100., 10., 100., 250., 100.)?;
    let rotation = Affine2D::matrix(0.6, 0.8, -0.8, 0.6, 150., -60.)?;
    let item = label(stop)
        .transform(Transform2D::figure_px().after(rotation))
        .normal_offset(4.)?
        .at(20.)?;
    let plot = drawing.clone().add(item)?;
    let metrics = plot
        .render()?
        .text_metrics(plot.element_ref(ElementQuery::root())?)?;
    let (x, y) = metrics.path().unwrap().page_samples()[1];
    assert!((x - 127.2).abs() < 1e-7 && (y - 69.6).abs() < 1e-7);

    // A simple zero reverses travel. It still contributes both traversals.
    let turn = label(
        Path2D::new()
            .move_to(120., 100.)?
            .quad_to(30., 100., 210., 100.)?,
    );
    assert!(drawing
        .clone()
        .add(turn.clone().at(30.)?)?
        .render()
        .is_err());
    let plot = drawing.add(turn.at(70.)?)?;
    let metrics = plot
        .render()?
        .text_metrics(plot.element_ref(ElementQuery::root())?)?;
    let (x, _) = metrics.path().unwrap().page_samples()[1];
    assert!((x - 130.).abs() < 1e-7);
    Ok(())
}
