//! The first encounter numbers the run. Only a real MoveTo resets travel.
use super::{curves::filled, dash, stroke};
use kurbo::{PathEl, Point};
use lichtung_plot::{
    coordinates::{AxisInterval, AxisRef, AxisSide, DataClip, SecondaryAxis, Transform2D},
    elements::Path2D,
    layout::{PanelPath, RectRef},
    style::{ArrowEnds, ArrowHead, ArrowStyle, LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn interleaved_breaks_remove_only_the_selected_run_on_either_axis_binding() -> Result<()> {
    let path = Path2D::new()
        .move_to(2.2, 1.)?
        .line_to(2.7, 2.)? // wholly hidden
        .move_to(1., 1.)? // empty
        .move_to(0., 0.)?
        .line_to(10., 10.)?
        // Unselected cusp: valid ink, not a regular offset baseline.
        .move_to(8., 2.)?
        .cubic_to(9., 3., 9., 2., 8., 3.)?;
    for secondary in [false, true] {
        let breaks = [AxisInterval::open(2., 3.)?, AxisInterval::open(7., 8.)?];
        let base = Plot::drawing()
            .size(400, 400)
            .y_limits(0., 10.)
            .y_breaks([AxisInterval::open(4., 6.)?])?
            .y_reversed(true);
        let (plot, tf) = if secondary {
            let axis = SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 10.)?
                .breaks(breaks)?
                .visible(false);
            (
                base.x_limits(0., 1.).secondary_axis(axis)?,
                Transform2D::data().x_axis(AxisRef::secondary(AxisSide::Top, 0)),
            )
        } else {
            (
                base.x_limits(0., 10.).x_breaks(breaks)?,
                Transform2D::data(),
            )
        };
        let road = Element::path(path.clone())
            .transform(tf)
            .fill_paint(Color::rgb(40, 180, 30))
            .arrow(ArrowStyle::new(
                ArrowHead::Filled,
                ArrowEnds::Both,
                10.,
                8.,
            )?)
            .clip(
                DataClip::path(Path2D::rect(0., 0., 400., 360.)?)?
                    .transform(Transform2D::figure_px())?,
            );
        let plot = plot.add_named(road, "road")?;
        let road = plot.element_ref("road")?;
        let label = Element::pathtext(&road, "  ")
            .part(1)
            .reverse(true)
            .upright(true)
            .normal_offset(7.)?
            .align(PathAlign::Center);
        let plain = plot.clone().add_named(label.clone(), "label")?;
        let before = plain.render()?;
        let plot = plot.add_named(label.gap(f64::MAX)?, "label")?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let m = out.text_metrics(plot.element_ref("label")?)?;
        assert_eq!(m, before.text_metrics(plain.element_ref("label")?)?);
        let m = m.path().unwrap();
        assert_eq!((m.part(), m.source_contour()), (1, 2));
        let rect = out
            .layout_report()?
            .rect(&RectRef::plot_area(PanelPath::root()))?;
        let point = |x, y| {
            (
                rect.left() + rect.width() * x,
                rect.top() + rect.height() * y,
            )
        };
        assert!((m.length() - (0.115 * rect.width()).hypot(0.12 * rect.height())).abs() < 1e-7);
        let original = stroke(&before)?;
        let mut expected = original.elements().to_vec();
        expected.drain(2..4);
        assert!(matches!(expected.last(), Some(PathEl::CurveTo(..))));
        assert_eq!(stroke(out)?.elements(), expected);
        assert!(frame.hit_test(point(0.3275, 0.42))?.is_empty());
        assert!(!frame.hit_test(point(0.6725, 0.58))?.is_empty());
        assert!(frame.hit_test(point(0.9425, 0.94))?.is_empty());
        let fills = filled(out)?;
        assert_eq!(fills, filled(&before)?);
        assert_eq!(fills.len(), 3);
        let replay = Plot::drawing()
            .size(400, 400)
            .add(out.drawn_element(&road)?)?
            .render()?;
        assert_eq!(dash::png(out, 400)?.data(), dash::png(&replay, 400)?.data());
    }
    Ok(())
}

#[test]
fn a_cut_loop_turns_through_its_seam_and_restarts_dashes_only_at_reentry() -> Result<()> {
    let rect = Path2D::new()
        .move_to(1., 1.)?
        .line_to(1., 4.)?
        .line_to(9., 4.)?
        .line_to(9., 1.)?
        .close();
    let plot = Plot::drawing()
        .size(400, 240)
        .x_limits(0., 10.)
        .y_limits(0., 5.)
        .x_breaks([AxisInterval::open(4., 6.)?])?
        .add_named(
            Element::path(rect).no_fill().stroke(
                Stroke::new(Color::rgb(0, 0, 0), 6.)?.pattern(LinePattern::dashes([10., 10.], 3.)?),
            ),
            "rect",
        )?;
    let road = plot.element_ref("rect")?;
    let plain = plot.render()?;
    // Part 0 runs left from (192,192), through the original seam at
    // station 144, then up and right. Part 1 starts anew at (208,48).
    let plot = plot.add_named(
        Element::pathtext(&road, " ")
            .align(PathAlign::End)
            .at(50.)?
            .gap(12.)?,
        "label",
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    let m = metrics.path().unwrap();
    assert!(!m.is_closed() && (m.length() - 432.).abs() < 1e-7);
    for (point, hit) in [
        ((150., 192.), false),
        ((110., 192.), true),
        ((48., 184.), false),
        ((48., 174.), true),
        ((210., 48.), true),
        ((220., 48.), false),
    ] {
        assert_eq!(!frame.hit_test(point)?.is_empty(), hit, "{point:?}");
    }
    let before = dash::png(&plain, 800)?;
    let after = dash::png(out, 800)?;
    assert_ne!(before.pixel(300, 384), after.pixel(300, 384));
    for y in 0..after.height() {
        for x in 0..after.width() {
            if !(250..350).contains(&x) || y < 370 {
                assert_eq!(before.pixel(x, y), after.pixel(x, y), "{x},{y}");
            }
        }
    }
    Ok(())
}

#[test]
fn cut_ellipse_uses_offset_travel_but_keeps_the_native_chord_knots() -> Result<()> {
    let ring = Element::path(Path2D::circle(5., 5., 3.)?)
        .no_fill()
        .stroke(Stroke::new(Color::rgb(0, 0, 0), 3.)?);
    let plot = Plot::drawing()
        .size(400, 240)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .x_breaks([AxisInterval::open(4., 6.)?])?;
    let dashed = plot.clone().add_named(
        ring.clone().stroke(
            Stroke::new(Color::rgb(0, 0, 0), 3.)?.pattern(LinePattern::dashes([10., 10.], 3.)?),
        ),
        "ring",
    )?;
    let plot = plot.add_named(ring, "ring")?;
    let road = plot.element_ref("ring")?;
    let label = Element::pathtext(&road, "   ")
        .align(PathAlign::End)
        .at(lichtung_plot::text::PathStation::Fraction(0.5))?
        .reverse(true)
        .normal_offset(-12.)?;
    let plain = plot.clone().add_named(label.clone(), "label")?;
    let before = plain.render()?;
    // On the right branch P=(160+144 cos u,120-72 sin u). The pad
    // covers 0.7 radians on its inward parallel, ending on the tail.
    let pad = 1.44 * 41.707_470_101_36 - 12. * (2. * 0.7_f64.tan()).atan();
    let plot = plot.add_named(label.gap(pad)?, "label")?;
    let out = plot.render()?;
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    assert_eq!(metrics, before.text_metrics(plain.element_ref("label")?)?);
    assert!(!metrics.path().unwrap().is_closed());
    let original = stroke(&before)?;
    let cut = stroke(&out)?;
    let moves: Vec<_> = cut
        .iter()
        .enumerate()
        .filter_map(|(i, e)| matches!(e, PathEl::MoveTo(_)).then_some(i))
        .collect();
    assert_eq!(moves.len(), 3);
    let end = moves[1] - 1;
    let expected = Point::new(160. + 144. * 0.7_f64.cos(), 120. + 72. * 0.7_f64.sin());
    assert!(cut.elements()[end].end_point().unwrap().distance(expected) < 2e-6);
    assert!(end > 3);
    assert_eq!(&cut.elements()[..end], &original.elements()[..end]);
    assert!(original
        .elements()
        .ends_with(&cut.elements()[moves[1] + 1..]));

    // An arc painted as lines is still a curve: keep the entire original
    // run for the dash operand, including the prefix under the reservation.
    let label = Element::pathtext(dashed.element_ref("ring")?, " ")
        .align(PathAlign::End)
        .at(35.)?
        .gap(10.)?;
    let out = dashed.add(label)?.render()?;
    let first_run = stroke(&out)?;
    assert!(original.elements().starts_with(first_run.elements()));
    assert!(matches!(
        original.elements()[first_run.elements().len()],
        PathEl::MoveTo(_)
    ));
    let (_, array, phase) = dash::pattern(&out)?;
    let mut s = -phase;
    for pair in array.chunks_exact(2) {
        if pair[0] > 0. {
            assert!(s + pair[0] <= 25. || s >= 45.);
        }
        s += pair[0] + pair[1];
    }
    assert!(s > 200.);
    Ok(())
}

#[test]
fn adjacent_crossings_keep_a_short_part_before_the_restricted_quadratic() -> Result<()> {
    // The first cubic has distinct x/y crossings at adjacent binary64
    // parameters. The tiny intervening run is real but cannot fit a glyph.
    let y = f64::from_bits(1_f64.to_bits() - 8);
    let path = Path2D::new()
        .move_to(3., y)?
        .cubic_to(6., 4., 0., 7., 12., 10.)?
        .move_to(3., 11.5)?
        .quad_to(7., 11.1, 11., 11.9)?;
    let plot = Plot::drawing()
        .size(500, 300)
        .x_limits(0., 12.)
        .y_limits(0., 12.)
        .x_breaks([AxisInterval::open(2., 4.)?])?
        .y_breaks([AxisInterval::open(4., 11.)?])?
        .add_named(Element::path(path), "road")?;
    let road = plot.element_ref("road")?;
    let label = Element::pathtext(&road, "   ")
        .align(PathAlign::Center)
        .gap(0.)?;
    let err = plot
        .clone()
        .add(label.clone())?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("source contour 0") && err.contains("available length"),
        "{err}"
    );
    let plot = plot.add_named(label.part(1), "label")?;
    let out = plot.render()?;
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    let m = metrics.path().unwrap();
    assert_eq!((m.part(), m.source_contour()), (1, 1));
    let ink = stroke(&out)?;
    let [.., PathEl::MoveTo(_), PathEl::QuadTo(_, left), PathEl::MoveTo(right), PathEl::QuadTo(..)] =
        ink.elements()
    else {
        panic!("{ink:?}");
    };
    let [start, _, end] = m.page_samples().map(Point::from);
    assert!(left.distance(start) < 2e-6 && right.distance(end) < 2e-6);
    Ok(())
}
