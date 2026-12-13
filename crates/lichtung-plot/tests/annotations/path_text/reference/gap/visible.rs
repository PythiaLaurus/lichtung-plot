//! Panel runs, full placement parts and real pen-downs have separate ordinals.
use super::{dash, distance, stroke};
use kurbo::{PathEl, Point};
use lichtung_plot::{
    coordinates::{Affine2D, AxisInterval, AxisRef, AxisScale, DataClip, Transform2D},
    elements::{GuideRangeEffect, Path2D},
    style::{LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn reentries_and_a_full_label_reserve_only_their_own_pass() -> Result<()> {
    let path = Path2D::from_points(
        [
            (-30., 50.),
            (350., 50.),
            (-30., 50.),
            (-30., 100.),
            (350., 100.),
        ],
        false,
    )?;
    let plot = Plot::drawing().size(320, 180).add_named(
        Element::path(path).transform(Transform2D::figure_px()),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let label = Element::pathtext(&road, " ").align(PathAlign::End);
    let first = label.clone().visible_only(true).gap(f64::MAX)?;
    let last = label
        .clone()
        .visible_only(true)
        .part(2)
        .reverse(true)
        .at(60.)?
        .gap(10.)?;
    // The second visit runs right to left; the full label's origin is
    // still the first MoveTo, including 30 px outside on each end.
    let full = label.at(500.)?.gap(5.)?;
    for reverse in [true, false] {
        let mut items = [full.clone(), first.clone(), last.clone()];
        if reverse {
            items.reverse();
        }
        let mut plot = plot.clone();
        for label in items {
            plot = plot.add(label)?;
        }
        let ink = stroke(&plot.render()?)?;
        let moves = ink
            .iter()
            .enumerate()
            .filter_map(|(i, cmd)| matches!(cmd, PathEl::MoveTo(_)).then_some(i))
            .collect::<Vec<_>>();
        assert_eq!(moves, [0, 2, 5, 9]);
        let xs = ink
            .iter()
            .map(|cmd| cmd.end_point().unwrap().x)
            .collect::<Vec<_>>();
        for (i, x) in [
            (0, -30.),
            (1, 0.),
            (2, 320.),
            (3, 350.),
            (5, 225.),
            (6, -30.),
            (7, -30.),
            (8, 250.),
            (10, 350.),
        ] {
            assert!((xs[i] - x).abs() < 1e-7, "{ink:?}");
        }
        assert!(xs[4] > 235. && xs[9] > 270.);
    }
    Ok(())
}

#[test]
fn reversed_visible_arc_wraps_the_ink_seam_but_not_the_panel_ends() -> Result<()> {
    let plot = Plot::drawing().size(320, 200).add_named(
        Element::path(Path2D::circle(0., 100., 80.)?)
            .transform(Transform2D::figure_px())
            .no_fill()
            .stroke(Stroke::new(Color::rgb(0, 0, 0), 4.)?),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let label = Element::pathtext(&road, "  ")
        .visible_only(true)
        .align(PathAlign::Center)
        .reverse(true)
        .normal_offset(6.)?;
    let plain = plot.clone().add_named(label.clone(), "label")?;
    let before = plain.render()?;
    let metrics = before.text_metrics(plain.element_ref("label")?)?;
    let m = metrics.path().unwrap();
    assert!(!m.is_closed() && (m.length() - 74. * std::f64::consts::PI).abs() < 1e-6);
    for pad in [12., f64::MAX] {
        let plot = plot.clone().add_named(label.clone().gap(pad)?, "label")?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        assert_eq!(metrics, out.text_metrics(plot.element_ref("label")?)?);
        let ink = stroke(out)?;
        let angle = ((m.interval().1 - m.interval().0) * 0.5 + pad).min(m.length() / 2.) / 74.;
        let (y, x) = angle.sin_cos();
        let point = |sign: f64| Point::new(80. * x, 100. + sign * 80. * y);
        assert!(ink.elements()[0].end_point().unwrap().distance(point(1.)) < 2e-6);
        assert!(
            ink.elements()
                .last()
                .unwrap()
                .end_point()
                .unwrap()
                .distance(point(-1.))
                < 2e-6
        );
        assert!(distance(&ink, (-80., 100.)) < 0.05);
        assert!(frame.hit_test((80., 100.))?.is_empty());
    }
    Ok(())
}

#[test]
fn visible_logit_break_cuts_the_original_mesh_and_can_hide_infinite_ends() -> Result<()> {
    let path = Path2D::from_points([(0., 0.), (1., 1.)], false)?;
    let plot = Plot::drawing()
        .size(400, 300)
        .axes([AxisRef::Y])?
        .x_limits(0.2, 0.8)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Logit)
        .x_breaks([AxisInterval::open(0.4, 0.6)?])?
        .add_named(
            Element::path(path)
                .clip(DataClip::Visible)
                .range_effect(GuideRangeEffect::Exclude),
            "road",
        )?;
    let road = plot.element_ref("road")?;
    let extract = |out: &lichtung_plot::Output| {
        stroke(
            &Plot::drawing()
                .size(400, 300)
                .add(out.drawn_element(&road)?)?
                .render()?,
        )
    };
    let original = extract(&plot.render()?)?;
    let label = Element::pathtext(&road, "    ")
        .part(0)
        .align(PathAlign::Center);
    assert!(plot
        .clone()
        .add(label.clone().gap(1.)?)?
        .render()
        .unwrap_err()
        .to_string()
        .contains("unbounded"));
    let label = label.visible_only(true);
    let plain = plot.clone().add_named(label.clone(), "label")?;
    let wide = plot.clone().add(label.clone().gap(f64::MAX)?)?.render()?;
    let shortened = extract(&wide)?;
    let area = wide
        .layout_report()?
        .rect(&lichtung_plot::layout::RectRef::plot_area(
            lichtung_plot::layout::PanelPath::root(),
        ))?;
    assert!(area.left() > 10.);
    assert!(shortened.elements()[0].end_point().unwrap().x.abs() < 2e-6);
    let next = shortened.elements()[1..]
        .iter()
        .position(|e| matches!(e, PathEl::MoveTo(_)))
        .unwrap();
    assert!((shortened.elements()[next].end_point().unwrap().x - area.left()).abs() < 2e-6);
    let plot = plot.add_named(label.gap(0.)?, "label")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    assert_eq!(
        metrics,
        plain.render()?.text_metrics(plain.element_ref("label")?)?
    );
    let [a, mid, b] = metrics.path().unwrap().page_samples().map(Point::from);
    let cut = extract(out)?;
    let i = cut
        .elements()
        .iter()
        .enumerate()
        .find_map(|(i, e)| (i > 0 && matches!(e, PathEl::MoveTo(_))).then_some(i))
        .unwrap();
    assert!(cut.elements()[i - 1].end_point().unwrap().distance(a) < 2e-6);
    assert!(cut.elements()[i].end_point().unwrap().distance(b) < 2e-6);
    assert_eq!(&cut.elements()[..i - 1], &original.elements()[..i - 1]);
    assert!(original.elements().ends_with(&cut.elements()[i + 1..]));
    assert!(frame.hit_test((mid.x, mid.y))?.is_empty());
    Ok(())
}

#[test]
fn local_selection_does_not_ask_a_hidden_stationary_prefix_for_a_tangent() -> Result<()> {
    // Repeated start control has zero projected velocity at the start
    // of this same command. Its panel restriction is regular.
    let path = Path2D::new()
        .move_to(1., 1.)?
        .cubic_to(1., 1., 2., 4., 4., 5.)?
        .line_to(8., 5.)?;
    let tf = Transform2D::data().after(Affine2D::translate(-100., 0.)?);
    for dashed in [false, true] {
        let mut pen = Stroke::new(Color::rgb(0, 0, 0), 3.)?;
        if dashed {
            pen = pen.pattern(LinePattern::dashes([15., 5.], 3.)?);
        }
        let plot = Plot::drawing()
            .size(400, 200)
            .x_limits(1., 8.)
            .y_limits(0., 6.)
            .x_scale(AxisScale::Log10)
            .add_named(
                Element::path(path.clone())
                    .transform(tf.clone())
                    .stroke(pen),
                "road",
            )?;
        let road = plot.element_ref("road")?;
        let original = plot.render()?;
        let label = Element::pathtext(&road, "  ")
            .visible_only(true)
            .align(PathAlign::Center)
            .at(60.)?;
        let plot = plot.add_named(label.gap(10.)?, "label")?;
        let out = plot.render()?;
        let ink = stroke(&out)?;
        let samples = out
            .text_metrics(plot.element_ref("label")?)?
            .path()
            .unwrap()
            .page_samples();
        if dashed {
            assert_eq!(ink, stroke(&original)?);
            let before = dash::png(&original, 800)?;
            let after = dash::png(&out, 800)?;
            for y in 0..after.height() {
                for x in 400..after.width() {
                    assert_eq!(after.pixel(x, y), before.pixel(x, y));
                }
            }
            let replay = Plot::drawing()
                .size(400, 200)
                .add(out.drawn_element(&road)?)?
                .render()?;
            assert_eq!(after.data(), dash::png(&replay, 800)?.data());
        } else {
            assert!(distance(&ink, samples[1]) > 10.);
        }
    }
    Ok(())
}

#[test]
fn one_offset_key_cannot_alias_full_and_clipped_travel() -> Result<()> {
    let path = Path2D::from_points([(-40., 70.), (360., 70.)], false)?;
    let plot = Plot::drawing().size(320, 160).add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .stroke(
                Stroke::new(Color::rgb(0, 0, 0), 3.)?.pattern(LinePattern::dashes([15., 5.], 0.)?),
            ),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let label = Element::pathtext(&road, " ")
        .normal_offset(6.)?
        .align(PathAlign::End);
    let plot = plot
        .add_named(label.clone().at(84.)?.gap(3.)?, "full")?
        .add_named(label.visible_only(true).at(48.)?.gap(4.)?, "visible")?;
    let out = plot.render()?;
    for (name, length) in [("full", 400.), ("visible", 320.)] {
        let m = out.text_metrics(plot.element_ref(name)?)?;
        assert!((m.path().unwrap().length() - length).abs() < 1e-7);
    }
    let (_, array, phase) = dash::pattern(&out)?;
    let mut cursor = -phase;
    let mut windows = Vec::new();
    for pair in array.chunks_exact(2) {
        if pair[0] > 0. {
            windows.push((cursor, cursor + pair[0]));
        }
        cursor += pair[0] + pair[1];
    }
    // Both cuts overlap. The visible end is at pen station 40+48+4.
    assert!(
        windows.contains(&(92., 95.)) && windows.contains(&(100., 115.)),
        "{windows:?}"
    );
    assert!(!windows.iter().any(|&(a, b)| a < 92. && b > 80.));
    Ok(())
}

#[test]
fn visible_symlog_cuts_use_the_incident_cell_inside_a_mixed_row() -> Result<()> {
    // One command has three smooth cells. The panel removes both
    // extreme tails, leaving both threshold crossings in this part.
    let tf = Transform2D::data().after(Affine2D::matrix(1., 0., -0.25, 1., 40., 0.)?);
    let plot = Plot::drawing()
        .size(500, 320)
        .x_limits(-8., 8.)
        .y_limits(-8., 8.)
        .x_scale(AxisScale::symlog(2., 1.5, 2.)?)
        .add_named(
            Element::path(Path2D::from_points([(-8., -8.), (8., 8.)], false)?).transform(tf),
            "road",
        )?;
    let road = plot.element_ref("road")?;
    let original = stroke(&plot.render()?)?;
    let label = Element::pathtext(&road, "   ")
        .visible_only(true)
        .align(PathAlign::Center)
        .at(45.)?;
    let plot = plot.add_named(label.gap(0.)?, "label")?;
    let out = plot.render()?;
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    let [left, _, right] = metrics.path().unwrap().page_samples().map(Point::from);
    let ink = stroke(&out)?;
    let split = ink.elements()[1..]
        .iter()
        .position(|el| matches!(el, PathEl::MoveTo(_)))
        .unwrap()
        + 1;
    assert!(
        ink.elements()[split - 1]
            .end_point()
            .unwrap()
            .distance(left)
            < 2e-6
    );
    assert!(ink.elements()[split].end_point().unwrap().distance(right) < 2e-6);
    let kept = original
        .iter()
        .filter_map(|el| el.end_point())
        .filter(|p| p.x < left.x || p.x > right.x)
        .collect::<Vec<_>>();
    let actual = ink
        .iter()
        .filter_map(|el| el.end_point())
        .filter(|p| p.distance(left) > 2e-6 && p.distance(right) > 2e-6)
        .collect::<Vec<_>>();
    assert_eq!(actual, kept);
    Ok(())
}
