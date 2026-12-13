//! Path labels consume selected advances on continuous CSS parts.
mod fit;
mod flow;
mod ink;
mod line;
mod ports;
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
fn layer_xy_preserves_source_rows_without_training_the_host() -> Result<()> {
    use lichtung_plot::{
        data::DataRole,
        elements::{Layer, PathTextCarrier},
        NumericValues,
    };
    let host = Plot::line(
        NumericValues::new("time", [0., 10.]),
        NumericValues::new("signal", [0., 10.]),
    );
    let label = |source| {
        Element::pathtext(source, "North")
            .part(1)
            .align(PathAlign::Center)
    };
    // A distant first contour must not rescale the descending vertical one.
    let track = Layer::new([label(PathTextCarrier::LayerXY).into()])
        .x(NumericValues::new("east", [100., 200., 40., 7., 7.]))?
        .y(NumericValues::nullable(
            "north",
            [Some(50.), Some(50.), None, Some(9.), Some(1.)],
        ))?;
    let plot = host.clone().add_named(track, "name")?;
    let layer = plot.element_ref("name")?;
    let leaf = plot.element_ref(ElementQuery::children(&layer))?;
    let snapshot = plot.read_element(&leaf)?;
    let y = snapshot.values(DataRole::Y)?;
    assert_eq!(
        plot.data(y.info().reference())?.numeric()?.get(2),
        Some(None)
    );
    assert_eq!(snapshot.numeric(DataRole::X)?.name(), "east");
    assert_eq!(plot.data(DataRole::X)?.numeric()?.name(), "time");

    let path = Path2D::new()
        .move_to(100., 50.)?
        .line_to(200., 50.)?
        .move_to(7., 9.)?
        .line_to(7., 1.)?;
    let control = host.add_named(label(path.into()), "name")?;
    assert_eq!(
        plot.render()?.text_metrics(&leaf)?,
        control
            .render()?
            .text_metrics(control.element_ref("name")?)?
    );
    Ok(())
}

#[test]
fn upright_flips_the_box_without_moving_the_reversed_offset() -> Result<()> {
    let asset = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="8"><rect width="10" height="8" fill="red"/></svg>"#)?;
    // Asymmetric ink and 30 px advance distinguish the two reading directions.
    let object = FormulaBox::with_metrics(asset, 30., 8., 0., Rect::new(0., -8., 10., 8.)?)?;
    let label = Text::runs(vec![TextRun::formula(object).alt_text("marker")]);
    let guide = Path2D::from_points([(124., 80.), (164., 80.)], false)?;
    let item = Element::pathtext(guide, label)
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .reverse(true)
        .upright(true)
        .normal_offset(6.)?;
    let plot = Plot::drawing().size(320, 180).add_named(item, "mark")?;
    let frame = plot.render_for_picking()?;
    let metrics = frame.output().text_metrics(plot.element_ref("mark")?)?;
    let path = metrics.path().unwrap();
    // Reverse chooses the side of the guide. Upright flips only the pen.
    assert_eq!(path.page_samples(), [(159., 86.), (144., 86.), (129., 86.)]);
    assert_eq!(
        metrics.lines()[0].page_baseline(),
        Some([(129., 86.), (159., 86.)])
    );
    assert!(!frame.hit_test((134., 82.))?.is_empty());
    assert!(frame.hit_test((154., 82.))?.is_empty());
    Ok(())
}

#[test]
fn centered_unit_distinguishes_both_interiors_from_the_corner() -> Result<()> {
    let measure = |station, end| {
        // The 12-16-20 leg is exact. Reversing rounds both adjacent
        // stations to the same source knot; the remainder selects the edge.
        let path = Path2D::from_points([end, (132., 46.), (120., 30.)], false)?;
        let item = Element::pathtext(path, "H")
            .transform(Transform2D::figure_px())
            .reverse(true)
            .align(PathAlign::Center)
            .at(station)?;
        path_metrics(&Plot::drawing().size(194, 186).add(item)?)
    };
    let turn = (52., 106.);
    for (s, direction) in [
        (20_f64.next_down(), (0.6, 0.8)),
        (20_f64.next_up(), (-0.8, 0.6)),
    ] {
        let path = measure(s, turn)?;
        let (x, y) = path.tangent();
        assert!((x - direction.0).hypot(y - direction.1) < 1e-15);
        assert_eq!(path.units()[0].tangent(), path.tangent());
    }
    // A single representable change to the collinear endpoint is a turn.
    measure(20., (192., 126.))?;
    for end in [turn, (192., 126_f64.next_up())] {
        let error = measure(20., end).unwrap_err().to_string();
        assert!(error.contains("no unique pathtext tangent"), "{error}");
    }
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
fn a_stopped_cubic_can_have_a_regular_offset_at_the_endpoint() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    // P' = t (240, 120t). Turning contributes 16 px per unit t at
    // the start of Q, where the source velocity itself vanishes.
    let guide = Path2D::new()
        .move_to(54., 118.)?
        .cubic_to(54., 118., 94., 118., 174., 158.)?;
    let text = Text::runs(vec![
        TextRun::from("O").style(lichtung_plot::TextRunStyle::default().underline(true))
    ]);
    let item = Element::pathtext(guide, text.clone()).transform(Transform2D::figure_px());
    // With x = a ln(2+3t²), a = 400/ln 8, the projected velocity
    // is t V, V = (6a/(2+3t²), 120t). Integrate t|V|, not |V|.
    let log = Plot::drawing()
        .size(400, 270)
        .x_limits(1., 8.)
        .x_scale(AxisScale::Log10)
        .y_limits(0., 270.);
    let curve = Path2D::new()
        .move_to(2., 150.)?
        .cubic_to(2., 150., 3., 150., 5., 110.)?;
    let projected = Element::pathtext(curve, text).normal_offset(32.)?;
    for bend in [false, true] {
        let label = item.clone().bend(bend).normal_offset(32.)?;
        let path = path_metrics(&Plot::drawing().size(270, 270).add(label)?)?;
        assert_eq!(path.page_samples()[0], (54., 86.));
        let length = 320. * (1.25_f64.powf(1.5) - 1.) + 32. * 0.5_f64.atan();
        assert!((path.length() - length).abs() < 1e-7);

        let path = path_metrics(&log.clone().add(projected.clone().bend(bend))?)?;
        let (x, y) = path.page_samples()[0];
        assert!((x - 400. / 3.).hypot(y - 88.) < 1e-7);
        assert!((path.length() - 197.627_753_607_85).abs() < 1e-7);
    }
    Ok(())
}

#[test]
fn bend_maps_a_single_glyph_and_its_counter_across_the_reverse_seam() -> Result<()> {
    use kurbo::ParamCurve;
    let label = Text::runs(vec![
        TextRun::from("O").style(lichtung_plot::TextRunStyle::default().font_size(32.)?)
    ]);
    let pen = label.outline()?.to_kurbo();
    let plot = Plot::drawing().size(160, 160).add_named(
        Element::pathtext(Path2D::circle(80., 80., 40.)?, label)
            .transform(Transform2D::figure_px())
            .align(PathAlign::Center)
            .at(0.)?
            .reverse(true)
            .normal_offset(4.)?
            .bend(true),
        "ring",
    )?;
    let id = plot.element_ref("ring")?;
    let out = plot.render()?;
    let half = out.text_metrics(&id)?.lines()[0].advance() / 2.;
    let bent = out.text_outline(&id)?.to_kurbo();
    // At the seam T points up, so positive pen y increases the radius.
    // A rigid midpoint placement gets both boundaries wrong.
    for edge in pen.segments() {
        let p = edge.eval(0.5);
        let (s, c) = ((half - p.x) / 36.).sin_cos();
        let target = (80. + (36. + p.y) * c, 80. + (36. + p.y) * s);
        assert!(ink::distance(&bent, target) < 1e-5);
    }
    Ok(())
}

#[test]
fn bend_tracks_a_single_glyph_across_a_cubic_inflection() -> Result<()> {
    use kurbo::{ParamCurve, ParamCurveArclen, ParamCurveDeriv};
    let label = Text::runs(vec![
        TextRun::from("O").style(lichtung_plot::TextRunStyle::default().font_size(32.)?)
    ]);
    let pen = label.outline()?.to_kurbo();
    // At the centre the curvature vanishes, but neither half is straight.
    let guide = Path2D::new()
        .move_to(20., 40.)?
        .cubic_to(60., 120., 100., 40., 140., 120.)?;
    let curve = guide.to_kurbo().segments().next().unwrap().to_cubic();
    let item = Element::pathtext(guide, label)
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .bend(true);
    let plot = Plot::drawing().size(160, 160).add_named(item, "s")?;
    let id = plot.element_ref("s")?;
    let out = plot.render()?;
    let start = (curve.arclen(1e-10) - out.text_metrics(&id)?.lines()[0].advance()) / 2.;
    let bent = out.text_outline(&id)?.to_kurbo();
    for edge in pen.segments() {
        let p = edge.eval(0.5);
        let t = curve.inv_arclen(start + p.x, 1e-10);
        let v = curve.deriv().eval(t).to_vec2().normalize();
        let target = curve.eval(t) + kurbo::Vec2::new(-v.y, v.x) * p.y;
        assert!(ink::distance(&bent, target) < 1e-5);
    }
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
    let svg = replay.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    // The fraction rule follows its own rigid box, not the line pivot.
    let rule = doc
        .descendants()
        .find(|n| {
            n.has_tag_name("rect")
                && n.ancestors()
                    .any(|a| a.attribute("aria-label") == Some("one bent line"))
        })
        .unwrap();
    let coord = |key| rule.attribute(key).unwrap().parse::<f64>().unwrap();
    let center = svg_transform(rule)
        * kurbo::Point::new(
            coord("x") + coord("width") / 2.,
            coord("y") + coord("height") / 2.,
        );
    assert!(frame
        .hit_test((center.x, center.y))?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&owner)));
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

// The same shaped pen can occupy different travel or have no guide at all.
fn assert_same_line_geometry(
    actual: &lichtung_plot::TextMetrics,
    expected: &lichtung_plot::TextMetrics,
) {
    let ([a], [b]) = (actual.lines(), expected.lines()) else {
        panic!("expected two single-line placements");
    };
    assert_eq!(a.logical_bounds(), b.logical_bounds());
    assert_eq!(a.ink_bounds(), b.ink_bounds());
    assert_eq!(a.baseline().to_bits(), b.baseline().to_bits());
    assert_eq!(a.page_baseline(), b.page_baseline());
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
        text,
    )
    .transform(Transform2D::figure_px());
    let plot = drawing.add(path)?;
    let on_path = plot.render()?;
    let m = on_path.text_metrics(plot.element_ref(ElementQuery::root())?)?;
    assert_same_line_geometry(&m, &expected);
    assert!(expected.lines()[0].path().is_none());
    assert_eq!(m.lines()[0].path().unwrap(), m.path().unwrap());
    assert_eq!(m.page_ink_bounds(), expected.page_ink_bounds());
    assert_eq!(
        on_path.encode(Format::png())?,
        ordinary.encode(Format::png())?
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
    // Upright reading on the seam reverses the pen but not the guide.
    let plot = Plot::drawing().size(320, 240).add(
        Element::pathtext(Path2D::circle(155., 120., 50.)?, text)
            .transform(Transform2D::figure_px())
            .normal_offset(5.)?
            .align(PathAlign::Center)
            .at(2.)?
            .upright(true),
    )?;
    let layer = plot.element_ref(ElementQuery::root())?;
    let leaf = plot.element_ref(ElementQuery::children(&layer).role(ElementRole::PathText))?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&leaf)?;
    let path = metrics.path().unwrap();
    assert!(path.is_flipped());
    let point = |x: f64, y: f64| {
        let angle = (2. - (x + 3.)) / 55.;
        let r = 55. - y;
        (155. + r * angle.cos(), 120. + r * angle.sin())
    };
    let picks = |p| -> Result<bool> {
        Ok(frame
            .hit_test(p)?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)))
    };
    // 32px em gives thickness 2, centers -4 and +9.6, shifted up 2.
    for x in [-15., -1., 15.] {
        assert!(picks(point(x, -2.))? && picks(point(x, 11.6))?);
        assert!(!picks(point(x, -0.8))? && !picks(point(x, 10.4))?);
    }
    let half = metrics.lines()[0].advance() / 2.;
    assert!(!picks(point(-half - 0.5, -2.))? && !picks(point(half + 0.5, -2.))?);
    assert!(picks(point(half - 0.5, -2.))?);
    let replay = Plot::drawing()
        .size(320, 240)
        .add(out.drawn_element(&leaf)?)?
        .render()?;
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

    let tight = Element::pathtext(Path2D::circle(80., 80., 4.5)?, label(" ")?)
        .transform(Transform2D::figure_px());
    let err = drawing.add(tight)?.render().unwrap_err().to_string();
    assert!(
        err.contains("decoration") && err.contains("curvature"),
        "{err}"
    );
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
    let value = 36.;
    let (sy, sx) = angle(value).sin_cos();
    for (d, inside) in [(0.995, false), (1.005, true), (2.995, true), (3.005, false)] {
        let p = (
            328. - k * (value / 20.).ln() + d * sy,
            176. - 3. * (value - 20.) - d * sx,
        );
        assert_eq!(!frame.hit_test(p)?.is_empty(), inside, "x={value}, d={d}");
    }
    Ok(())
}

#[test]
fn log_bezier_bounds_the_source_including_unsampled_domain_excursions() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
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
    let drawing = plot.clone().add(item)?;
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
        .add(Element::pathtext(dip, "x"))?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("command 1") && err.contains("t=") && err.contains("domain"),
        "{err}"
    );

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
    let measure = |guide, offset| {
        path_metrics(
            &drawing.clone().add(
                Element::pathtext(guide, "A")
                    .align(PathAlign::Center)
                    .normal_offset(offset)?,
            )?,
        )
    };
    let start = Path2D::new().move_to(20., 0.)?;
    let direct = start.clone().line_to(200., 3.)?;
    let reference = measure(direct.clone(), 5.)?;
    // The velocity vanishes at 1/3. One control is outside the domain, the path isn't.
    let stop = start.clone().cubic_to(80., 1., -40., -1., 200., 3.)?;
    assert_eq!(measure(stop, 5.)?, reference);
    // A simple root retraces the projected curve with opposite normals.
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
fn axial_log_travel_uses_the_source_axis_and_the_final_page_normal() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    // The source affine swaps axes. Ten decades become one vertical line
    // after the page rotation; its offset is horizontal.
    let tf = Transform2D::data()
        .before(Affine2D::matrix(0., 1., 1., 0., 0., 0.)?)
        .after(Affine2D::matrix(0., 1., -1., 0., 260., 0.)?);
    let path = Path2D::from_points([(1., 1e-10), (1., 1.)], false)?;
    let plot = Plot::drawing()
        .size(400, 260)
        .x_scale(AxisScale::Log10)
        .x_limits(1e-10, 1.)
        .y_limits(0., 3.)
        .add(
            Element::pathtext(path, "A")
                .transform(tf)
                .align(PathAlign::Center)
                .normal_offset(5.)?,
        )?;
    let p = path_metrics(&plot)?;
    let (x, y) = p.page_samples()[1];
    assert!((p.length() - 400.).abs() < 1e-7);
    assert!((x - 260. / 3. - 5.).hypot(y - 200.) < 1e-7);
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
fn descending_log_line_keeps_the_small_break_crossing() -> Result<()> {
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
    let guide = Path2D::new().move_to(1., 1.)?.line_to(1e-10, 1.)?;
    let p = path_metrics(
        &panel.add(
            Element::pathtext(guide, "A")
                .part(1)
                .align(PathAlign::Center),
        )?,
    )?;
    assert!((p.length() - short).abs() < 1e-7);
    assert!((p.page_samples()[1].0 - 400. + short / 2.).abs() < 1e-7);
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
    // parameter. There is no retained interval at (4,4).
    for first in [
        Path2D::new()
            .move_to(3., 3.)?
            .cubic_to(6., 4., 0., 5., 12., 6.)?,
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
    let p = path_metrics(
        &panel
            .clone()
            .add(item(Text::from("X")).at(outer(4.))?.reverse(true))?,
    )?;
    assert!((p.length() - length).abs() < 1e-7);
    let (x, y) = p.page_samples()[1];
    assert!((x - 330.).hypot(y - 360.) < 2e-7);
    let (tx, ty) = p.tangent();
    let speed = 20_f64.hypot(k / 4.);
    assert!((tx + 20. / speed).hypot(ty + k / 4. / speed) < 1e-8);
    let text = Text::runs(vec![
        TextRun::from("      ").style(TextRunStyle::default().font_size(32.)?.underline(true))
    ]);
    for (label, why) in [
        (item(Text::from("X")).at(corner)?, "no unique"),
        (item(Text::from("X")).normal_offset(2.)?, "normal_offset"),
        (item(text).at(corner + 7.)?, "continuous decoration"),
    ] {
        let err = path_metrics(&panel.clone().add(label)?)
            .unwrap_err()
            .to_string();
        assert!(err.contains(why), "{err}");
    }
    Ok(())
}

#[test]
fn visible_only_log_inverts_the_clipped_centerline_before_offset() -> Result<()> {
    use kurbo::ParamCurve;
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
    let text = Text::runs(vec![
        TextRun::from("X").style(lichtung_plot::TextRunStyle::default().font_size(28.)?)
    ]);
    let pen = text.outline()?.to_kurbo();
    let item = Element::pathtext(path, text)
        .transform(transform)
        .align(PathAlign::Center);
    assert!(path_metrics(&panel.clone().add(item.clone())?)
        .unwrap_err()
        .to_string()
        .contains("unbounded"));
    let k = 100. / 2_f64.ln();
    let primitive = |u| log_line_primitive(u, k, 10.);
    let angle = |u: f64| (-10_f64).atan2(-k / u);
    let length = |u| primitive(32.) - primitive(u) + 6. * (angle(u) - angle(32.));
    let label = item
        .visible_only(true)
        .reverse(true)
        .normal_offset(6.)?
        .at(length(8.))?;
    let plot = panel.add_named(label.bend(true), "log")?;
    let id = plot.element_ref("log")?;
    let out = plot.render()?;
    let metrics = out.text_metrics(&id)?;
    let path = metrics.path().unwrap();
    assert!((path.length() - length(2.)).abs() < 1e-7);
    let (ty, tx) = angle(8.).sin_cos();
    let (x, y) = path.page_samples()[1];
    assert!((x - 200. + 6. * ty).hypot(y - 280. - 6. * tx) < 2e-7);
    // The reversed pen follows Q even inside a single glyph. The
    // projected chord and the rigid midpoint frame both miss its edges.
    let bent = out.text_outline(&id)?.to_kurbo();
    let start = length(8.) - metrics.lines()[0].advance() / 2.;
    for edge in pen.segments() {
        let point = edge.eval(0.5);
        let (mut lo, mut hi) = (2_f64, 32.);
        for _ in 0..52 {
            let u = lo.midpoint(hi);
            if length(u) > start + point.x {
                lo = u;
            } else {
                hi = u;
            }
        }
        let (ty, tx) = angle(lo).sin_cos();
        let offset = 6. - point.y;
        let target = (
            500. - 100. * lo.log2() - offset * ty,
            360. - 10. * lo + offset * tx,
        );
        assert!(ink::distance(&bent, target) < 1e-5);
    }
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
fn unused_tail_does_not_need_a_panel_intersection() -> Result<()> {
    use lichtung_plot::coordinates::AxisScale;
    let tf = Transform2D::data().after(Affine2D::matrix(1., 0., 2., 1., -400., 0.)?);
    // Two regular horizontals followed by the unresolved contact above.
    let path = Path2D::from_points([(1., 0.8), (1.12, 0.8)], false)?
        .move_to(1., 0.5)?
        .line_to(1.5, 0.5)?
        .move_to(0.5, 0.5)?
        .line_to(1.5, 1.5)?;
    let panel = Plot::drawing()
        .size(400, 400)
        .x_limits(1., std::f64::consts::E)
        .y_limits(0., 2.)
        .x_scale(AxisScale::log(std::f64::consts::E)?)
        .add_named(Element::path(path).transform(tf), "road")?;
    let road = panel.element_ref("road")?;
    let item = Element::pathtext(&road, "A WWWWWWW")
        .visible_only(true)
        .continue_parts(true)
        .gap(2.)?;
    let err = panel
        .clone()
        .add(item.clone().part(2))?
        .render()
        .unwrap_err()
        .to_string();
    assert!(err.contains("mixed viewport"), "{err}");
    // A full label triggers projection first. The two visible paragraphs
    // stop on different parts and use different signed parallels.
    let short = Element::pathtext(&road, "A")
        .visible_only(true)
        .continue_parts(true)
        .normal_offset(-5.)?
        .gap(1.)?;
    let p = panel
        .add(Element::pathtext(&road, "B").gap(1.)?)?
        .add_named(short, "short")?
        .add_named(item.normal_offset(5.)?, "flow")?;
    let out = p.render()?;
    let short = out.text_metrics(p.element_ref("short")?)?;
    let flow = out.text_metrics(p.element_ref("flow")?)?;
    assert_eq!(flow.line_count(), 2);
    let y = short.path().unwrap().page_samples()[1].1;
    assert!((y - flow.lines()[0].path().unwrap().page_samples()[1].1 - 10.).abs() < 1e-6);
    Ok(())
}
