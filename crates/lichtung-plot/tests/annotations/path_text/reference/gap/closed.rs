//! A closed traversal has one real seam; coincident endpoints need not.
use super::{distance, stroke};
use kurbo::{PathEl, Point};
use lichtung_plot::{
    coordinates::{Affine2D, DataClip, Transform2D},
    elements::{ElementQuery, Path2D},
    style::{FillRule, LineCap, LineJoin, LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

fn carrier(path: Path2D, dashed: bool) -> Result<Element> {
    let mut pen = Stroke::new(Color::rgb(0, 0, 0), 12.)?.join(LineJoin::Miter);
    if dashed {
        pen = pen.pattern(LinePattern::dashes([10., 10.], 3.)?);
    }
    Ok(Element::path(path)
        .transform(Transform2D::figure_px())
        .no_fill()
        .stroke(pen))
}

#[test]
fn cutting_the_closing_edge_preserves_the_seam_join_and_the_next_origin() -> Result<()> {
    let sibling = Path2D::from_points([(30., 155.), (130., 155.)], false)?;
    let path = Path2D::rect(30., 30., 101., 100.)?.extend_path(&sibling);
    for dashed in [false, true] {
        let link = if dashed {
            carrier(path.clone(), true)?
        } else {
            // An unselected zero-length subpath has no visible text
            // ordinal but still paints a square. A different subpath
            // crosses the loop; the intersection must get alpha once.
            let mixed = path
                .clone()
                .move_to(154., 155.)?
                .line_to(154., 155.)?
                .move_to(80., 111.)?
                .line_to(80., 141.)?;
            carrier(mixed, false)?.stroke(
                Stroke::new(Color::rgba(0, 0, 0, 0.5)?, 12.)?
                    .cap(LineCap::Square)
                    .join(LineJoin::Miter),
            )
        };
        let plot = Plot::drawing().size(180, 180).add_named(link, "road")?;
        let road = plot.element_ref("road")?;
        let original = plot.render()?;
        // The real Close edge runs up from (30,130). The last 5 and
        // first 7 px are on at the original corner, forming a miter.
        let label = Element::pathtext(&road, "  ")
            .reverse(true)
            .visible_only(!dashed)
            .align(PathAlign::Center)
            .at(50.)?
            .gap(14.)?;
        let plot = plot.add_named(label, "label")?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let metrics = out.text_metrics(plot.element_ref("label")?)?;
        let m = metrics.path().unwrap();
        assert!(m.is_closed() && (m.length() - 402.).abs() < 1e-8);
        assert_eq!(m.page_samples()[1], (30., 80.));
        for (p, hit) in [
            ((30., 90.), false),
            ((30., 110.), true),
            ((26., 26.), true),
            ((42., 30.), !dashed),
            ((34., 155.), true),
            ((42., 155.), !dashed),
            ((25., 150.), !dashed),
            ((159., 160.), !dashed),
        ] {
            assert_eq!(!frame.hit_test(p)?.is_empty(), hit, "{p:?} dashed={dashed}");
        }
        let replay = Plot::drawing()
            .size(180, 180)
            .add(out.drawn_element(&road)?)?
            .render()?;
        for scale in [1, 3] {
            let before = super::dash::png(&original, 180 * scale)?;
            let after = super::dash::png(out, 180 * scale)?;
            assert_eq!(after.data(), super::dash::png(&replay, 180 * scale)?.data());
            let pixel = |x, y| after.pixel(x * scale, y * scale);
            assert_ne!(pixel(26, 26), pixel(0, 0));
            assert_eq!(pixel(30, 90), pixel(0, 0));
            if !dashed {
                for (x, y) in [(25, 150), (159, 160), (80, 130)] {
                    assert_eq!(pixel(x, y), before.pixel(x * scale, y * scale));
                    assert_eq!(pixel(x, y), pixel(50, 130));
                }
            }
            for y in 0..55 * scale {
                for x in 0..after.width() {
                    assert_eq!(
                        after.pixel(x, y),
                        before.pixel(x, y),
                        "{x},{y} dashed={dashed}"
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn crossing_a_circle_or_affine_ellipse_seam_keeps_unwrapped_metrics() -> Result<()> {
    for (sx, reverse, dashed) in [(1., false, false), (2., true, false), (2., true, true)] {
        let ellipse = carrier(Path2D::circle(80., 80., 50.)?, dashed)?
            .transform(Transform2D::figure_px().after(Affine2D::scale(sx, 1.)?));
        let plot = Plot::drawing().size(300, 160).add_named(ellipse, "ring")?;
        let ring = plot.element_ref("ring")?;
        let label = Element::pathtext(&ring, "      ")
            .reverse(reverse)
            .upright(true)
            .align(PathAlign::Center)
            .at(3.)?;
        let plain = plot.clone().add_named(label.clone(), "label")?;
        let before = plain.render()?;
        let plot = plot.add_named(label.gap(0.)?, "label")?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let metrics = out.text_metrics(plot.element_ref("label")?)?;
        assert_eq!(metrics, before.text_metrics(plain.element_ref("label")?)?);
        let m = metrics.path().unwrap();
        assert!(m.is_closed() && m.is_flipped() && m.interval().0 < 0.);
        let seam = (130. * sx, 80.);
        assert!(frame.hit_test(seam)?.is_empty());
        let ink = stroke(out)?;
        if dashed {
            assert_eq!(ink, stroke(&before)?);
            let a = super::dash::png(&before, 600)?;
            let b = super::dash::png(out, 600)?;
            assert_ne!(a.pixel(520, 160), b.pixel(520, 160));
            for y in 0..b.height() {
                for x in 0..440 {
                    assert_eq!(a.pixel(x, y), b.pixel(x, y), "{x},{y}");
                }
            }
        } else {
            let [a, _, b] = m.page_samples().map(Point::from);
            let (start, end) = if reverse { (a, b) } else { (b, a) };
            let edges = ink.elements();
            assert!(edges[0].end_point().unwrap().distance(start) < 2e-6);
            assert!(edges.last().unwrap().end_point().unwrap().distance(end) < 2e-6);
            assert!(distance(&ink, seam) > 5.);
        }
    }
    Ok(())
}

#[test]
fn padding_past_the_end_wraps_only_on_close_in_both_directions() -> Result<()> {
    let open = Path2D::from_points(
        [
            (30., 30.),
            (130., 30.),
            (130., 130.),
            (30., 130.),
            (30., 30.),
        ],
        false,
    )?;
    let clip =
        DataClip::path(Path2D::rect(31., 31., 1., 1.)?)?.transform(Transform2D::figure_px())?;
    for (reverse, dashed) in [(false, false), (true, true)] {
        for closed in [false, true] {
            let path = if closed {
                open.clone().close()
            } else {
                open.clone()
            };
            let plot = Plot::drawing()
                .size(160, 160)
                .add_named(carrier(path, dashed)?.clip(clip.clone()), "loop")?;
            let road = plot.element_ref("loop")?;
            let plot = plot.add_named(
                Element::pathtext(&road, " ")
                    .reverse(reverse)
                    .align(PathAlign::End)
                    .at(390.)?
                    .gap(24.)?,
                "label",
            )?;
            let frame = plot.render_for_picking()?;
            let out = frame.output();
            let metrics = out.text_metrics(plot.element_ref("label")?)?;
            assert_eq!(metrics.path().unwrap().is_closed(), closed);
            // Only padding crosses station 400. In the open case the other
            // endpoint still inks the clip, despite sharing its position.
            assert_eq!(frame.hit_test((31.5, 31.5))?.is_empty(), closed);
            assert_eq!(out.drawn_element(&road)?.is_empty(), closed);
            let pixels = super::dash::png(out, 320)?;
            assert_eq!(pixels.pixel(63, 63) == pixels.pixel(0, 0), closed);
        }
    }
    Ok(())
}

#[test]
fn enormous_padding_suppresses_only_one_outline_and_keeps_the_compound_fill() -> Result<()> {
    let path = Path2D::rect(20., 20., 120., 120.)?
        .extend_path(&Path2D::circle(80., 80., 30.)?)
        .extend_path(&Path2D::from_points([(20., 160.), (140., 160.)], false)?)
        .fill_rule(FillRule::EvenOdd);
    let link = carrier(path, true)?.fill_paint(Color::rgb(0, 150, 0));
    let plot = Plot::drawing().size(180, 180).add_named(link, "compound")?;
    let road = plot.element_ref("compound")?;
    let leaf = plot.element_ref(ElementQuery::children(&road))?;
    let before = plot.render()?;
    let plot = plot
        .add(Element::pathtext(&road, " ").at(42.)?.gap(f64::MAX)?)?
        .add_named(
            Element::pathtext(&road, " ").part(2).at(42.)?.gap(10.)?,
            "open",
        )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let open = out.text_metrics(plot.element_ref("open")?)?;
    assert!(!open.path().unwrap().is_closed() && open.path().unwrap().source_contour() == 2);
    // Outer stroke, fill, even-odd hole, inner stroke, open sibling and its gap.
    for (p, hit) in [
        ((24., 16.), false),
        ((40., 40.), true),
        ((80., 80.), false),
        ((106., 80.), true),
        ((24., 160.), true),
        ((62., 160.), false),
    ] {
        assert_eq!(
            frame
                .hit_test(p)?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)),
            hit,
            "{p:?}"
        );
    }
    let fill = |out: &lichtung_plot::Output| -> Result<String> {
        let bytes = out.encode(lichtung_plot::output::Format::svg())?;
        let svg = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
        Ok(svg
            .descendants()
            .find(|n| n.attribute("fill-rule") == Some("evenodd"))
            .unwrap()
            .attribute("d")
            .unwrap()
            .to_string())
    };
    assert_eq!(fill(out)?, fill(&before)?);
    let frozen = out.drawn_element(&leaf)?;
    assert!((frozen.ink_bounds().unwrap().top() - 20.).abs() < 1e-6);
    let replay = Plot::drawing().size(180, 180).add(frozen)?.render()?;
    assert_eq!(
        super::dash::png(&replay, 360)?.data(),
        super::dash::png(out, 360)?.data()
    );
    Ok(())
}

#[test]
fn separated_reservations_follow_the_mixed_loop_in_traversal_order() -> Result<()> {
    use kurbo::ParamCurveArclen;
    let path = Path2D::new()
        .move_to(30., 100.)?
        .quad_to(40., 10., 110., 40.)?
        .cubic_to(140., 60., 175., 20., 190., 100.)?
        .close();
    let plot = Plot::drawing()
        .size(220, 130)
        .add_named(carrier(path, false)?, "loop")?;
    let road = plot.element_ref("loop")?;
    let first = Element::pathtext(&road, "  ").at(22.)?.gap(3.)?;
    let second = Element::pathtext(&road, " ")
        .at(72.)?
        .reverse(true)
        .gap(5.)?;
    let plot = plot
        .add_named(second, "second")?
        .add_named(first, "first")?;
    let out = plot.render()?;
    let first = out.text_metrics(plot.element_ref("first")?)?;
    let second = out.text_metrics(plot.element_ref("second")?)?;
    let a = first.path().unwrap();
    let b = second.path().unwrap();
    let ink = stroke(&out)?;
    assert_eq!(
        ink.iter()
            .filter(|el| matches!(el, PathEl::MoveTo(_)))
            .count(),
        2
    );
    assert!(!ink.elements().contains(&PathEl::ClosePath));
    assert!(ink.iter().any(|el| matches!(el, PathEl::CurveTo(..))));
    assert!(ink.iter().any(|el| matches!(el, PathEl::QuadTo(..))));
    let expected =
        a.length() - (a.interval().1 - a.interval().0) - (b.interval().1 - b.interval().0) - 16.;
    let actual = ink.segments().map(|s| s.arclen(1e-8)).sum::<f64>();
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
    for m in [a, b] {
        assert!(distance(&ink, m.page_samples()[1]) > 3.);
    }
    Ok(())
}

#[test]
fn translucent_dashes_share_one_paint_across_a_real_seam_and_independent_moves() -> Result<()> {
    // At the seam the final five and initial seven pixels form one
    // mitered dash. The open sibling restarts at the original phase.
    let mixed = Path2D::rect(30., 30., 101., 100.)?
        .move_to(54., 8.)?
        .line_to(54., 8.)?
        .line_to(54., 145.)?
        .move_to(156., 155.)?
        .line_to(156., 155.)?;
    for cap in [LineCap::Round, LineCap::Butt] {
        let pen = Stroke::new(Color::rgba(0, 0, 0, 0.5)?, 12.)?
            .cap(cap)
            .join(LineJoin::Miter)
            .pattern(LinePattern::dashes([10., 10., 10., 10., 0., 10.], 3.)?);
        let plot = Plot::drawing()
            .size(180, 180)
            .add_named(carrier(mixed.clone(), false)?.stroke(pen), "road")?;
        let road = plot.element_ref("road")?;
        let before = super::dash::png(&plot.render()?, 360)?;
        assert_eq!(before.pixel(312, 310), before.pixel(0, 0));
        for (visible, padding) in [(true, None), (true, Some(0.)), (false, Some(12.))] {
            let mut plot = plot.clone().add(
                Element::pathtext(&road, " ")
                    .visible_only(visible)
                    .at(55.)?
                    .gap(8.)?,
            )?;
            if let Some(pad) = padding {
                plot = plot.add(Element::pathtext(&road, " ").at(0.)?.gap(pad)?)?;
            }
            let frame = plot.render_for_picking()?;
            let out = frame.output();
            let after = super::dash::png(out, 360)?;
            let replay = Plot::drawing()
                .size(180, 180)
                .add(out.drawn_element(&road)?)?
                .render()?;
            assert_eq!(after.data(), super::dash::png(&replay, 360)?.data());
            // A hole starting at the seam must also flatten the incoming
            // cap. A wrapped hole consumes the tail itself.
            for ((x, y), expected) in [
                ((25, 25), padding.is_none()),
                ((30, 27), padding.is_none()),
                ((30, 32), padding != Some(12.)),
                ((54, 30), true),
                ((54, 11), true),
                ((54, 19), cap == LineCap::Round),
                // The zero on at station 37 owns a dot. At the open
                // sibling's exact end (137) there is no next dot.
                ((67, 30), cap == LineCap::Round),
                ((54, 145), false),
                // The reservation starts at the next on edge (47).
                ((75, 30), false),
                ((90, 30), false),
                ((156, 155), false),
            ] {
                let at = (f64::from(x), f64::from(y));
                assert_eq!(
                    !frame.hit_test(at)?.is_empty(),
                    expected,
                    "{cap:?} {padding:?} {at:?}"
                );
                assert_eq!(
                    after.pixel(2 * x, 2 * y) != after.pixel(0, 0),
                    expected,
                    "{cap:?} {padding:?} {at:?}"
                );
            }
            assert_eq!(after.pixel(108, 60), before.pixel(108, 60));
            assert_eq!(after.pixel(108, 60), after.pixel(108, 22));
        }
    }
    Ok(())
}
