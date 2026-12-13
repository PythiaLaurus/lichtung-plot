//! Full placement stations and finite paint windows are different domains.
use super::super::super::log_line_primitive;
use super::{dash, stroke};
use kurbo::{PathEl, Point};
use lichtung_plot::{
    coordinates::{
        Affine2D, AxisInterval, AxisRef, AxisScale, AxisSide, SecondaryAxis, Transform2D,
        UnitTransform,
    },
    elements::{ElementEdit, ElementQuery, GuideRangeEffect, Path2D},
    style::{LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn a_log_line_keeps_its_unshifted_dash_stations_and_native_knots() -> Result<()> {
    // Integrate the oblique line on the projected log branch. Reverse
    // travel makes a positive normal_offset negative in the source frame.
    let k = 320. / 4_f64.ln();
    let p = |x| log_line_primitive(x, k, 3.) - log_line_primitive(20., k, 3.);
    let angle = |x: f64| (-3_f64).atan2(k / x);
    let q = |x| p(x) - 6. * (angle(x) - angle(20.));
    let point = |x: f64| (k * (x / 20.).ln(), 180. - 3. * (x - 20.));
    for dashed in [false, true] {
        let mut pen = Stroke::new(Color::rgb(0, 0, 0), 4.)?;
        if dashed {
            pen = pen.pattern(LinePattern::dashes([15., 5.], 0.)?);
        }
        let plot = Plot::drawing()
            .size(320, 180)
            .x_limits(20., 80.)
            .y_limits(0., 1.)
            .x_scale(AxisScale::Log10)
            .add_named(
                Element::path(Path2D::from_points([(20., 0.), (80., 1.)], false)?).stroke(pen),
                "road",
            )?;
        let road = plot.element_ref("road")?;
        let label = Element::pathtext(&road, "  ")
            .align(PathAlign::End)
            .reverse(true)
            .upright(true)
            .normal_offset(6.)?
            .at(q(80.) - q(40.) - 12.)?;
        let plain = plot.clone().add_named(label.clone(), "label")?;
        let before = plain.render()?;
        let plot = plot.add_named(label.gap(12.)?, "label")?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let metrics = out.text_metrics(plot.element_ref("label")?)?;
        assert_eq!(metrics, before.text_metrics(plain.element_ref("label")?)?);
        assert!((metrics.path().unwrap().length() - q(80.)).abs() < 1e-6);
        let original = stroke(&before)?;
        let cut = stroke(out)?;
        if dashed {
            assert_eq!(cut, original);
            let (_, array, phase) = dash::pattern(out)?;
            let mut station = -phase;
            let mut ends = Vec::new();
            for pair in array.chunks_exact(2) {
                if pair[0] > 0. {
                    ends.push(station + pair[0]);
                }
                station += pair[0] + pair[1];
            }
            assert!(ends.iter().any(|s| (s - p(40.)).abs() < 2e-6), "{ends:?}");
            assert!(ends.contains(&235.));
            // A translucent pen needs an actual outline. The label
            // still measures Q, but the dash ends are on device chords.
            let leaf = plot.element_ref(ElementQuery::children(&road))?;
            let translucent = plot
                .clone()
                .edit_elements(
                    [leaf],
                    [ElementEdit::stroke(
                        Stroke::new(Color::rgba(0, 0, 0, 0.5)?, 4.)?
                            .pattern(LinePattern::dashes([15., 5.], 0.)?),
                    )],
                )?
                .render_for_picking()?;
            check_chord_positions(&original, &translucent)?;
            let uncut = dash::png(&before, 640)?;
            let after = dash::png(out, 640)?;
            for y in 0..after.height() {
                for x in 400..after.width() {
                    assert_eq!(uncut.pixel(x, y), after.pixel(x, y), "{x},{y}");
                }
            }
        } else {
            let next = cut
                .elements()
                .iter()
                .rposition(|el| matches!(el, PathEl::MoveTo(_)))
                .unwrap();
            assert!(next > 3);
            let left = cut.elements()[next - 1].end_point().unwrap();
            assert!(left.distance(Point::from(point(40.))) < 2e-6, "{left:?}");
            assert_eq!(
                &cut.elements()[..next - 1],
                &original.elements()[..next - 1]
            );
            assert!(original.elements().ends_with(&cut.elements()[next + 1..]));
        }
        assert!(frame.hit_test(point(42.))?.is_empty());
        let replay = Plot::drawing()
            .size(320, 180)
            .add(out.drawn_element(&road)?)?
            .render()?;
        assert_eq!(dash::png(&replay, 320)?.data(), dash::png(out, 320)?.data());
    }
    Ok(())
}

fn check_chord_positions(
    original: &kurbo::BezPath,
    frame: &lichtung_plot::elements::PickFrame,
) -> Result<()> {
    let mut distance = 0.;
    let mut boundaries = Vec::new();
    for seg in original.segments() {
        let kurbo::PathSeg::Line(line) = seg else {
            unreachable!()
        };
        let delta = line.p1 - line.p0;
        let length = delta.hypot();
        // y is affine in the source parameter. The first cut at
        // source x=40 has y=120 on the original, uncut chord.
        if line.p0.y >= 120. && line.p1.y < 120. {
            boundaries.push((
                line.p0 + delta * ((120. - line.p0.y) / delta.y),
                delta.normalize(),
            ));
        }
        if distance <= 235. && distance + length > 235. {
            boundaries.push((
                line.p0 + delta.normalize() * (235. - distance),
                delta.normalize(),
            ));
        }
        distance += length;
    }
    assert_eq!(boundaries.len(), 2);
    for (pt, tangent) in boundaries {
        assert!(!frame.hit_test((pt - tangent * 0.0001).into())?.is_empty());
        assert!(frame.hit_test((pt + tangent * 0.0001).into())?.is_empty());
    }
    Ok(())
}

#[test]
fn hidden_logit_pole_on_a_reciprocal_axis_keeps_its_part_number() -> Result<()> {
    let path = Path2D::new()
        .move_to(1., 0.2)?
        .line_to(1.01, 0.2)?
        .move_to(-2., 0.5)?
        .line_to(10., 0.5)?;
    let tf = Transform2D::data().x_axis(AxisRef::secondary(AxisSide::Top, 0));
    let plot = Plot::drawing()
        .size(400, 240)
        .x_limits(0.2, 0.8)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Logit)
        .x_reversed(true)
        .x_breaks([AxisInterval::open(0.4, 0.5)?])?
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Top, UnitTransform::reciprocal(1.)?)?.visible(false),
        )?
        .add_named(
            Element::path(path)
                .range_effect(GuideRangeEffect::Exclude)
                .transform(tf),
            "road",
        )?;
    let road = plot.element_ref("road")?;
    let label = Element::pathtext(&road, " ")
        .align(PathAlign::End)
        .at(60.)?;
    // Both unbounded arms are numbered, even though the first produces
    // no ink at all and the second is truncated by the figure.
    for part in [0, 1] {
        let err = plot
            .clone()
            .add(label.clone().part(part).gap(8.)?)?
            .render()
            .unwrap_err()
            .to_string();
        assert!(
            err.contains(&format!("source contour {part}"))
                && err.contains("unbounded logit")
                && err.contains("x=1 at t="),
            "{err}"
        );
    }
    let label = label.part(2);
    let plain = plot.clone().add_named(label.clone(), "label")?;
    let before = plain.render()?;
    let plot = plot.add_named(label.gap(8.)?, "label")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    assert_eq!(metrics, before.text_metrics(plain.element_ref("label")?)?);
    let m = metrics.path().unwrap();
    assert_eq!((m.part(), m.source_contour()), (2, 1));
    let original = stroke(&before)?;
    let ink = stroke(out)?;
    assert_eq!(&ink.elements()[..2], &original.elements()[..2]);
    let (a, _) = m.interval();
    let [.., PathEl::MoveTo(start), PathEl::LineTo(left), PathEl::MoveTo(right), PathEl::LineTo(end)] =
        ink.elements()
    else {
        panic!("{ink:?}")
    };
    // A CSS line through a nonlinear scale has nonuniform source speed.
    assert!((left.x - start.x - (a - 8.)).abs() < 2e-6 && (right.x - start.x - 68.).abs() < 2e-6);
    assert!((end.x - start.x - m.length()).abs() < 2e-6 && end.x > 400.);
    assert!(frame.hit_test((start.x + 60., start.y))?.is_empty());
    assert!(!frame.hit_test((start.x + 75., start.y))?.is_empty());
    Ok(())
}

#[test]
fn several_painted_fragments_of_one_infinite_arm_are_not_label_parts() -> Result<()> {
    let path = Path2D::new()
        .move_to(0., 0.1)?
        .quad_to(0.5, 2.3, 1., 0.1)?
        .move_to(0.7, 0.35)?
        .extend_path(&Path2D::circle(0.5, 0.35, 0.2)?);
    let tf = Transform2D::data().after(Affine2D::matrix(1., 0., 0.05, 1., 0., 0.)?);
    let plot = Plot::drawing()
        .size(400, 240)
        .x_limits(0.1, 0.9)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Logit)
        .add_named(
            Element::path(path)
                .transform(tf)
                .range_effect(GuideRangeEffect::Exclude)
                .no_fill()
                .stroke(Stroke::new(Color::rgb(0, 0, 0), 3.)?),
            "road",
        )?;
    let road = plot.element_ref("road")?;
    let original = stroke(&plot.render()?)?;
    let moves: Vec<_> = original
        .iter()
        .enumerate()
        .filter_map(|(i, e)| matches!(e, PathEl::MoveTo(_)).then_some(i))
        .collect();
    assert_eq!(moves.len(), 3);
    let label = Element::pathtext(&road, "   ")
        .part(1)
        .align(PathAlign::Center)
        .at(2.)?;
    let plain = plot.clone().add_named(label.clone(), "label")?;
    let plot = plot.add_named(label.gap(0.)?, "label")?;
    let out = plot.render()?;
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    assert_eq!(
        metrics,
        plain.render()?.text_metrics(plain.element_ref("label")?)?
    );
    let m = metrics.path().unwrap();
    assert!(m.is_closed() && m.interval().0 < 0. && m.source_contour() == 1);
    let cut = stroke(&out)?;
    assert_eq!(
        &cut.elements()[..moves[2]],
        &original.elements()[..moves[2]]
    );
    let [a, _, b] = m.page_samples().map(Point::from);
    assert!(cut.elements()[moves[2]].end_point().unwrap().distance(b) < 2e-6);
    assert!(
        cut.elements()
            .last()
            .unwrap()
            .end_point()
            .unwrap()
            .distance(a)
            < 2e-6
    );
    Ok(())
}

#[test]
fn unbroken_symlog_preserves_empty_contours_and_one_sided_cells() -> Result<()> {
    let tf = Transform2D::data().x_axis(AxisRef::secondary(AxisSide::Top, 0));
    let path = Path2D::new()
        .move_to(14., 0.)?
        .move_to(38., -8.)?
        .line_to(-10., 8.)?;
    let plot = Plot::drawing()
        .size(500, 320)
        .x_limits(-8., 8.)
        .y_limits(-8., 8.)
        .x_scale(AxisScale::symlog(2., 1.5, 2.)?)
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Top, UnitTransform::affine(-3., 14.)?)?
                .visible(false),
        )?
        .add_named(
            Element::path(path)
                .range_effect(GuideRangeEffect::Exclude)
                .transform(tf),
            "road",
        )?;
    let road = plot.element_ref("road")?;
    let label = Element::pathtext(&road, " ").align(PathAlign::Center);
    assert!(plot
        .clone()
        .add(label.clone().gap(2.)?)?
        .render()
        .is_err_and(|e| e.to_string().contains("tangent")));
    let label = label.part(1);
    let plain = plot.clone().add_named(label.clone(), "label")?;
    let before = plain.render()?;
    let plot = plot.add_named(label.gap(110.)?, "label")?;
    let out = plot.render()?;
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    assert_eq!(metrics, before.text_metrics(plain.element_ref("label")?)?);
    let m = metrics.path().unwrap();
    assert_eq!((m.part(), m.source_contour()), (1, 1));
    let ink = stroke(&out)?;
    assert_eq!(
        ink.iter()
            .filter(|e| matches!(e, PathEl::MoveTo(_)))
            .count(),
        2
    );
    assert!(super::distance(&ink, m.page_samples()[1]) > 90.);
    Ok(())
}
