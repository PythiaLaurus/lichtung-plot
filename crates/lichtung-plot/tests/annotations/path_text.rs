//! A path label consumes an already selected advance on a single CSS contour.
mod ink;
mod line;
mod reciprocal;
mod reference;
mod secondary;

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

#[test]
fn bent_mixed_line_freezes_one_owner_and_independent_pen_frames() -> Result<()> {
    use lichtung_plot::TextRunStyle;
    let asset = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="6"><rect width="8" height="6" fill="red"/></svg>"#)?;
    let marker = TextRun::formula(FormulaBox::with_metrics(
        asset,
        26.,
        8.,
        0.,
        Rect::new(1., -8., 8., 6.)?,
    )?)
    .style(TextRunStyle::default().offset(2., 3.)?);
    let text = Text::runs(vec![
        marker.clone(),
        "AV x\u{301}".into(),
        TextRun::Math(r"\frac{a}{b}".into()),
        TextRun::scripts("N").subscript("2").superscript("+"),
        marker,
    ])
    .alt_text("one bent line");
    let item = Element::pathtext(Path2D::circle(160., 120., 65.)?, text)
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .normal_offset(5.)?
        .upright(true)
        .at(24.)?;
    let plot = Plot::drawing().size(320, 240).add(item)?;
    let layer = plot.element_ref(ElementQuery::root())?;
    let owner = plot.element_ref(ElementQuery::children(&layer).role(ElementRole::PathText))?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&owner)?;
    let path = metrics.path().unwrap();
    let units = path.units();
    assert!(path.is_flipped() && path.interval().0 < 0.);
    assert_eq!(units.len(), 8);
    assert!(metrics.lines()[0].page_baseline().is_none());
    assert_eq!(metrics.visible_bounds(), metrics.page_ink_bounds());
    let mut cursor = path.interval().1;
    for unit in units {
        let (lo, hi) = unit.interval();
        assert!((hi - cursor).abs() < 1e-8 && unit.advance() > 0.);
        let (sin, cos) = (lo.midpoint(hi) / 70.).sin_cos();
        let [(x, y), (u, v)] = unit.page_baseline();
        assert!((x.midpoint(u) - (160. + 70. * cos)).abs() < 1e-8);
        assert!((y.midpoint(v) - (120. + 70. * sin)).abs() < 1e-8);
        let (tx, ty) = unit.tangent();
        assert!((tx - sin).abs() < 1e-8 && (ty + cos).abs() < 1e-8);
        cursor = lo;
    }
    assert!((cursor - path.interval().0).abs() < 1e-8);
    assert!((path.interval().1 - cursor - metrics.lines()[0].advance()).abs() < 1e-8);

    let png = out.encode(Format::png().sizing(PngSizing::Width(640)))?;
    let pix = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
    for unit in [units[0], units[7]] {
        let (tx, ty) = unit.tangent();
        let (x, y) = unit.page_baseline()[0];
        // The image's ink center is 7 px along the pen and 8 px above it.
        let p = (x + 7. * tx + 8. * ty, y + 7. * ty - 8. * tx);
        assert!(frame
            .hit_test(p)?
            .iter()
            .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&owner)));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "inside the test canvas"
        )]
        let pixel = pix.pixel((2. * p.0) as u32, (2. * p.1) as u32).unwrap();
        assert_eq!((pixel.red(), pixel.green(), pixel.blue()), (255, 0, 0));
    }

    let piece = out.drawn_element(&owner)?;
    let replay = Plot::drawing().size(320, 240).add(piece)?.render()?;
    verify_mixed_replay(&replay, |p| {
        Ok(frame
            .hit_test(p)?
            .iter()
            .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&owner)))
    })?;
    assert_eq!(out.text_metrics(&owner)?, metrics);
    Ok(())
}

fn svg_transform(token: roxmltree::Node<'_, '_>) -> kurbo::Affine {
    let transform = token.attribute("transform").unwrap();
    kurbo::Affine::new(
        transform
            .strip_prefix("matrix(")
            .unwrap()
            .trim_end_matches(')')
            .split_ascii_whitespace()
            .map(|s| s.parse().unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .unwrap(),
    )
}

fn verify_mixed_replay(
    replay: &lichtung_plot::Output,
    hit: impl Fn((f64, f64)) -> Result<bool>,
) -> Result<()> {
    for preserve in [true, false] {
        let svg = replay.encode(Format::svg().preserve_text(preserve))?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        let mut groups = doc
            .descendants()
            .filter(|n| n.attribute("aria-label") == Some("one bent line"));
        let group = groups.next().unwrap();
        assert!(groups.next().is_none());
        assert_eq!(
            group
                .descendants()
                .filter(|n| n.has_tag_name("image"))
                .count(),
            2
        );
        let rules: Vec<_> = group
            .descendants()
            .filter(|n| n.has_tag_name("rect"))
            .collect();
        assert_eq!(rules.len(), 1);
        let rule = rules[0];
        let coord = |key| rule.attribute(key).unwrap().parse::<f64>().unwrap();
        let center = svg_transform(rule)
            * kurbo::Point::new(
                coord("x") + coord("width") / 2.,
                coord("y") + coord("height") / 2.,
            );
        assert!(hit((center.x, center.y))?);
        if preserve {
            let tokens: Vec<_> = group
                .descendants()
                .filter(|n| n.has_tag_name("text"))
                .collect();
            assert_eq!(
                tokens
                    .iter()
                    .filter_map(roxmltree::Node::text)
                    .collect::<String>(),
                "AV x\u{301}abN2+"
            );
            assert_eq!(
                tokens[4].attribute("transform"),
                rules[0].attribute("transform")
            );
            assert_eq!(
                tokens[5].attribute("transform"),
                rules[0].attribute("transform")
            );
            assert_eq!(
                tokens[6].attribute("transform"),
                tokens[8].attribute("transform")
            );
        } else {
            assert!(group.descendants().any(|n| n.has_tag_name("path")));
        }
    }
    Ok(())
}

#[test]
fn straight_path_matches_the_same_ordinary_shaped_line() -> Result<()> {
    use lichtung_plot::{
        text::{TextAnchor, TextLayout},
        TextRunStyle,
    };
    let text = Text::runs(vec![
        " AV ".into(),
        TextRun::from("office").style(
            TextRunStyle::default()
                .font_size(18.25)?
                .offset(1., 3.)?
                .underline(true),
        ),
        " x\u{301} ".into(),
    ]);
    let drawing = Plot::drawing().size(320, 180);
    let line = text
        .clone()
        .layout(TextLayout::default().anchor(TextAnchor::first_baseline(0.)?));
    let plot = drawing.clone().add(
        Element::text(line)
            .transform(Transform2D::figure_px())
            .offset(30., 90.)?,
    )?;
    let ordinary = plot.render()?;
    let expected = ordinary.text_metrics(plot.element_ref(ElementQuery::root())?)?;
    let (x, y) = expected.lines()[0].page_baseline().unwrap()[0];
    // A nonuniform parameterization must retain one exact pen transform.
    let path = Element::pathtext(
        Path2D::new().move_to(x, y)?.cubic_to(x, y, x, y, 290., y)?,
        text.clone(),
    )
    .transform(Transform2D::figure_px());
    let plot = drawing.clone().add(path)?;
    let on_path = plot.render()?;
    let m = on_path.text_metrics(plot.element_ref(ElementQuery::root())?)?;
    assert_eq!(m.lines(), expected.lines());
    assert_eq!(m.page_ink_bounds(), expected.page_ink_bounds());
    assert_eq!(
        on_path.encode(Format::png())?,
        ordinary.encode(Format::png())?
    );
    let mixed = Text::runs(vec![
        TextRun::span(text.parts().to_vec()),
        TextRun::Math(r"\frac{a}{b}".into()),
    ]);
    let curved = Element::pathtext(Path2D::circle(160., 90., 60.)?, mixed)
        .transform(Transform2D::figure_px());
    let out = drawing.add(curved)?.render()?;
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let rules: Vec<_> = doc
        .descendants()
        .filter(|n| {
            n.has_tag_name("path") && n.ancestors().any(|a| a.attribute("role") == Some("img"))
        })
        .collect();
    assert_eq!(rules.len(), 1);
    assert!(rules[0].attribute("d").unwrap().contains('C'));
    let group = rules[0]
        .ancestors()
        .find(|a| a.attribute("role") == Some("img"))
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
fn bent_ligatures_and_bidi_keep_logical_tokens_and_visual_positions() -> Result<()> {
    use lichtung_plot::{
        text::{font_families, FontFamily, FontStack},
        Color, TextRunStyle,
    };
    // This face supplies the three-letter ligature, Hebrew and Arabic joining.
    if !font_families()?.iter().any(|name| name == "DejaVu Sans") {
        return Ok(());
    }
    let style =
        TextRunStyle::default().family(FontStack::new([FontFamily::named("DejaVu Sans")?])?);
    let plot = |runs| -> Result<_> {
        let text = Text::runs(vec![TextRun::span(runs).style(style.clone())]);
        Plot::drawing().size(320, 240).add(
            Element::pathtext(Path2D::circle(160., 120., 70.)?, text)
                .transform(Transform2D::figure_px())
                .reverse(true)
                .at(30.)?,
        )
    };
    let plot1 = plot(vec!["ffi אב".into()])?;
    let out = plot1.render()?;
    let metrics = out.text_metrics(plot1.element_ref(ElementQuery::root())?)?;
    let units = metrics.path().unwrap().units();
    assert_eq!(units.len(), 4);
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let tokens: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .collect();
    assert_eq!(
        tokens
            .iter()
            .filter_map(roxmltree::Node::text)
            .collect::<Vec<_>>(),
        ["ffi", " ", "א", "ב"]
    );
    for (token, i) in tokens.iter().zip([0, 1, 3, 2]) {
        let matrix = svg_transform(*token);
        let coord = |name| token.attribute(name).unwrap().parse::<f64>().unwrap();
        let p = matrix * kurbo::Point::new(coord("x"), coord("y"));
        assert!(p.distance(units[i].page_baseline()[0].into()) < 0.002);
    }
    let joined = plot(vec![
        "x ب".into(),
        TextRun::from("ب").style(TextRunStyle::default().color(Color::rgb(0, 0, 255))),
        "ب".into(),
    ])?;
    let out = joined.render()?;
    let metrics = out.text_metrics(joined.element_ref(ElementQuery::root())?)?;
    assert_eq!(metrics.path().unwrap().units().len(), 3);
    assert!(out.encode(Format::svg().preserve_text(true)).is_err());
    out.encode(Format::svg())?;
    out.encode(Format::png())?;
    Ok(())
}

#[test]
fn decorated_spaces_follow_the_reading_normal_across_the_seam() -> Result<()> {
    use lichtung_plot::{Color, TextRunStyle};
    let style = TextRunStyle::default()
        .font_size(32.)?
        .offset(3., 2.)?
        .underline(true)
        .strikethrough(true);
    let text = Text::runs(vec![
        TextRun::from("    ").style(style.clone().color(Color::rgba(255, 0, 0, 0.5)?)),
        TextRun::from("    ").style(style.color(Color::rgb(0, 0, 255))),
    ])
    .alt_text("bands");
    for (reverse, upright) in [(false, false), (false, true), (true, false), (true, true)] {
        let plot = Plot::drawing().size(320, 240).add(
            Element::pathtext(Path2D::circle(155., 120., 50.)?, text.clone())
                .transform(Transform2D::figure_px())
                .normal_offset(5.)?
                .align(PathAlign::Center)
                .at(2.)?
                .reverse(reverse)
                .upright(upright),
        )?;
        let layer = plot.element_ref(ElementQuery::root())?;
        let leaf = plot.element_ref(ElementQuery::children(&layer).role(ElementRole::PathText))?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let metrics = out.text_metrics(&leaf)?;
        let path = metrics.path().unwrap();
        assert_eq!(path.is_flipped(), upright);
        let travel = if reverse { -1. } else { 1. };
        let sign = if upright { -travel } else { travel };
        let radius = 50. + travel * 5.;
        let point = |x: f64, y: f64| {
            let angle = (2. * travel + sign * (x + 3.)) / radius;
            let r = radius + sign * y;
            (155. + r * angle.cos(), 120. + r * angle.sin())
        };
        let picks = |p| -> Result<bool> {
            Ok(frame
                .hit_test(p)?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)))
        };
        // 32px em gives thickness 2, centers -4 and +9.6, shifted up 2.
        for x in [-15., -3. - 2. * travel / sign, 15.] {
            assert!(picks(point(x, -2.))? && picks(point(x, 11.6))?);
            assert!(!picks(point(x, -0.8))? && !picks(point(x, 10.4))?);
        }
        let half = metrics.lines()[0].advance() / 2.;
        assert!(!picks(point(-half - 0.5, -2.))? && !picks(point(half + 0.5, -2.))?);
        assert!(picks(point(half - 0.5, -2.))?);
        let right = 155. + radius + if sign > 0. { 12.6 } else { 3. };
        let bounds = metrics.page_ink_bounds().unwrap();
        assert!((bounds.left() + bounds.width() - right).abs() < 0.001);
        let frozen = out.drawn_element(&leaf)?;
        assert!((frozen.width() - bounds.width()).abs() < 0.003);
        let replay = Plot::drawing().size(320, 240).add(frozen)?.render()?;
        check_band_devices(&replay, point)?;
    }
    Ok(())
}

fn check_band_devices(
    replay: &lichtung_plot::Output,
    point: impl Fn(f64, f64) -> (f64, f64),
) -> Result<()> {
    use kurbo::Shape;
    for preserve in [true, false] {
        let svg = replay.encode(Format::svg().preserve_text(preserve))?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        let group = doc
            .descendants()
            .find(|n| n.attribute("aria-label") == Some("bands"))
            .unwrap();
        let bands: Vec<_> = group
            .descendants()
            .filter(|n| n.has_tag_name("path"))
            .map(|n| kurbo::BezPath::from_svg(n.attribute("d").unwrap()).unwrap())
            .collect();
        assert_eq!(bands.len(), 4);
        for x in [-15., 15.] {
            for y in [-2., 11.6] {
                assert_eq!(
                    bands
                        .iter()
                        .filter(|b| b.contains(point(x, y).into()))
                        .count(),
                    1
                );
            }
        }
    }
    let png = replay.encode(Format::png().sizing(PngSizing::Width(1280)))?;
    let pix = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
    let pixel = |(x, y): (f64, f64)| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "inside the test canvas"
        )]
        pix.pixel((x * 4.) as u32, (y * 4.) as u32).unwrap()
    };
    let red = pixel(point(-15., -2.));
    assert!(
        red.red() == 255 && (126..=129).contains(&red.blue()),
        "{red:?}"
    );
    let blue = pixel(point(15., 11.6));
    assert_eq!((blue.red(), blue.blue()), (0, 255));
    Ok(())
}

#[test]
fn decoration_clips_its_actual_fill_and_rejects_singular_sides() -> Result<()> {
    use lichtung_plot::TextRunStyle;
    let label = |spaces: &str| -> Result<Text> {
        Ok(Text::runs(vec![TextRun::from(spaces).style(
            TextRunStyle::default().font_size(32.)?.underline(true),
        )]))
    };
    let drawing = Plot::drawing().size(320, 240);
    // The bounding box overlaps the page corner but the entire band is
    // outside it: sqrt(30² + 30²) < the inner radius of 45.
    let item = Element::pathtext(Path2D::circle(30., 30., 50.)?, label("      ")?)
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .at(PathStation::Fraction(0.625))?;
    let plot = drawing.clone().add(item)?;
    let out = plot.render()?;
    let root = plot.element_ref(ElementQuery::root())?;
    let metrics = out.text_metrics(&root)?;
    assert!(out.drawn_element(&root)?.is_empty());
    let ink = metrics.page_ink_bounds().unwrap();
    assert!(ink.left() + ink.width() > 0. && ink.top() + ink.height() > 0.);
    assert!(metrics.visible_bounds().is_none());

    for (guide, reason) in [
        (Path2D::circle(80., 80., 4.5)?, "curvature"),
        (
            Path2D::new()
                .move_to(50., 80.)?
                .line_to(52., 80.)?
                .line_to(52., 130.)?,
            "smooth",
        ),
    ] {
        let item = Element::pathtext(guide, label(" ")?).transform(Transform2D::figure_px());
        let err = drawing.clone().add(item)?.render().unwrap_err().to_string();
        assert!(err.contains("decoration") && err.contains(reason), "{err}");
    }
    Ok(())
}

#[test]
fn bezier_decoration_uses_the_offset_station_not_the_edge_length() -> Result<()> {
    use lichtung_plot::TextRunStyle;
    let text = Text::runs(vec![TextRun::from("            ")
        .style(TextRunStyle::default().font_size(32.)?.underline(true))]);
    let guide = Path2D::new()
        .move_to(10., 150.)?
        .cubic_to(95., -55., 190., 250., 280., 40.)?;
    let plot = Plot::drawing().size(320, 240).add(
        Element::pathtext(guide, text)
            .transform(Transform2D::figure_px())
            .normal_offset(6.)?
            .align(PathAlign::Center)
            .reverse(true),
    )?;
    let frame = plot.render_for_picking()?;
    let m = frame
        .output()
        .text_metrics(plot.element_ref(ElementQuery::root())?)?;
    for unit in m.path().unwrap().units() {
        let [(x0, y0), (x1, y1)] = unit.page_baseline();
        let (tx, ty) = unit.tangent();
        // Probe both sides to within 0.005 px as curvature changes sign.
        for (dy, inside) in [
            (-5.005, false),
            (-4.995, true),
            (-3.005, true),
            (-2.995, false),
        ] {
            let p = (x0.midpoint(x1) + ty * dy, y0.midpoint(y1) - tx * dy);
            assert_eq!(!frame.hit_test(p)?.is_empty(), inside);
        }
    }
    Ok(())
}

// Primitive of sqrt((k/x)^2 + slope^2) for positive x and slope.
fn log_line_primitive(x: f64, k: f64, slope: f64) -> f64 {
    let r = k.hypot(slope * x);
    r + k * (slope * x / (r + k)).ln()
}

#[test]
fn log_source_line_inverts_the_displaced_arc_before_freezing() -> Result<()> {
    use lichtung_plot::{coordinates::AxisScale, TextRunStyle};

    // x=20..80, y=(x-20)/60. Integrate sqrt((k/x)^2 + 3^2)
    // analytically; the screen chord would put y at 1/2 instead of 1/3.
    let k = 320. / 4_f64.ln();
    let primitive = |x| log_line_primitive(x, k, 3.);
    let angle = |x: f64| (-3_f64).atan2(-k / x);
    let distance = |x| primitive(x) - primitive(20.) + 6. * (angle(x) - angle(20.));
    let tf = Transform2D::blend(Transform2D::data(), Transform2D::panel())?
        .before(Affine2D::translate(20., 0.)?)
        .after(Affine2D::translate(8., -4.)?);
    let spaces =
        Text::runs(vec![TextRun::from("        ")
            .style(TextRunStyle::default().font_size(32.)?.underline(true))]);
    let plot = Plot::drawing()
        .size(320, 180)
        .x_limits(20., 80.)
        .x_scale(AxisScale::Log10)
        .x_reversed(true)
        .add(
            Element::pathtext(Path2D::new().move_to(0., 0.)?.line_to(60., 1.)?, spaces)
                .transform(tf)
                .normal_offset(6.)?
                .at(distance(40.))?
                .align(PathAlign::Center),
        )?;
    let root = plot.element_ref(ElementQuery::root())?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&root)?;
    let path = metrics.path().unwrap();
    assert!((path.length() - distance(80.)).abs() < 1e-7);
    let (ty, tx) = angle(40.).sin_cos();
    let (x, y) = path.page_samples()[1];
    assert!((x - 168. - 6. * ty).hypot(y - 116. + 6. * tx) < 2e-7);
    assert!((path.tangent().0 - tx).hypot(path.tangent().1 - ty) < 1e-8);
    // Test the actual parallel edges away from the selected midpoint.
    for value in [36., 40., 45.] {
        let (sy, sx) = angle(value).sin_cos();
        for (d, inside) in [(0.995, false), (1.005, true), (2.995, true), (3.005, false)] {
            let p = (
                328. - k * (value / 20.).ln() + d * sy,
                176. - 3. * (value - 20.) - d * sx,
            );
            assert_eq!(!frame.hit_test(p)?.is_empty(), inside, "x={value}, d={d}");
        }
    }
    let replay = Plot::drawing()
        .size(320, 180)
        .add(out.drawn_element(&root)?)?
        .render()?;
    let png = Format::png().sizing(PngSizing::Width(640));
    assert_eq!(replay.encode(png.clone())?, out.encode(png)?);
    Ok(())
}

#[test]
fn log_bezier_bounds_the_source_including_unsampled_domain_excursions() -> Result<()> {
    use lichtung_plot::coordinates::{AxisInterval, AxisScale, ScaleFunction};
    let plot = Plot::drawing()
        .size(320, 180)
        .x_limits(5., 100.)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Log10);
    // Symmetry puts half the length at x=8.75, even though neither
    // interior control can itself be projected.
    let guide = Path2D::new()
        .move_to(80., 0.)?
        .cubic_to(-15., 0.25, -15., 0.75, 80., 1.)?;
    let item = Element::pathtext(guide, "x").align(PathAlign::Center);
    let drawing = plot.clone().add(item.clone())?;
    let metrics = drawing
        .render()?
        .text_metrics(drawing.element_ref(ElementQuery::root())?)?;
    let path = metrics.path().unwrap();
    let (x, y) = path.page_samples()[1];
    assert!((x - 320. * 1.75_f64.ln() / 20_f64.ln()).hypot(y - 90.) < 2e-7);
    assert!(path.tangent().0.abs() < 1e-7 && path.tangent().1 < 0.);
    // x=100(t-.37)^2-1e-6 goes negative strictly between typical probes.
    let dip =
        Path2D::new()
            .move_to(13.69 - 1e-6, 0.)?
            .quad_to(-23.31 - 1e-6, 0.5, 39.69 - 1e-6, 1.)?;
    let err = plot
        .clone()
        .add(Element::pathtext(dip, "x"))?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("command 1") && err.contains("t=") && err.contains("domain"),
        "{err}"
    );

    // This cubic enters and leaves the same strip twice. Both exterior
    // arms agree by symmetry and the middle run passes through x=8.75.
    let broken = plot.clone().x_breaks([AxisInterval::open(20., 30.)?])?;
    let measure = |part| path_metrics(&broken.clone().add(item.clone().part(part))?);
    assert!((measure(0)?.length() - measure(2)?.length()).abs() < 1e-7);
    let (x, y) = measure(1)?.page_samples()[1];
    let scale = 320. * 0.96 / (4_f64.ln() + (100_f64 / 30.).ln());
    assert!((x - scale * 1.75_f64.ln()).hypot(y - 90.) < 2e-7);
    assert!(measure(3).unwrap_err().to_string().contains("3 continuous"));
    let err = plot
        .x_scale(AxisScale::Function(ScaleFunction::new(Ok, Ok)))
        .add(item)?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("part 0") && err.contains("command") && err.contains("custom scale"),
        "{err}"
    );
    Ok(())
}

#[test]
fn nonuniform_arc_uses_ellipse_speed_and_normal() -> Result<()> {
    use lichtung_plot::TextRunStyle;
    use std::f64::consts::{FRAC_1_SQRT_2, TAU};
    // Incomplete and complete elliptic integrals for (90 cos t,45 sin t)
    // at pi/4 and 2pi, before the offset's signed turning correction.
    let station = 43.454_868_490_000_22 + 5. * 2_f64.atan();
    let text = Text::runs(vec![
        TextRun::from("      ").style(TextRunStyle::default().font_size(32.)?.underline(true))
    ]);
    let label = Element::pathtext(Path2D::circle(80., 90., 45.)?, text)
        .transform(Transform2D::figure_px().after(Affine2D::scale(2., 1.)?))
        .align(PathAlign::Center)
        .at(station)?
        .normal_offset(5.)?;
    let plot = Plot::drawing().size(320, 180).add(label.clone())?;
    let frame = plot.render_for_picking()?;
    let metrics = frame
        .output()
        .text_metrics(plot.element_ref(ElementQuery::root())?)?;
    let path = metrics.path().unwrap();
    assert!(path.is_closed() && (path.length() - 435.980_169_924_645_45 - 5. * TAU).abs() < 1e-7);
    let (tx, ty) = path.tangent();
    let q = 5_f64.sqrt().recip();
    assert!((tx + 2. * q).hypot(ty - q) < 1e-8);
    let (x, y) = path.page_samples()[1];
    let px = 160. + 90. * FRAC_1_SQRT_2;
    let py = 90. + 45. * FRAC_1_SQRT_2;
    assert!((x - px - 5. * q).hypot(y - py - 10. * q) < 2e-7);
    assert!(!frame.hit_test((px + q, py + 2. * q))?.is_empty());
    assert!(frame.hit_test((px + 3. * q, py + 6. * q))?.is_empty());
    // Minimum radius of curvature is b²/a=22.5, not the smaller semiaxis.
    let err = Plot::drawing()
        .size(320, 180)
        .add(label.normal_offset(-23.)?)?
        .render()
        .unwrap_err()
        .to_string();
    assert!(err.contains("offset") && err.contains("t="), "{err}");
    Ok(())
}

#[test]
fn log_projection_preserves_source_travel_through_stops_and_turns() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    let drawing = Plot::drawing()
        .size(400, 260)
        .x_scale(AxisScale::Log10)
        .x_limits(20., 200.)
        .y_limits(0., 3.);
    let measure = |guide, offset| -> Result<_> {
        let plot = drawing.clone().add(
            Element::pathtext(guide, "A")
                .align(PathAlign::Center)
                .normal_offset(offset)?,
        )?;
        let metrics = plot
            .render()?
            .text_metrics(plot.element_ref(ElementQuery::root())?)?;
        Ok(metrics.path().unwrap().clone())
    };
    let start = Path2D::new().move_to(20., 0.)?;
    let direct = start.clone().line_to(200., 3.)?;
    let reference = measure(direct.clone(), 5.)?;
    // The same traversal with a double velocity root at 1/3 or zero
    // initial speed. One control is outside the domain, the path isn't.
    for path in [
        start.clone().cubic_to(80., 1., -40., -1., 200., 3.)?,
        start.clone().cubic_to(20., 0., 80., 1., 200., 3.)?,
    ] {
        assert_eq!(measure(path, 5.)?, reference);
    }
    // A simple root really retraces the projected curve. The midpoint
    // cannot orient a label, and the two sides have opposite normals.
    let return_trip = start.quad_to(380., 6., 20., 0.)?;
    let item = Element::pathtext(return_trip.clone(), "A");
    let plot = drawing.clone().add(item)?;
    let metrics = plot
        .render()?
        .text_metrics(plot.element_ref(ElementQuery::root())?)?;
    assert!((metrics.path().unwrap().length() - 2. * measure(direct, 0.)?.length()).abs() < 1e-7);
    assert!(measure(return_trip, 5.)
        .unwrap_err()
        .to_string()
        .contains("smooth"));
    Ok(())
}

#[test]
fn log_axis_traversal_is_straight_after_source_and_page_affines() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    let drawing = Plot::drawing()
        .size(400, 260)
        .x_scale(AxisScale::Log10)
        .x_limits(1e-10, 1.)
        .y_limits(0., 3.);
    let measure = |start, end, tf| -> Result<_> {
        let path = Path2D::from_points([start, end], false)?;
        let plot = drawing.clone().add(
            Element::pathtext(path, "A")
                .transform(tf)
                .align(PathAlign::Center)
                .normal_offset(5.)?,
        )?;
        let m = plot
            .render()?
            .text_metrics(plot.element_ref(ElementQuery::root())?)?;
        let p = m.path().unwrap();
        assert!((p.length() - 400.).abs() < 1e-7);
        Ok(p.page_samples()[1])
    };
    for (a, b, dy) in [(1e-10, 1., -5.), (1., 1e-10, 5.)] {
        let (x, y) = measure((a, 1.), (b, 1.), Transform2D::data())?;
        assert!((x - 200.).hypot(y - 520. / 3. - dy) < 1e-7);
    }
    let tf = Transform2D::data()
        .before(Affine2D::matrix(0., 1., 1., 0., 0., 0.)?)
        .after(Affine2D::matrix(0., 1., -1., 0., 260., 0.)?);
    let (x, y) = measure((1., 1e-10), (1., 1.), tf)?;
    assert!((x - 260. / 3. - 5.).hypot(y - 200.) < 1e-7);
    let err = measure((1., 1.), (-1., 1.), Transform2D::data()).unwrap_err();
    assert!(err.to_string().contains("domain"), "{err}");
    Ok(())
}

#[test]
fn steep_oblique_log_line_meets_the_same_arc_length_bound() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    // Both inputs vary. Refinement must resolve the fast end of this
    // curve even when the rest has consumed many quadrature panels.
    let lo = 1e-9_f64;
    let guide = Path2D::from_points([(1., 0.), (lo, 3.)], false)?;
    let plot = Plot::drawing()
        .size(400, 260)
        .x_scale(AxisScale::Log10)
        .x_limits(lo, 1.)
        .y_limits(0., 3.)
        .pathtext(guide, "A")?;
    let m = plot
        .render()?
        .text_metrics(plot.element_ref(ElementQuery::root())?)?;
    let primitive = |x| log_line_primitive(x, 400. / (1. / lo).ln(), 260. / (1. - lo));
    let expected = primitive(1.) - primitive(lo);
    assert!((m.path().unwrap().length() - expected).abs() < 1e-7);
    Ok(())
}

fn path_metrics(
    plot: &Plot<lichtung_plot::kind::Drawing>,
) -> Result<lichtung_plot::text::PathTextMetrics> {
    let m = plot
        .render()?
        .text_metrics(plot.element_ref(ElementQuery::root())?)?;
    Ok(m.path().unwrap().clone())
}

#[test]
fn broken_axes_select_source_runs_before_reverse_and_viewport_clipping() -> Result<()> {
    use lichtung_plot::coordinates::AxisInterval;
    let panel = Plot::drawing()
        .size(400, 400)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .x_breaks([AxisInterval::open(2., 3.)?, AxisInterval::open(7., 8.)?])?
        .y_breaks([AxisInterval::open(4., 6.)?])?
        .y_reversed(true);
    // Shear sends (0,t) to (t,t). The first run starts outside the viewport.
    // A hidden MoveTo contour consumes no part; x=7 is still projectable.
    let guide = Path2D::new()
        .move_to(0., -1.)?
        .line_to(0., 10.)?
        .move_to(2.25, 0.)?
        .line_to(2.25, 0.25)?
        .move_to(7., 0.)?
        .line_to(5., 2.)?;
    let transform = Transform2D::data()
        .before(Affine2D::matrix(1., 0., 1., 1., 0., 0.)?)
        .after(Affine2D::translate(7., 4.)?);
    let item = Element::pathtext(guide, "A")
        .transform(transform)
        .align(PathAlign::Center)
        .reverse(true);
    let measure = |i| path_metrics(&panel.clone().add(item.clone().part(i))?);
    for (i, (x, y, n)) in [
        (23., 24., 3.),
        (131., 168., 1.),
        (269., 232., 1.),
        (354., 352., 2.),
    ]
    .into_iter()
    .enumerate()
    {
        let m = measure(i)?;
        assert_eq!((m.part(), m.source_contour()), (i, 0));
        assert!((m.length() - n * 46_f64.hypot(48.)).abs() < 1e-7);
        let (u, v) = m.page_samples()[1];
        assert!((u - x - 7.).hypot(v - y - 4.) < 1e-7, "{m:?}");
        assert!(m.tangent().0 < 0. && m.tangent().1 < 0.);
    }
    let m = measure(4)?;
    assert_eq!((m.part(), m.source_contour()), (4, 2));
    assert!((m.length() - 96.).abs() < 1e-7);
    let err = path_metrics(&panel.add(item.part(1).at(80.)?)?)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("part 1") && err.contains("contour 0") && err.contains("available length 66."),
        "{err}"
    );
    Ok(())
}

#[test]
fn broken_contour_keeps_close_travel_and_only_joins_a_visible_seam() -> Result<()> {
    use lichtung_plot::coordinates::AxisInterval;
    let plot = Plot::drawing()
        .size(400, 240)
        .x_limits(0., 10.)
        .y_limits(0., 5.)
        .x_breaks([AxisInterval::open(4., 6.)?])?;
    // Close crosses the gap back to the starting side. Part 0 runs
    // through the MoveTo seam but has two distinct, open break ends.
    let rect = Path2D::new()
        .move_to(1., 1.)?
        .line_to(1., 4.)?
        .line_to(9., 4.)?
        .line_to(9., 1.)?
        .close();
    for (part, x, ty) in [(0, 48., -1.), (1, 352., 1.)] {
        let p = path_metrics(
            &plot.clone().add(
                Element::pathtext(rect.clone(), "A")
                    .part(part)
                    .align(PathAlign::Center),
            )?,
        )?;
        assert!(!p.is_closed());
        assert!((p.length() - 432.).abs() < 1e-7);
        let (u, v) = p.page_samples()[1];
        assert!((u - x).hypot(v - 120.) < 1e-7);
        assert!((p.tangent().1 - ty).abs() < 1e-9);
    }
    let err = path_metrics(&plot.add(Element::pathtext(rect, "A").part(2))?).unwrap_err();
    assert!(err.to_string().contains("2 continuous"), "{err}");
    Ok(())
}

#[test]
fn break_contacts_do_not_split_or_create_a_part() -> Result<()> {
    use kurbo::ParamCurveArclen;
    use lichtung_plot::coordinates::AxisInterval;
    let panel = Plot::drawing()
        .size(400, 480)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .x_breaks([AxisInterval::open(4., 6.)?])?;
    // x=4-(3t-1)^2 touches the edge at 1/3. The next contour
    // touches from inside and contributes only an isolated point.
    let guide = Path2D::new()
        .move_to(3., 0.)?
        .quad_to(6., 5., 0., 10.)?
        .move_to(5., 0.)?
        .quad_to(3., 5., 5., 10.)?
        .move_to(6., 0.)?
        .line_to(6., 10.)?;
    let item = Element::pathtext(guide, "A");
    let p = path_metrics(&panel.clone().add(item.clone())?)?;
    let expected = kurbo::QuadBez::new((144., 480.), (288., 240.), (0., 0.)).arclen(1e-10);
    assert!((p.length() - expected).abs() < 1e-7);
    let p = path_metrics(&panel.add(item.part(1))?)?;
    assert_eq!(p.source_contour(), 2);
    assert!((p.length() - 480.).abs() < 1e-7);
    Ok(())
}

#[test]
fn cubic_repeated_break_crossings_cut_the_actual_subcurve() -> Result<()> {
    use kurbo::{ParamCurve, ParamCurveArclen};
    use lichtung_plot::coordinates::AxisInterval;
    // x-4 = 3(4t-1)(2t-1)(4t-3): three crossings of the same edge.
    let panel = Plot::drawing()
        .size(500, 320)
        .x_limits(-6., 16.)
        .y_limits(0., 1.)
        .x_breaks([AxisInterval::open(4., 14.)?])?;
    let guide = Path2D::new()
        .move_to(-5., 0.)?
        .cubic_to(17., 0.25, -9., 0.75, 13., 1.)?;
    let css = kurbo::CubicBez::new((40., 320.), (920., 240.), (-120., 80.), (760., 0.));
    for (i, t) in [0.0..0.25, 0.5..0.75].into_iter().enumerate() {
        let m = path_metrics(
            &panel
                .clone()
                .add(Element::pathtext(guide.clone(), "A").part(i))?,
        )?;
        let expected = css.subsegment(t);
        assert!((m.length() - expected.arclen(1e-10)).abs() < 1e-7);
        let (x, y) = m.page_samples()[0];
        assert!((x - expected.p0.x).hypot(y - expected.p0.y) < 1e-7);
    }
    Ok(())
}

#[test]
fn repeated_arc_breaks_freeze_the_selected_offset_and_decoration() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisInterval,
        elements::{AngleUnit, ArcEnd},
        TextRunStyle,
    };
    use std::f64::consts::PI;
    let panel = Plot::drawing()
        .size(400, 480)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .x_breaks([AxisInterval::open(4., 6.)?])?;
    let arc = Path2D::arc((5., 5.), 2., 0., ArcEnd::Sweep(-720.), AngleUnit::Degree)?;
    let style = TextRunStyle::default().font_size(32.)?.underline(true);
    let spaces = Text::runs(vec![TextRun::from("      ").style(style)]);
    let item = Element::pathtext(arc, spaces)
        .part(3)
        .reverse(true)
        .align(PathAlign::Center)
        .normal_offset(6.)?;
    let plot = panel.clone().add(item.clone())?;
    let root = plot.element_ref(ElementQuery::root())?;
    let leaf = plot.element_ref(ElementQuery::children(&root).role(ElementRole::PathText))?;
    let frame = plot.render_for_picking()?;
    let output = frame.output();
    let metrics = output.text_metrics(&root)?;
    let p = metrics.path().unwrap();
    assert!(!p.is_closed());
    assert!((p.length() - 90. * 2. * PI / 3.).abs() < 1e-7);
    let (x, y) = p.page_samples()[1];
    assert!((x - 150.).hypot(y - 240.) < 1e-7);
    assert!(p.tangent().1 > 0.999);
    // Underline runs along the outer parallel (r=93..95), not a chord.
    for a in [-0.2_f64, 0., 0.2] {
        for (r, inside) in [(92.99, false), (93.01, true), (94.99, true), (95.01, false)] {
            let hits = frame.hit_test((240. - r * a.cos(), 240. + r * a.sin()))?;
            assert_eq!(
                hits.iter()
                    .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)),
                inside,
                "{a} {r}"
            );
        }
    }
    let replay = Plot::drawing()
        .size(400, 480)
        .add(output.drawn_element(&leaf)?)?
        .render()?;
    let png = Format::png();
    assert_eq!(output.encode(png.clone())?, replay.encode(png)?);
    let err = path_metrics(&panel.add(item.part(5))?).unwrap_err();
    assert!(err.to_string().contains("5 continuous"), "{err}");
    Ok(())
}

#[test]
fn broken_log_line_keeps_the_small_crossing_in_both_directions() -> Result<()> {
    use lichtung_plot::coordinates::{AxisInterval, AxisScale};
    let panel = Plot::drawing()
        .size(400, 200)
        .x_limits(1e-10, 1.)
        .y_limits(0., 2.)
        .x_scale(AxisScale::Log10)
        .x_reversed(true)
        .x_breaks([AxisInterval::open(1e-9, 1e-8)?])?;
    // One retained decade, then a 16px gap and eight retained decades.
    let short = 384. / 9.;
    for (a, b, part) in [(1e-10, 1., 0), (1., 1e-10, 1)] {
        let guide = Path2D::new().move_to(a, 1.)?.line_to(b, 1.)?;
        let p = path_metrics(
            &panel.clone().add(
                Element::pathtext(guide, "A")
                    .part(part)
                    .align(PathAlign::Center),
            )?,
        )?;
        assert!((p.length() - short).abs() < 1e-7);
        assert!((p.page_samples()[1].0 - 400. + short / 2.).abs() < 1e-7);
    }
    Ok(())
}

#[test]
fn coincident_arc_crossings_do_not_create_a_corner_part() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisInterval,
        elements::{AngleUnit, ArcEnd},
    };
    // Until (3,4) the arc is in the y break; afterwards it's in the x
    // break. The only continuous part starts at the following MoveTo.
    let guide = Path2D::arc((0., 0.), 5., 0., ArcEnd::Sweep(90.), AngleUnit::Degree)?
        .move_to(3., 4.)?
        .line_to(5., 4.)?;
    let plot = Plot::drawing()
        .size(400, 480)
        .x_limits(-5., 5.)
        .y_limits(-5., 5.)
        .x_breaks([AxisInterval::open(-1., 3.)?])?
        .y_breaks([AxisInterval::open(-1., 4.)?])?
        .pathtext(guide, "A")?;
    let p = path_metrics(&plot)?;
    assert_eq!(p.source_contour(), 1);
    assert!((p.length() - 128.).abs() < 1e-7);
    Ok(())
}

#[test]
fn shared_polynomial_break_root_leaves_only_the_following_contour() -> Result<()> {
    use lichtung_plot::coordinates::AxisInterval;
    let panel = Plot::drawing()
        .size(500, 300)
        .x_limits(0., 12.)
        .y_limits(0., 12.)
        .x_breaks([AxisInterval::open(2., 4.)?])?
        .y_breaks([AxisInterval::open(4., 7.)?])?;
    // x-4=(3t-1)^3 and y-4=3t-1 cross at the same non-dyadic
    // parameter. Neither direction has a retained interval at (4,4).
    for first in [
        Path2D::new()
            .move_to(3., 3.)?
            .cubic_to(6., 4., 0., 5., 12., 6.)?,
        Path2D::new()
            .move_to(12., 6.)?
            .cubic_to(0., 5., 6., 4., 3., 3.)?,
        Path2D::new().move_to(3., 3.)?.line_to(6., 6.)?,
        // Two distinct polynomials with the common irrational crossing
        // 2t²=1: x-4=1.5(2t²-1), y-4=1.5(1+t)(2t²-1).
        Path2D::new()
            .move_to(2.5, 2.5)?
            .cubic_to(2.5, 2., 3.5, 2.5, 5.5, 7.)?,
    ] {
        let guide = first.move_to(8., 8.)?.line_to(10., 8.)?;
        let m = path_metrics(
            &panel
                .clone()
                .add(Element::pathtext(guide, "X").align(PathAlign::Center))?,
        )?;
        assert_eq!((m.part(), m.source_contour()), (0, 1));
        assert!((m.length() - 96.).abs() < 1e-7);
        let (x, y) = m.page_samples()[1];
        assert!((x - 356.).hypot(y - 128.) < 1e-7);
    }
    // Moving the y crossing later leaves 1/1024 data units of
    // travel at 32 CSS px/unit. Moving it earlier overlaps the gaps.
    for dy in [-1. / 1024., 1. / 1024.] {
        let guide = Path2D::new()
            .move_to(3., 3. + dy)?
            .cubic_to(6., 4. + dy, 0., 5. + dy, 12., 6. + dy)?
            .move_to(8., 8.)?
            .line_to(10., 8.)?;
        let item = Element::pathtext(guide, "X");
        let part = usize::from(dy < 0.);
        let m = path_metrics(&panel.clone().add(item.clone().part(part))?)?;
        assert_eq!((m.part(), m.source_contour()), (part, 1));
        if part == 1 {
            let err = path_metrics(&panel.clone().add(item)?)
                .unwrap_err()
                .to_string();
            let length = err
                .split_once("available length ")
                .unwrap()
                .1
                .split_whitespace()
                .next()
                .unwrap()
                .parse::<f64>()
                .unwrap();
            assert!((length - 0.03125).abs() < 1e-7, "{err}");
        }
    }
    Ok(())
}

#[test]
fn neighboring_break_roots_keep_short_runs_or_report_loss_of_resolution() -> Result<()> {
    use lichtung_plot::coordinates::AxisInterval;
    let panel = Plot::drawing()
        .size(500, 300)
        .x_limits(0., 12.)
        .y_limits(0., 12.)
        .x_breaks([AxisInterval::open(2., 4.)?])?
        .y_breaks([AxisInterval::open(4., 11.)?])?;
    let measure = |steps: u64, part| -> Result<_> {
        let y = f64::from_bits(1_f64.to_bits() - steps);
        let guide = Path2D::new()
            .move_to(3., y)?
            .cubic_to(6., 4., 0., 7., 12., 10.)?
            .move_to(8., 11.5)?
            .line_to(10., 11.5)?;
        path_metrics(
            &panel
                .clone()
                .add(Element::pathtext(guide, "X").part(part))?,
        )
    };
    // The y crossing of 1+9t-steps*2^-53*(1-t)^3 is just after
    // the x crossing of (3t-1)^3. Eight steps round to the next
    // parameter, one step to the same one despite being distinct.
    let m = measure(8, 1)?;
    assert_eq!((m.part(), m.source_contour()), (1, 1));
    let short = measure(8, 0).unwrap_err().to_string();
    assert!(
        short.contains("source contour 0") && short.contains("available length"),
        "{short}"
    );
    let err = measure(1, 0).unwrap_err().to_string();
    assert!(
        err.contains("source contour 0")
            && err.contains("command 1")
            && err.contains("cannot separate")
            && err.contains("t="),
        "{err}"
    );
    Ok(())
}

#[test]
fn symlog_crossings_keep_one_length_and_one_sided_corner_directions() -> Result<()> {
    use lichtung_plot::{coordinates::AxisScale, TextRunStyle};
    // The two affines give (250+20u,160+50S(u)), u=-8..8.
    // S'=3/2 in the core and 1/(|u| ln 2) outside.
    let panel = Plot::drawing()
        .size(500, 320)
        .x_limits(-8., 8.)
        .y_limits(-8., 8.)
        .x_scale(AxisScale::symlog(2., 1.5, 2.)?);
    let guide = Path2D::from_points([(0., 0.), (0., 16.)], false)?;
    let tf = Transform2D::data()
        .before(Affine2D::matrix(1., 0., 1., 1., -8., -8.)?)
        .after(Affine2D::matrix(0., 1., -1., 0., 410., -90.)?);
    let item = |text| {
        Element::pathtext(guide.clone(), text)
            .transform(tf.clone())
            .align(PathAlign::Center)
    };
    let k = 50. / 2_f64.ln();
    let outer = |u| log_line_primitive(8., k, 20.) - log_line_primitive(u, k, 20.);
    let corner = outer(2.);
    let length = 2. * corner + 4. * 20_f64.hypot(75.);
    for (reverse, sign) in [(false, 1.), (true, -1.)] {
        let p = path_metrics(
            &panel
                .clone()
                .add(item(Text::from("X")).at(outer(4.))?.reverse(reverse))?,
        )?;
        assert!((p.length() - length).abs() < 1e-7);
        let (x, y) = p.page_samples()[1];
        assert!((x - 250. + sign * 80.).hypot(y - 160. + sign * 200.) < 2e-7);
        let (tx, ty) = p.tangent();
        let speed = 20_f64.hypot(k / 4.);
        assert!((tx - sign * 20. / speed).hypot(ty - sign * k / 4. / speed) < 1e-8);
    }
    let text = Text::runs(vec![
        TextRun::from("      ").style(TextRunStyle::default().font_size(32.)?.underline(true))
    ]);
    for (label, why) in [
        (item(Text::from("X")).at(corner)?, "no unique"),
        (item(Text::from("X")).normal_offset(2.)?, "normal_offset"),
        (item(text).at(corner + 7.)?, "continuous decoration"),
        (item(Text::from("X")).part(1), "missing pathtext part"),
    ] {
        let err = path_metrics(&panel.clone().add(label)?)
            .unwrap_err()
            .to_string();
        assert!(err.contains(why), "{err}");
    }
    Ok(())
}

#[test]
fn symlog_speed_changes_preserve_straight_offsets_and_break_endpoints() -> Result<()> {
    use lichtung_plot::coordinates::{AxisInterval, AxisScale};
    let scale = AxisScale::symlog(2., 1.5, 2.)?;
    let panel = Plot::drawing()
        .size(400, 300)
        .x_limits(-8., 8.)
        .y_limits(-8., 8.)
        .x_scale(scale.clone())
        .y_scale(scale);
    // On the diagonal both axis speeds jump together. On the second
    // contour one input coincides with the threshold for the entire edge.
    let guide = Path2D::new()
        .move_to(-8., -8.)?
        .line_to(8., 8.)?
        .move_to(2., -8.)?
        .line_to(2., 8.)?;
    for (i, len, x, y, nx, ny) in [
        (0, 500., 320., 60., -3., -4.),
        (1, 300., 320., 60., -5., 0.),
    ] {
        for (reverse, sign, f) in [(false, 1., 0.8), (true, -1., 0.2)] {
            let label = Element::pathtext(guide.clone(), "X")
                .part(i)
                .reverse(reverse)
                .align(PathAlign::Center)
                .normal_offset(5.)?
                .at(len * f)?;
            let p = path_metrics(&panel.clone().add(label)?)?;
            assert_eq!((p.part(), p.source_contour()), (i, i));
            assert!((p.length() - len).abs() < 1e-7);
            let (u, v) = p.page_samples()[1];
            assert!((u - x - sign * nx).hypot(v - y - sign * ny) < 2e-7);
        }
    }
    // The core is much narrower than one parameter ulp. Monotonicity
    // proves the entire horizontal image without resolving those cuts.
    let wide = panel.clone().x_limits(-1e20, 1e20);
    let horizontal = Path2D::new()
        .move_to(-1e20, 0.)?
        .cubic_to(-1e20, 0., 0., 0., 1e20, 0.)?;
    let p = path_metrics(
        &wide.add(
            Element::pathtext(horizontal, "X")
                .reverse(true)
                .align(PathAlign::Center)
                .normal_offset(5.)?,
        )?,
    )?;
    assert!((p.length() - 400.).abs() < 1e-7);
    let (x, y) = p.page_samples()[1];
    assert!((x - 200.).hypot(y - 155.) < 1e-7);

    // Deleting the core makes each threshold a one-sided run endpoint.
    let broken = panel.x_breaks([AxisInterval::open(-2., 2.)?])?;
    for i in [0, 1] {
        let p = path_metrics(
            &broken.clone().add(
                Element::pathtext(guide.clone(), "X")
                    .part(i)
                    .normal_offset(3.)?,
            )?,
        )?;
        assert_eq!((p.part(), p.source_contour()), (i, 0));
        assert!((p.length() - 192_f64.hypot(60.)).abs() < 1e-7);
    }
    Ok(())
}

#[test]
fn symlog_bezier_reentry_and_tangency_follow_the_original_source() -> Result<()> {
    use kurbo::ParamCurveArclen;
    use lichtung_plot::coordinates::AxisScale;
    let panel = Plot::drawing()
        .size(420, 300)
        .x_limits(0., 2.)
        .y_limits(0., 3.)
        .x_scale(AxisScale::symlog(1., 1., 2.)?);
    // x=1+3(4t-1)(2t-1)(4t-3)/16. Integrating
    // hypot(140 S'(x)x',300) over the four quarters gives these lengths.
    let guide = Path2D::new()
        .move_to(0.4375, 0.)?
        .cubic_to(1.8125, 1., 0.1875, 2., 1.5625, 3.)?
        .move_to(0.75, 0.)?
        .quad_to(1.5, 1.5, 0., 3.)?;
    let item = Element::pathtext(guide, "X");
    let p = path_metrics(&panel.clone().add(item.clone())?)?;
    assert!((p.length() - 451.388_625_619_695_2).abs() < 1e-7);
    // The quadratic touches from inside at 1/3 despite a control outside.
    let p = path_metrics(&panel.add(item.part(1))?)?;
    let q = kurbo::QuadBez::new((210., 300.), (420., 150.), (0., 0.));
    assert!((p.length() - q.arclen(1e-10)).abs() < 1e-7);
    Ok(())
}

#[test]
fn symlog_smooth_arc_freezes_decoration_through_a_threshold() -> Result<()> {
    use lichtung_plot::{coordinates::AxisScale, TextRunStyle};
    use std::f64::consts::{E, PI};
    // S' is continuous here, S'' is not. Integrate the outer speed
    // hypot(k tan θ,150 cos θ) to π/3 and the inner speed
    // hypot(2k sin θ,150 cos θ) for the rest of the quadrant.
    let k = 200. / (1. + 2_f64.ln());
    let speed = (k * 3_f64.sqrt()).hypot(75.);
    let (tx, ty) = (-k * 3_f64.sqrt() / speed, -75. / speed);
    let turn = ty.atan2(tx) + PI / 2.;
    let station = 164.734_536_144_057_1 + 4. * turn;
    let text = Text::runs(vec![
        TextRun::from("      ").style(TextRunStyle::default().font_size(32.)?.underline(true))
    ]);
    let plot = Plot::drawing()
        .size(400, 300)
        .x_limits(-2., 2.)
        .y_limits(-2., 2.)
        .x_scale(AxisScale::symlog(1., 1. - 1. / E, E)?)
        .add(
            Element::pathtext(Path2D::circle(0., 0., 2.)?, text)
                .normal_offset(4.)?
                .align(PathAlign::Center)
                .at(station)?,
        )?;
    let root = plot.element_ref(ElementQuery::root())?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&root)?;
    let p = metrics.path().unwrap();
    assert!(p.is_closed());
    assert!((p.length() - 1_140.650_762_615_145_6 + 8. * PI).abs() < 1e-7);
    let (x, y) = p.page_samples()[1];
    let (px, py) = (200. + k, 150. - 75. * 3_f64.sqrt());
    assert!((x - px - 4. * ty).hypot(y - py + 4. * tx) < 2e-7);
    for angle in [PI / 3. - 0.06, PI / 3., PI / 3. + 0.06] {
        let (sin, cos) = angle.sin_cos();
        let (sx, dx) = if 2. * cos > 1. {
            (1. + (2. * cos).ln(), -k * angle.tan())
        } else {
            (2. * cos, -2. * k * sin)
        };
        let dy = -150. * cos;
        let norm = dx.hypot(dy);
        for (d, inside) in [(-1.01, false), (-0.99, true), (0.99, true), (1.01, false)] {
            let point = (
                200. + k * sx + d * dy / norm,
                150. - 150. * sin - d * dx / norm,
            );
            assert_eq!(!frame.hit_test(point)?.is_empty(), inside);
        }
    }
    let replay = Plot::drawing()
        .size(400, 300)
        .add(out.drawn_element(&root)?)?
        .render()?;
    let png = Format::png().sizing(PngSizing::Width(800));
    assert_eq!(out.encode(png.clone())?, replay.encode(png)?);
    Ok(())
}

#[test]
fn log_domain_contacts_split_runs_without_truncating_them() -> Result<()> {
    use lichtung_plot::coordinates::{AxisInterval, AxisScale};
    // After the source affine, x=(1-3t)^2 touches zero at t=1/3.
    // The next two edges share an invalid endpoint. The final crossing
    // has a finite arm beyond a break, extending past the panel.
    let path = Path2D::new()
        .move_to(0., 0.)?
        .quad_to(0.5, -3., 1., 3.)?
        .move_to(0., 0.)?
        .line_to(0.5, -1.)?
        .line_to(1., 0.)?
        .move_to(0., -2.)?
        .line_to(0., -1.)?
        .move_to(0.5, -2.)?
        .line_to(0.5, 15.)?;
    let tf = Transform2D::data().before(Affine2D::matrix(0., 1., 1., 0., 1., 0.)?);
    let label = Element::pathtext(path, "X")
        .transform(tf)
        .align(PathAlign::Center)
        .reverse(true);
    for scale in [AxisScale::Log10, AxisScale::log(2.)?] {
        let plot = Plot::drawing()
            .size(400, 200)
            .x_limits(1., 12.)
            .y_limits(0., 1.)
            .x_scale(scale)
            .x_breaks([AxisInterval::open(4., 8.)?])?;
        let measure = |i| path_metrics(&plot.clone().add(label.clone().part(i))?);
        for (part, contour) in [0, 0, 1, 1, 3].into_iter().enumerate() {
            let err = measure(part).unwrap_err().to_string();
            assert!(
                err.contains(&format!("part {part}"))
                    && err.contains(&format!("source contour {contour}"))
                    && err.contains("command")
                    && err.contains("unbounded")
                    && err.contains("x=0 at t="),
                "{err}"
            );
        }
        let p = measure(5)?;
        assert_eq!((p.part(), p.source_contour()), (5, 3));
        assert!((p.length() - 384. * 2_f64.ln() / 6_f64.ln()).abs() < 1e-7);
        assert!(p.tangent().0 < 0.);
    }
    Ok(())
}

#[test]
fn logit_open_ends_include_repeated_contacts_and_arc_turns() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisScale,
        elements::{AngleUnit, ArcEnd},
    };
    let plot = Plot::drawing()
        .size(400, 200)
        .x_limits(0.2, 0.8)
        .y_limits(-1., 1.)
        .x_scale(AxisScale::Logit);
    // Two complete turns, starting and ending at 1, contact 0,1,0
    // in the interior. A boundary-coincident segment contributes no part.
    let path = Path2D::arc((0.5, 0.), 0.5, 0., ArcEnd::Sweep(-720.), AngleUnit::Degree)?
        .move_to(1., 0.)?
        .line_to(1., 1.)?
        .move_to(0.75, 0.)?
        .quad_to(1.25, 0., 0.75, 0.)?
        .move_to(-1., 0.)?
        .line_to(2., 0.)?
        .line_to(-1., 0.)?
        .move_to(0.2, 0.)?
        .line_to(0.8, 0.)?;
    let measure = |i| {
        path_metrics(
            &plot
                .clone()
                .add(Element::pathtext(path.clone(), "X").part(i))?,
        )
    };
    for i in 0..8 {
        let err = measure(i).unwrap_err().to_string();
        assert!(
            err.contains("unbounded logit domain") && err.contains("t="),
            "{i}: {err}"
        );
    }
    let p = measure(8)?;
    assert_eq!((p.part(), p.source_contour()), (8, 4));
    assert!((p.length() - 400.).abs() < 1e-7);
    Ok(())
}

#[test]
fn visible_only_log_inverts_the_clipped_centerline_before_offset() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    // (500 - 100 log2(u), 360 - 10u) is visible for 2 <= u <= 32,
    // not the scientific window [1,16], and not the extent of Q.
    let panel = Plot::drawing()
        .size(400, 360)
        .x_limits(1., 16.)
        .y_limits(0., 36.)
        .x_scale(AxisScale::log(2.)?)
        .x_reversed(true);
    let transform = Transform2D::data()
        .before(Affine2D::matrix(1., 0., 1., 1., 1., 1.)?)
        .after(Affine2D::translate(100., 0.)?);
    let path = Path2D::from_points([(0., -2.), (0., 40.)], false)?;
    let item = Element::pathtext(path, "X")
        .transform(transform.clone())
        .align(PathAlign::Center);
    assert!(path_metrics(&panel.clone().add(item.clone())?)
        .unwrap_err()
        .to_string()
        .contains("unbounded"));
    let k = 100. / 2_f64.ln();
    let primitive = |u| log_line_primitive(u, k, 10.);
    let angle = |u: f64| (-10_f64).atan2(-k / u);
    for (reverse, sign, start, end) in [(false, 1., 2., 32.), (true, -1., 32., 2.)] {
        let length = |u| sign * (primitive(u) - primitive(start)) + 6. * (angle(u) - angle(start));
        let label = item
            .clone()
            .visible_only(true)
            .reverse(reverse)
            .normal_offset(6.)?
            .at(length(8.))?;
        let p = path_metrics(&panel.clone().add(label)?)?;
        assert!((p.length() - length(end)).abs() < 1e-7);
        let (ty, tx) = angle(8.).sin_cos();
        let (x, y) = p.page_samples()[1];
        assert!((x - 200. - sign * 6. * ty).hypot(y - 280. + sign * 6. * tx) < 2e-7);
    }
    // The shear moves both crossings, to u=8 and u=32. Integrate
    // hypot(k/u + 25/3, 10) to u=16 and to the exit independently.
    let mixed = transform.after(Affine2D::matrix(1., 0., 5. / 6., 1., -100. / 3., 0.)?);
    let p = path_metrics(
        &panel.add(
            item.transform(mixed)
                .visible_only(true)
                .at(185.072_153_314_747_1)?,
        )?,
    )?;
    assert!((p.length() - 468.218_208_616_347_34).abs() < 1e-7);
    let (x, y) = p.page_samples()[1];
    assert!((x - 700. / 3.).hypot(y - 200.) < 2e-7);
    Ok(())
}

#[test]
fn visible_only_requires_a_two_dimensional_cut_bound() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    // Adjacent raw inputs around the left edge are within 1e-13 px in
    // x but differ by more than 1e-5 px in y along this almost vertical line.
    let edge = 10_f64.powf(1. / 400.);
    let path = Path2D::from_points([(edge - 1e-9, 0.), (edge + 1e-9, 1.)], false)?;
    let tf = Transform2D::data().after(Affine2D::translate(-1., 0.)?);
    let plot = Plot::drawing()
        .size(400, 200)
        .x_limits(1., 10.)
        .x_scale(AxisScale::Log10)
        .y_limits(0., 1.)
        .add(
            Element::pathtext(path, "X")
                .transform(tf)
                .visible_only(true),
        )?;
    let err = path_metrics(&plot).unwrap_err().to_string();
    assert!(
        err.contains("part 0")
            && err.contains("command 1")
            && err.contains("t=")
            && err.contains("cannot bound projected position"),
        "{err}"
    );
    Ok(())
}

#[test]
fn visible_only_reenters_the_rectangle_on_the_actual_bezier() -> Result<()> {
    use kurbo::{ParamCurve, ParamCurveArclen};
    let panel = Plot::drawing().size(320, 200);
    // After shear x=400(2t-1)^2-100. The projected endpoints are
    // inside but the middle half is outside. An external tangency
    // before it is only a point; the final edge lies on the boundary.
    let path = Path2D::new()
        .move_to(-100., 0.)?
        .quad_to(0., 100., -300., 200.)?
        .move_to(300., 0.)?
        .quad_to(-600., 100., 100., 200.)?
        .move_to(0., 0.)?
        .line_to(-200., 200.)?;
    let tf = Transform2D::figure_px().after(Affine2D::matrix(1., 0., 1., 1., 0., 0.)?);
    let item = Element::pathtext(path, "X")
        .transform(tf)
        .align(PathAlign::Center)
        .visible_only(true);
    let image = kurbo::QuadBez::new((300., 0.), (-500., 100.), (300., 200.));
    for (part, range) in [(0, 0.0..0.25), (1, 0.75..1.0)] {
        let p = path_metrics(&panel.clone().add(item.clone().part(part))?)?;
        assert_eq!((p.part(), p.source_contour()), (part, 1));
        assert!((p.length() - image.subsegment(range).arclen(1e-10)).abs() < 1e-7);
        assert_eq!(p.tangent().0 > 0., part == 1);
    }
    let p = path_metrics(&panel.add(item.part(2))?)?;
    assert_eq!(p.source_contour(), 2);
    assert!((p.length() - 200.).abs() < 1e-7);
    Ok(())
}

#[test]
fn visible_only_logit_and_symlog_respect_the_actual_break_branch() -> Result<()> {
    use lichtung_plot::coordinates::{AxisInterval, AxisScale};
    let panel = Plot::drawing()
        .size(400, 300)
        .x_limits(0.2, 0.8)
        .y_limits(-8., 8.)
        .x_scale(AxisScale::Logit)
        .y_scale(AxisScale::symlog(2., 1.5, 2.)?)
        .x_breaks([AxisInterval::open(0.4, 0.6)?])?;
    let path = Path2D::new()
        .move_to(-1., 0.)?
        .line_to(2., 0.)?
        .move_to(0.5, -20.)?
        .line_to(0.5, 20.)?
        .move_to(0.3, -20.)?
        .line_to(0.3, 20.)?;
    let tf = Transform2D::data().after(Affine2D::translate(20., 0.)?);
    let item = Element::pathtext(path, "X")
        .transform(tf)
        .visible_only(true)
        .reverse(true)
        .align(PathAlign::Center);
    for (part, contour, len, mid) in [(0, 0, 212., 106.), (1, 0, 172., 314.), (2, 2, 300., 150.)] {
        let p = path_metrics(&panel.clone().add(item.clone().part(part))?)?;
        assert_eq!((p.part(), p.source_contour()), (part, contour));
        assert!((p.length() - len).abs() < 1e-7, "{p:?}");
        let (x, y) = p.page_samples()[1];
        assert!((if part == 2 { y } else { x } - mid).abs() < 1e-7);
    }
    Ok(())
}

#[test]
fn visible_only_seam_survives_edit_and_freezes_one_pick_target() -> Result<()> {
    use lichtung_plot::{elements::ElementKind, TextRunStyle};
    use std::f64::consts::PI;
    let text = Text::runs(vec![
        TextRun::from("      ").style(TextRunStyle::default().font_size(32.)?.underline(true))
    ]);
    let item = Element::pathtext(Path2D::circle(0., 100., 80.)?, text)
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .normal_offset(6.)?
        .reverse(true);
    let panel = Plot::drawing().size(320, 200);
    let full = path_metrics(&panel.clone().add(item.clone())?)?;
    assert!(full.is_closed() && (full.length() - 148. * PI).abs() < 1e-7);
    let plot = panel.add(item.visible_only(true))?;
    let root = plot.element_ref(ElementQuery::root())?;
    let leaf = plot.element_ref(ElementQuery::children(&root).role(ElementRole::PathText))?;
    let snapshot = plot.read_element(&leaf)?;
    let el = snapshot.get_element().unwrap();
    assert!(matches!(el.kind(),ElementKind::PathText{guide,..} if guide.visible_only));
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&leaf)?;
    let p = metrics.path().unwrap();
    assert!(!p.is_closed() && (p.length() - 74. * PI).abs() < 1e-7);
    let (x, y) = p.page_samples()[1];
    assert!((x - 74.).hypot(y - 100.) < 1e-7);
    assert!(frame
        .hit_test((78., 100.))?
        .iter()
        .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&leaf)));
    assert!(frame.hit_test((80., 100.))?.is_empty());
    let edited =
        plot.replace_element(&leaf, el.clone().with_path(Path2D::circle(0., 100., 60.)?)?)?;
    assert!((path_metrics(&edited)?.length() - 54. * PI).abs() < 1e-7);
    let replay = Plot::drawing()
        .size(320, 200)
        .add(out.drawn_element(&leaf)?)?
        .render()?;
    // The only ink is the curved band. Both SVG encodings consume
    // the same frozen geometry even after changing the declaration.
    let band = |output: &lichtung_plot::Output, preserve| -> Result<_> {
        let svg = output.encode(Format::svg().preserve_text(preserve))?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        let mut paths = doc
            .descendants()
            .filter(|n| n.has_tag_name("path"))
            .filter_map(|n| n.attribute("d"))
            .filter(|d| d.contains('C'));
        let path = paths.next().unwrap().to_owned();
        assert!(paths.next().is_none());
        Ok(path)
    };
    assert_eq!(band(out, true)?, band(&replay, false)?);
    let png = Format::png().sizing(PngSizing::Width(640));
    assert_eq!(out.encode(png.clone())?, replay.encode(png)?);
    Ok(())
}

#[test]
fn visible_only_mixed_turn_separates_reentry_and_resolves_a_narrow_island() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    let panel = Plot::drawing()
        .size(400, 400)
        .x_limits(1., 4.)
        .y_limits(0., 8.)
        .x_scale(AxisScale::log(2.)?);
    let path = Path2D::from_points([(0.5, 0.5), (4., 4.)], false)?;
    // x=200(u-1-log2 u), y=400-50u. Both endpoints are visible but
    // the entire interval (1,2) is outside. Integrate hypot(x',50).
    let item = |sign: f64, shift: f64| -> Result<_> {
        let transform = Transform2D::data().after(Affine2D::matrix(
            -sign,
            0.,
            -4. * sign,
            1.,
            1400. * sign + shift,
            0.,
        )?);
        Ok(Element::pathtext(path.clone(), "X")
            .transform(transform)
            .visible_only(true))
    };
    for (part, len) in [(0, 103.577_543_435_635_85), (1, 224.436_733_358_179_85)] {
        let p = path_metrics(&panel.clone().add(item(1., 0.)?.part(part))?)?;
        assert_eq!((p.part(), p.source_contour()), (part, 0));
        assert!((p.length() - len).abs() < 1e-7, "{p:?}");
    }
    // Reverse the half-space, leaving only a neighborhood of u=1/ln2.
    // The island is shorter than a glyph and must still consume a part.
    let peak = 1. / 2_f64.ln();
    let shift = 200. * (peak - 1. - peak.log2()) + 1e-5;
    let err = path_metrics(&panel.add(item(-1., shift)?)?)
        .unwrap_err()
        .to_string();
    assert!(err.contains("available length 0.03"), "{err}");
    Ok(())
}

#[test]
fn visible_only_rotated_symlog_crosses_both_rows_on_their_break_branches() -> Result<()> {
    use lichtung_plot::coordinates::{AxisInterval, AxisScale};
    let scale = AxisScale::symlog(2., 1.5, 2.)?;
    let gap = AxisInterval::open(-1., 1.)?;
    let panel = Plot::drawing()
        .size(400, 400)
        .x_limits(-8., 8.)
        .y_limits(-8., 8.)
        .x_scale(scale.clone())
        .y_scale(scale)
        .x_breaks([gap])?
        .y_breaks([gap])?;
    // The two pre-rotation CSS coordinates are (f,400-f), with
    // f in [0,192] or [208,400]. Rotation gives (1.4f-120,.2f-20).
    // The lower y edge sets the entry, the right x edge the exit.
    let tf = Transform2D::data().after(Affine2D::matrix(0.6, 0.8, -0.8, 0.6, 200., -260.)?);
    let path = Path2D::from_points([(-8., -8.), (8., 8.)], false)?;
    let item = Element::pathtext(path, "X")
        .transform(tf)
        .visible_only(true)
        .align(PathAlign::Center)
        .reverse(true)
        .normal_offset(5.)?;
    for (part, lo, hi) in [(0, 100_f64, 192_f64), (1, 208., 520. / 1.4)] {
        let p = path_metrics(&panel.clone().add(item.clone().part(part))?)?;
        let f = lo.midpoint(hi);
        assert_eq!((p.part(), p.source_contour()), (part, 0));
        assert!((p.length() - (hi - lo) * 2_f64.sqrt()).abs() < 1e-7);
        let (x, y) = p.page_samples()[1];
        assert!(
            (x - 1.4 * f + 120. + 1. / 2_f64.sqrt()).hypot(y - 0.2 * f + 20. - 7. / 2_f64.sqrt())
                < 2e-7
        );
    }
    // Exact cancellation puts the entire run on the left panel edge.
    let edge = Transform2D::data().after(Affine2D::matrix(1., 0., 1., 1., -400., 0.)?);
    let p = path_metrics(&panel.add(item.transform(edge).part(1))?)?;
    assert!((p.length() - 192.).abs() < 1e-7);
    Ok(())
}

#[test]
fn visible_only_mixed_unresolved_contact_reports_source_interval() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    // x=400(ln u-u+1) only touches x=0. An uncertain stationary
    // contact must not produce a short run from a rounded CSS sign.
    let tf = Transform2D::data().after(Affine2D::matrix(1., 0., 2., 1., -400., 0.)?);
    let path = Path2D::from_points([(0.5, 0.5), (1.5, 1.5)], false)?;
    let panel = Plot::drawing()
        .size(400, 400)
        .x_limits(1., std::f64::consts::E)
        .y_limits(0., 2.)
        .x_scale(AxisScale::log(std::f64::consts::E)?)
        .add(
            Element::pathtext(path, "X")
                .transform(tf)
                .visible_only(true),
        )?;
    let err = path_metrics(&panel).unwrap_err().to_string();
    assert!(
        err.contains("part 0")
            && err.contains("source contour 0")
            && err.contains("command 1")
            && err.contains("mixed viewport")
            && err.contains("t="),
        "{err}"
    );
    Ok(())
}

#[test]
fn visible_only_mixed_logit_arc_discards_both_pole_tails() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    // In each half turn x=200+400 ln|cot(t/2)|/ln4-25 sin(t),
    // y=200-100 sin(t). Integrate hypot(-400/(sin(t) ln4)-25 cos(t),
    // 100 cos(t)) from entry to the vertical radius and to exit.
    let panel = Plot::drawing()
        .size(400, 400)
        .x_limits(0.2, 0.8)
        .y_limits(-1., 1.)
        .x_scale(AxisScale::Logit);
    let tf = Transform2D::data().after(Affine2D::matrix(1., 0., 0.25, 1., -50., 0.)?);
    let item = Element::pathtext(Path2D::circle(0.5, 0., 0.5)?, "X")
        .transform(tf)
        .visible_only(true)
        .align(PathAlign::Center)
        .at(226.461_464_403_313_22)?;
    for (part, sign) in [(0, 1.), (1, -1.)] {
        let p = path_metrics(&panel.clone().add(item.clone().part(part))?)?;
        assert!(!p.is_closed() && p.source_contour() == 0);
        assert!((p.length() - 402.459_178_458_890_45).abs() < 1e-7);
        let (x, y) = p.page_samples()[1];
        assert!((x - 200. + sign * 25.).hypot(y - 200. + sign * 100.) < 2e-7);
        assert!((p.tangent().0 + sign).abs() < 1e-8);
    }
    Ok(())
}

#[test]
fn visible_only_mixed_exit_at_a_symlog_threshold_uses_the_incident_side() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    // x=u, y=u. At the non-dyadic t=1/3, (320,150) becomes
    // (400,150) exactly, and the outgoing side has a different tangent.
    let tf = Transform2D::data().after(Affine2D::matrix(1., 0., -1., 1., 230., 0.)?);
    let item = Element::pathtext(Path2D::from_points([(0., 0.), (6., 6.)], false)?, "X")
        .transform(tf)
        .visible_only(true)
        .normal_offset(5.)?;
    let panel = Plot::drawing()
        .size(400, 400)
        .x_limits(-8., 8.)
        .y_limits(-8., 8.)
        .x_scale(AxisScale::symlog(2., 1.5, 2.)?)
        .add(item)?;
    let p = path_metrics(&panel)?;
    assert!((p.length() - 170_f64.hypot(50.)).abs() < 1e-7);
    Ok(())
}
