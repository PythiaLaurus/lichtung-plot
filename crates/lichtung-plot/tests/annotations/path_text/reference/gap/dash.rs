//! Removing a prefix of nine 200px cubics consumes exactly 90 cycles.
//! Restarting dashes even with the correct phase changes the straight tail
//! because the rasterizer measures the curves at device tolerance.
use lichtung_plot::{
    coordinates::Transform2D,
    elements::{ElementQuery, Path2D},
    output::{Format, PngSizing},
    style::{LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Output, Plot, Result,
};

pub(super) fn png(out: &Output, width: u32) -> Result<resvg::tiny_skia::Pixmap> {
    Ok(resvg::tiny_skia::Pixmap::decode_png(
        &out.encode(Format::png().sizing(PngSizing::Width(width)))?,
    )
    .unwrap())
}

#[test]
fn removing_ninety_cycles_keeps_device_phase_on_the_original_contour() -> Result<()> {
    let mut path = Path2D::new().move_to(0., 10.)?;
    for n in 0..10 {
        let x = f64::from(n) * 100.;
        path = path.cubic_to(x, 110., x + 100., 110., x + 100., 10.)?;
    }
    let plot = Plot::drawing().size(1120, 100).add_named(
        Element::path(path.line_to(1100., 10.)?)
            .transform(Transform2D::figure_px())
            .stroke(
                Stroke::new(Color::rgba(0, 0, 0, 0.5)?, 4.)?
                    .pattern(LinePattern::dashes([10., 10.], 3.)?),
            ),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let leaf = plot.element_ref(ElementQuery::children(&road))?;
    let original = plot.render()?;
    let plot = plot.add(
        Element::pathtext(&road, "  ")
            .align(PathAlign::End)
            .at(900.)?
            .gap(900.)?,
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let frozen = out.drawn_element(&leaf)?;
    let bounds = frozen.ink_bounds().unwrap();
    assert!(
        bounds.left() >= 897.9
            && bounds.left() < 900.
            && bounds.left() + bounds.width() <= 1100.00001,
        "{bounds:?}"
    );
    let replay = Plot::drawing().size(1120, 100).add(frozen)?.render()?;
    for scale in [1, 2, 4] {
        let width = 1120 * scale;
        let before = png(&original, width)?;
        let after = png(out, width)?;
        assert_eq!(after.data(), png(&replay, width)?.data());
        let mut removed = 0;
        for y in 0..after.height() {
            for x in 0..after.width() {
                let c = after.pixel(x, y);
                if x < 895 * scale {
                    assert_eq!(c, after.pixel(0, 0));
                    removed += usize::from(c != before.pixel(x, y));
                } else if x >= 905 * scale {
                    assert_eq!(c, before.pixel(x, y), "scale={scale} x={x} y={y}");
                }
            }
        }
        assert!(removed > 1000);
    }
    for (x, hit) in [(1., false), (1004., true), (1012., false), (1099., true)] {
        assert_eq!(
            frame
                .hit_test((x, 10.))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)),
            hit,
            "x={x}"
        );
    }
    Ok(())
}

pub(super) fn pattern(out: &Output) -> Result<(String, Vec<f64>, f64)> {
    let svg = out.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let p = doc
        .descendants()
        .find(|n| n.has_attribute("stroke-dasharray"))
        .unwrap();
    let seq = p
        .attribute("stroke-dasharray")
        .unwrap()
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    Ok((
        p.attribute("d").unwrap().to_owned(),
        seq,
        p.attribute("stroke-dashoffset")
            .unwrap_or("0")
            .parse()
            .unwrap(),
    ))
}

#[test]
fn unwrapped_arc_suppresses_one_visit_and_keeps_fractional_css_edges() -> Result<()> {
    use lichtung_plot::elements::{AngleUnit, ArcEnd};
    let arc = Path2D::arc((90., 90.), 45., 0., ArcEnd::sweep(-450.), AngleUnit::Degree)?;
    let plot = Plot::drawing().size(180, 180).add_named(
        Element::path(arc)
            .transform(Transform2D::figure_px())
            .stroke(
                Stroke::new(Color::rgb(0, 0, 0), 2.)?.pattern(LinePattern::dashes([10., 10.], 3.)?),
            ),
        "arc",
    )?;
    let road = plot.element_ref("arc")?;
    let leaf = plot.element_ref(ElementQuery::children(&road))?;
    let original = plot.render()?;
    let label = Element::pathtext(&road, "  ")
        .align(PathAlign::End)
        .at(43.)?;
    let plot = plot.add_named(label.gap(1.125)?, "caption")?.add(
        Element::pathtext(&road, " ")
            .reverse(true)
            .align(PathAlign::End)
            .at(135.)?
            .gap(4.)?,
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let (d, array, offset) = pattern(out)?;
    assert_eq!(d, pattern(&original)?.0);
    let mut s = -offset;
    let mut windows = Vec::new();
    for pair in array.chunks_exact(2) {
        if pair[0] > 0. {
            windows.push((s, s + pair[0]));
        }
        s += pair[0] + pair[1];
    }
    let m = out.text_metrics(plot.element_ref("caption")?)?;
    let length = m.path().unwrap().length();
    assert!(s > length);
    let on = |station| windows.iter().any(|&(a, b)| station >= a && station < b);
    assert!(!on(42.) && on(42. + 45. * std::f64::consts::TAU));
    assert!(!on(44.124_999) && on(44.125_001));
    assert!(!on(length - 135.));
    let point = |s: f64| (90. + 45. * (s / 45.).cos(), 90. - 45. * (s / 45.).sin());
    let hits = |s| -> Result<bool> {
        Ok(frame
            .hit_test(point(s))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)))
    };
    assert!(hits(42.)?);
    assert!(!hits(length - 135.)?);
    assert!(hits(202.)?);
    Ok(())
}

#[test]
fn tiny_cycles_refuse_device_overflow_before_expansion() -> Result<()> {
    use lichtung_plot::errors::{BudgetResource, DiagnosticKind};
    let path = Path2D::new()
        .move_to(20., 20.)?
        .cubic_to(20., 120., 120., 120., 120., 20.)?;
    let plot = Plot::drawing().add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .stroke(
                Stroke::new(Color::rgb(0, 0, 0), 2.)?
                    .pattern(LinePattern::dashes([0.00001, 0.00001], 0.)?),
            ),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let err = plot
        .add(Element::pathtext(road, "I").gap(1.)?)?
        .render()
        .unwrap_err();
    assert!(
        matches!(
            err.diagnostic().unwrap().kind(),
            DiagnosticKind::BudgetExceeded {
                resource: BudgetResource::RasterDashes,
                required: 10_000_000,
                limit: 1_000_000
            }
        ),
        "{err:?}"
    );
    Ok(())
}

#[test]
fn fractional_cycle_keeps_the_original_device_end_or_refuses_the_split() -> Result<()> {
    use resvg::tiny_skia::{PathBuilder, PathSegment, StrokeDash};
    let path = Path2D::new()
        .move_to(0., 10.)?
        .line_to(150., 10.)?
        .quad_to(160., 10., 160., 60.)?;
    let plot = Plot::drawing().size(180, 80).add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .stroke(
                Stroke::new(Color::rgb(0, 0, 0), 2.)?
                    .pattern(LinePattern::dashes([7.3, 4.7], 1.1)?),
            ),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let cut = |end: f64| {
        plot.clone()
            .add(
                Element::pathtext(&road, " ")
                    .align(PathAlign::End)
                    .at(end / 2.)?
                    .gap(end / 2.)?,
            )?
            .render()
    };
    // x=131.3 is inside a dash. Naively splitting 7.3 into 0.4 + 6.9
    // changes the untouched end from 138.200012... to 138.199996...
    let mut path = PathBuilder::new();
    path.move_to(0., 10.);
    path.line_to(150., 10.);
    path.quad_to(160., 10., 160., 60.);
    let path = path.finish().unwrap();
    let device_end = |out: &Output| -> Result<_> {
        let (_, array, phase) = pattern(out)?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "use the raster device's actual precision"
        )]
        let dash =
            StrokeDash::new(array.into_iter().map(|d| d as f32).collect(), phase as f32).unwrap();
        Ok(path
            .dash(&dash, 2.)
            .unwrap()
            .segments()
            .find_map(|s| match s {
                PathSegment::LineTo(p) if p.x > 135. => Some(p.x.to_bits()),
                _ => None,
            })
            .unwrap())
    };
    let out = cut(131.3)?;
    assert_eq!(device_end(&out)?, device_end(&plot.render()?)?);
    let bounds = out.drawn_element(&road)?.ink_bounds().unwrap();
    assert!((bounds.left() - 131.3).abs() < 1e-6, "{bounds:?}");
    // The fixed suffix 6.351 puts this end halfway between consecutive
    // stations. Neither adjacent f32 start can produce the old end.
    let err = cut(35.849).unwrap_err().to_string();
    assert!(err.contains("raster dash phase"), "{err}");
    Ok(())
}

#[test]
fn a_terminal_reservation_ends_at_the_last_visible_dash_even_under_clip() -> Result<()> {
    use lichtung_plot::coordinates::DataClip;
    let path = Path2D::new()
        .move_to(20., 20.)?
        .line_to(80., 20.)?
        .quad_to(120., 20., 120., 60.)?;
    let link = Element::path(path)
        .transform(Transform2D::figure_px())
        .stroke(
            Stroke::new(Color::rgb(0, 0, 0), 4.)?.pattern(LinePattern::dashes([10., 10.], 13.)?),
        );
    let clip =
        DataClip::path(Path2D::rect(70., 10., 60., 60.)?)?.transform(Transform2D::figure_px())?;
    for clipped in [false, true] {
        let plot = Plot::drawing().size(160, 100).add_named(
            if clipped {
                link.clone().clip(clip.clone())
            } else {
                link.clone()
            },
            "road",
        )?;
        let road = plot.element_ref("road")?;
        // On [7,17], [27,37], then the gap starts at 45.
        let plot = plot.add(Element::pathtext(&road, " ").at(95.)?.gap(50.)?)?;
        let frame = plot.render_for_picking()?;
        let frozen = frame.output().drawn_element(&road)?;
        if clipped {
            assert!(frozen.is_empty());
        } else {
            let bounds = frozen.ink_bounds().unwrap();
            assert!(
                (bounds.left() - 27.).abs() < 1e-6 && (bounds.width() - 30.).abs() < 1e-6,
                "{bounds:?}"
            );
            assert!(!frame.hit_test((50., 20.))?.is_empty());
        }
        assert!(frame.hit_test((72., 20.))?.is_empty());
    }
    Ok(())
}
