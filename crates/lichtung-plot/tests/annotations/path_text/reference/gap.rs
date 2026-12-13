//! Gap ownership is by traversal, not by page coordinates or paint.
mod breaks;
mod closed;
mod curves;
mod dash;
mod effects;
mod material;
mod nonlinear;
mod offset;
mod records;
mod visible;

use super::super::ink::{distance, stroke};
use lichtung_plot::{
    coordinates::{AxisScale, DataClip, Transform2D},
    elements::{ElementEdit, ElementQuery, Layer, LayerOrder, Overlay, Path2D},
    output::{Format, PngSizing},
    style::{ArrowEnds, ArrowHead, ArrowStyle, LineCap, LinePattern, PathEffect, Stroke},
    text::PathAlign,
    Canvas, Color, Element, Plot, Result,
};

fn line(y: f64) -> Result<Element> {
    Ok(
        Element::path(Path2D::from_points([(20., y), (280., y)], false)?)
            .transform(Transform2D::figure_px()),
    )
}

#[test]
fn only_the_selected_traversal_loses_the_union_of_live_advances() -> Result<()> {
    let path = Path2D::new()
        .move_to(20., 40.)?
        .line_to(260., 40.)?
        .move_to(20., 90.)?
        .line_to(260., 90.)?
        .line_to(260., 140.)?
        .line_to(140., 140.)?
        .line_to(140., 58.)?;
    let sibling = Path2D::from_points([(122., 60.), (122., 120.)], false)?;
    let layer = Layer::new([
        Element::path(path).name("road")?,
        Element::path(sibling).name("cross")?,
    ])
    .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(320, 180).add_named(layer, "lines")?;
    let root = plot.element_ref("lines")?;
    let road = plot.element_ref(ElementQuery::children(&root).name("road"))?;
    let cross = plot.element_ref(ElementQuery::children(&root).name("cross"))?;
    let first = Element::pathtext(&road, "I")
        .part(1)
        .at(120.)?
        .align(PathAlign::Center);
    // Reverse station 342 is original station 150. Upright affects only reading.
    let last = Element::pathtext(&road, "I")
        .part(1)
        .at(342.)?
        .reverse(true)
        .upright(true);
    let plain = plot
        .clone()
        .add_named(first.clone(), "first")?
        .add_named(last.clone(), "last")?;
    let plain_out = plain.render()?;
    let plot = plot
        .add_with(
            first.gap(24.)?,
            Overlay::default().order(LayerOrder::Below).name("first"),
        )?
        .add_named(last.gap(8.)?, "last")?
        .add_named(
            Element::pathtext(&road, "    ").part(1).at(32.)?.gap(0.)?,
            "spaces",
        )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    for name in ["first", "last"] {
        let m = out.text_metrics(plot.element_ref(name)?)?;
        assert_eq!(
            m.path(),
            plain_out.text_metrics(plain.element_ref(name)?)?.path()
        );
        assert_eq!(m.path().unwrap().is_flipped(), name == "last");
    }
    let hits = |x, y, r: &lichtung_plot::elements::ElementRef| -> Result<bool> {
        Ok(frame
            .hit_test((x, y))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(r)))
    };
    assert!(hits(130., 40., &road)? && hits(140., 90., &road)? && hits(122., 90., &cross)?);
    for x in [122., 130., 160., 171.] {
        assert!(!hits(x, 90., &road)?);
    }
    assert!(hits(110., 90., &road)? && hits(180., 90., &road)?);
    let m = out.text_metrics(plot.element_ref("spaces")?)?;
    let (a, b) = m.path().unwrap().interval();
    assert!(b - a > 8.);
    assert!(!hits(20. + a.midpoint(b), 90., &road)?);
    assert!(hits(19. + a, 90., &road)? && hits(21. + b, 90., &road)?);
    let ink = stroke(out)?;
    assert!(distance(&ink, (130., 90.)) > 8. && distance(&ink, (140., 90.)) < 0.01);
    let hidden = plot
        .clone()
        .edit_elements([plot.element_ref("last")?], [ElementEdit::visible(false)])?
        .render()?;
    assert!(distance(&stroke(&hidden)?, (171., 90.)) < 0.01);
    Ok(())
}

#[test]
fn dash_phase_and_frozen_ink_follow_original_stations_in_both_backends() -> Result<()> {
    let paint =
        Stroke::new(Color::rgb(210, 0, 0), 6.)?.pattern(LinePattern::dashes([10., 10.], 3.)?);
    let plot = Plot::drawing().size(320, 180).add_named(
        line(90.)?.stroke(paint).path_effects([PathEffect::Normal]),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let leaf = plot.element_ref(ElementQuery::children(&road))?;
    let plain = plot.render()?;
    let plot = plot.add_named(
        Element::pathtext(&road, "      ")
            .align(PathAlign::End)
            .at(106.)?
            .gap(1.)?,
        "caption",
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(plot.element_ref("caption")?)?;
    let (a, b) = m.path().unwrap().interval();
    let png = |out: &lichtung_plot::Output| -> Result<_> {
        Ok(resvg::tiny_skia::Pixmap::decode_png(
            &out.encode(Format::png().sizing(PngSizing::Width(320)))?,
        )
        .unwrap())
    };
    let original = png(&plain)?;
    let actual = png(out)?;
    let frozen = out.drawn_element(&leaf)?;
    let replay = Plot::drawing().size(320, 180).add(frozen)?.render()?;
    assert_eq!(actual.data(), png(&replay)?.data());
    let svg = out.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let phases = doc
        .descendants()
        .filter(|n| n.has_tag_name("path") && n.has_attribute("stroke-dasharray"))
        .map(|n| {
            n.attribute("stroke-dashoffset")
                .unwrap_or("0")
                .parse::<f64>()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(phases, vec![3., 10.]);
    let mut removed = 0;
    for x in 20..280_u32 {
        let s = f64::from(x) - 20. + 0.5;
        if (s - a + 1.).abs() < 1. {
            continue;
        }
        let pixel = actual.pixel(x, 90).unwrap();
        let gap = s >= a - 1. && s <= b + 1.;
        let painted = (s + 3.) % 20. < 10.;
        let hit = frame
            .hit_test((s + 20., 90.))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf));
        assert_eq!(hit, painted && !gap, "x={x}");
        if gap {
            assert_eq!(pixel, original.pixel(5, 90).unwrap());
            removed += usize::from(painted);
        } else {
            assert_eq!(pixel, original.pixel(x, 90).unwrap(), "x={x}");
        }
    }
    assert!(removed > 5);
    Ok(())
}

#[test]
fn a_gap_is_local_to_the_installation_and_the_effective_label_visibility() -> Result<()> {
    use lichtung_plot::{Text, TextRun, TextRunStyle};
    use resvg::{tiny_skia, usvg};
    let plot = Plot::drawing().add_named(
        Element::path(Path2D::from_points([(20., 90.), (280., 90.)], false)?)
            .transform(Transform2D::panel_px()),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    // A continuous underline lets us probe each clip without depending
    // on particular glyph outlines. The layer and Group trim opposite
    // ends; the leaf leaves a hole through the middle.
    let clip = |path| DataClip::path(path)?.transform(Transform2D::panel_px());
    let text =
        Text::runs(vec![TextRun::from("        ")
            .style(TextRunStyle::default().font_size(32.)?.underline(true))]);
    let label = Element::pathtext(&road, text)
        .align(PathAlign::Center)
        .gap(500.)?;
    let leaf = Element::from(label).clip(clip(
        Path2D::rect(0., 0., 145., 180.)?.extend_path(&Path2D::rect(155., 0., 145., 180.)?),
    )?);
    let branch = Element::group([leaf]).clip(clip(Path2D::rect(0., 0., 170., 180.)?)?);
    let plot = plot.add_named(
        Layer::new([branch]).clip(clip(Path2D::rect(130., 0., 170., 180.)?)?)?,
        "labels",
    )?;
    let canvas = Canvas::grid(1, 2)?
        .size(640, 180)
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?;
    let group = super::child(&canvas, 1, "labels")?;
    let left = super::child(&canvas, 0, "road")?;
    let right = super::child(&canvas, 1, "road")?;
    let label = canvas.element_ref(ElementQuery::children(&super::child(&canvas, 0, "labels")?))?;
    let other = canvas.element_ref(ElementQuery::children(&group))?;
    let frame = canvas
        .clone()
        .edit_elements(
            [group.clone()],
            [ElementEdit::clip(clip(
                Path2D::rect(0., 0., 60., 180.)?.extend_path(&Path2D::rect(240., 0., 60., 180.)?),
            )?)],
        )?
        .render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(&label)?;
    let empty = out.text_metrics(&other)?;
    assert!(!empty.is_hidden() && empty.visible_bounds().is_none());
    assert!(empty.page_ink_bounds().is_some() && out.drawn_element(&other)?.is_empty());
    assert_eq!(
        m.path().unwrap().interval(),
        empty.path().unwrap().interval()
    );
    assert!(out.drawn_element(&group)?.is_empty() && out.drawn_element(&right)?.is_empty());
    let ink = m.visible_bounds().unwrap();
    assert!((ink.width() - 40.).abs() < 1e-6);
    let frozen = out.drawn_element(&label)?;
    assert_eq!(frozen.ink_bounds(), Some(ink));
    let replay = Plot::drawing().size(640, 180).add(frozen)?.render()?;
    let live = dash::png(out, 1280)?;
    let svg =
        usvg::Tree::from_data(&replay.encode(Format::svg())?, &usvg::Options::default()).unwrap();
    let mut saved = tiny_skia::Pixmap::new(live.width(), live.height()).unwrap();
    resvg::render(
        &svg,
        tiny_skia::Transform::from_scale(2., 2.),
        &mut saved.as_mut(),
    );
    let y = ink.top() + ink.height() / 2.;
    let mid = m.path().unwrap().page_samples()[1].0;
    let index = |p| (0..1280).find(|&i| f64::from(i) >= 2. * p).unwrap();
    for dx in [-26_f64, -12., 0., 12., 26.] {
        let painted = (5. ..20.).contains(&dx.abs());
        let x = mid + dx;
        assert_eq!(
            frame
                .hit_test((x, y))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&label)),
            painted
        );
        for image in [&live, &saved] {
            assert_eq!(
                image.pixel(index(x), index(y)) != image.pixel(0, 0),
                painted,
                "{dx}"
            );
        }
    }
    for edit in [ElementEdit::visible(false), ElementEdit::opacity(0.)?] {
        let out = canvas
            .clone()
            .edit_elements([group.clone()], [edit])?
            .render()?;
        assert!(out.drawn_element(&left)?.is_empty());
        assert!((out.drawn_element(&right)?.width() - 260.).abs() < 1e-6);
    }
    Ok(())
}

#[test]
fn gap_preserves_fill_arrows_and_carrier_clip_and_rejects_unsupported_geometry() -> Result<()> {
    let path = Path2D::from_points([(20., 90.), (280., 90.), (280., 160.)], false)?;
    assert!(Element::pathtext(path.clone(), "I").gap(0.).is_err());
    let link = Element::path(path.clone())
        .transform(Transform2D::figure_px())
        .stroke(Stroke::new(Color::rgb(0, 0, 0), 3.)?.cap(LineCap::Square))
        .fill_paint(Color::rgb(10, 200, 10))
        .arrow(ArrowStyle::new(
            ArrowHead::Filled,
            ArrowEnds::End,
            18.,
            12.,
        )?)
        .clip(
            DataClip::path(Path2D::rect(80., 0., 230., 180.)?)?
                .transform(Transform2D::figure_px())?,
        );
    let plot = Plot::drawing().size(320, 180).add_named(link, "road")?;
    let road = plot.element_ref("road")?;
    let leaf = plot.element_ref(ElementQuery::children(&road))?;
    let label = Element::pathtext(&road, "I");
    assert!(Element::from(label.clone().gap(0.)?)
        .with_path(path.clone())
        .is_err());
    for bad in [-1., f64::NAN, f64::INFINITY] {
        assert!(label.clone().gap(bad).is_err());
    }
    assert!(plot
        .clone()
        .add(label.clone().gap(1.)?.normal_offset(1.)?)?
        .render()
        .is_err_and(|e| e.to_string().contains("smooth")));
    let frame = plot.add(label.gap(500.)?)?.render_for_picking()?;
    for (p, expected) in [
        ((160., 110.), true),
        ((284., 144.), true),
        ((40., 92.), false),
        ((140., 89.6), false),
    ] {
        assert_eq!(
            frame
                .hit_test(p)?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)),
            expected,
            "{p:?}"
        );
    }
    reject_unsupported_carriers(path)
}

fn reject_unsupported_carriers(path: Path2D) -> Result<()> {
    let curve = Element::path(
        Path2D::new()
            .move_to(20., 90.)?
            .quad_to(80., 10., 200., 90.)?,
    )
    .transform(Transform2D::figure_px());
    for (bad, reason) in [
        (Element::path(path.close()).no_stroke(), "gap"),
        (
            curve.clone().stroke(
                Stroke::new(Color::rgba(0, 0, 0, 0.5)?, 2.)?
                    .cap(LineCap::Square)
                    .pattern(LinePattern::Dashed.gap_paint(Color::rgb(100, 0, 0))),
            ),
            "device dash phase",
        ),
        (
            curve.stroke(
                Stroke::new(Color::rgb(0, 0, 0), 2.)?
                    .cap(LineCap::Round)
                    .pattern(LinePattern::Dashed),
            ),
            "device dash phase",
        ),
    ] {
        let plot = Plot::drawing()
            .x_limits(1., 10.)
            .y_limits(0., 2.)
            .x_scale(AxisScale::Log10)
            .add_named(bad, "link")?;
        let label = Element::pathtext(plot.element_ref("link")?, "I").gap(1.)?;
        let err = plot.add(label)?.render().unwrap_err().to_string();
        assert!(err.contains(reason), "{err}");
    }
    Ok(())
}

#[test]
fn extraction_measures_only_retained_ink_inside_the_clip() -> Result<()> {
    let clip =
        DataClip::path(Path2D::rect(120., 80., 60., 20.)?)?.transform(Transform2D::figure_px())?;
    for cap in [LineCap::Butt, LineCap::Round, LineCap::Square] {
        let link = line(90.)?
            .clip(clip.clone())
            .stroke(Stroke::new(Color::rgb(0, 0, 0), 12.)?.cap(cap));
        let plot = Plot::drawing().size(320, 180).add_named(link, "road")?;
        let road = plot.element_ref("road")?;
        let out = plot
            .add(
                Element::pathtext(&road, "I")
                    .align(PathAlign::Center)
                    .gap(40.)?,
            )?
            .render()?;
        assert!(out.drawn_element(&road)?.is_empty(), "{cap:?}");
    }

    // The retained prefix ends at station 35, inside the off interval
    // [27,37]. The last visible dash ends at station 27.
    let pen = Stroke::new(Color::rgb(0, 0, 0), 4.)?.pattern(LinePattern::dashes([10., 10.], 3.)?);
    let plot = Plot::drawing()
        .size(320, 180)
        .add_named(line(90.)?.stroke(pen), "road")?;
    let road = plot.element_ref("road")?;
    let out = plot
        .add(Element::pathtext(&road, "I").at(155.)?.gap(120.)?)?
        .render()?;
    let fragment = out.drawn_element(&road)?;
    assert!((fragment.width() - 27.).abs() < 1e-6, "{fragment:?}");
    Ok(())
}

#[test]
fn padding_crosses_a_corner_without_reprojecting_its_group_anchor() -> Result<()> {
    use lichtung_plot::coordinates::{AxisSide, SecondaryAxis, UnitTransform};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let axis = UnitTransform::function(Ok, move |value| {
        if value.to_bits() == 0.375_f64.to_bits() {
            counter.fetch_add(1, Ordering::Relaxed);
        }
        Ok(value)
    });
    let path = Path2D::from_points([(0., 0.), (110., 0.), (110., -60.)], false)?
        .move_to(0., 50.)?
        .cubic_to(40., 40., 70., 40., 110., 50.)?;
    let group = Element::group([Element::path(path)]).at(
        (0.2, 0.375),
        Transform2D::data().y_axis(AxisSide::Right.into()),
    )?;
    let plot = Plot::drawing()
        .size(320, 240)
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .secondary_axis(SecondaryAxis::converted(AxisSide::Right, axis)?.visible(false))?
        .add_named(group, "bend")?;
    let bend = plot.element_ref("bend")?;
    calls.store(0, Ordering::Relaxed);
    plot.render()?;
    let plain = calls.swap(0, Ordering::Relaxed);
    assert!(plain > 0);
    let plot = plot
        .add_named(
            Element::pathtext(&bend, "I")
                .align(PathAlign::End)
                .at(90.)?
                .gap(30.)?,
            "caption",
        )?
        .add(Element::pathtext(&bend, "I").at(12.)?.gap(2.)?)?
        .add(
            Element::pathtext(&bend, "I")
                .part(1)
                .normal_offset(6.)?
                .at(20.)?
                .gap(2.)?,
        )?
        .add(
            Element::pathtext(&bend, "I")
                .part(1)
                .reverse(true)
                .normal_offset(-6.)?
                .at(20.)?
                .gap(2.)?,
        )?;
    let out = plot.render()?;
    let m = out.text_metrics(plot.element_ref("caption")?)?;
    let (x, y) = m.path().unwrap().page_samples()[2];
    let ink = stroke(&out)?;
    assert!((distance(&ink, (x + 20., y)) - 10.).abs() < 1e-6);
    assert!(distance(&ink, (x + 20., y - 11.)) < 1e-6);
    out.drawn_element(&bend)?;
    out.encode(Format::png())?;
    assert_eq!(calls.load(Ordering::Relaxed), plain);
    Ok(())
}

#[test]
fn mapped_width_sets_both_dash_clocks_before_cutting_one_visit() -> Result<()> {
    use lichtung_plot::{scales::WidthScale, style::DashUnit, NumericValues};
    let pattern = LinePattern::dashes([2., 3.], 2.5)?
        .dash_unit(DashUnit::LineWidth)
        .gap_paint(Color::rgba(0, 0, 210, 0.75)?);
    let path = Element::line_xy([20., 260., 260., 140., 140.], [90., 90., 140., 140., 58.])?
        .stroke(Stroke::new(Color::rgba(210, 0, 0, 0.5)?, 1.)?.pattern(pattern));
    let layer = Layer::new([path])
        .clip(DataClip::Visible)?
        .line_width(
            NumericValues::new("w", [4.; 5]),
            WidthScale::linear(2., 6.)?.domain(2., 6.)?,
        )?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(320, 180).add_named(layer, "lines")?;
    let root = plot.element_ref("lines")?;
    let road = plot.element_ref(ElementQuery::children(&root))?;
    let before = dash::png(&plot.render()?, 320)?;
    // A zero main alpha must not make an uncut operand with visible
    // spaces empty during extraction.
    let spaces = plot
        .clone()
        .edit_elements(
            [road.clone()],
            [ElementEdit::line_alpha(Some(
                lichtung_plot::scales::AlphaEncoding::fixed(0.)?,
            ))],
        )?
        .render_for_picking()?;
    assert!(spaces.output().drawn_element(&road)?.ink_bounds().is_some());
    for (x, hit) in [(24., true), (34., false)] {
        assert_eq!(
            spaces
                .hit_test((x, 90.))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)),
            hit
        );
    }
    let frame = plot
        .add(Element::pathtext(&road, " ").at(120.)?.gap(16.)?)?
        .render_for_picking()?;
    let after = dash::png(frame.output(), 320)?;
    let replay = Plot::drawing()
        .size(320, 180)
        .add(frame.output().drawn_element(&road)?)?
        .render()?;
    let frozen = dash::png(&replay, 320)?;
    // The width-4 clock is [8,12] at phase 10. Station 460
    // returns vertically through the gap in the complementary color.
    for x in (24..120).chain(130..150).chain(170..250) {
        let cut = (130..150).contains(&x) && !(138..142).contains(&x);
        let p = after.pixel(x, 90).unwrap();
        assert_eq!(p, frozen.pixel(x, 90).unwrap(), "replay at x={x}");
        if cut {
            assert_eq!(p, after.pixel(0, 0).unwrap(), "x={x}");
        } else {
            assert!(p.red() != p.blue(), "x={x}");
            assert_eq!(p.red() > p.blue(), (x - 10) % 20 < 8, "x={x}");
            if !(138..142).contains(&x) {
                assert_eq!(p, before.pixel(x, 90).unwrap());
            }
        }
        assert_eq!(
            frame
                .hit_test((f64::from(x) + 0.5, 90.))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)),
            !cut
        );
    }
    Ok(())
}

#[test]
fn dashed_line_fragments_belong_to_their_group_beside_anonymous_ink() -> Result<()> {
    for cap in [LineCap::Butt, LineCap::Square] {
        check_group_dash(cap)?;
    }
    Ok(())
}

fn check_group_dash(cap: LineCap) -> Result<()> {
    use lichtung_plot::{
        style::{DashUnit, StyleOverride},
        CategoryValues,
    };
    let road = |y| Element::line_xy([20., 20., 280., 280.], [y, y + 30., y, y + 30.]);
    let layer = Layer::new([road(40.)?.name("selected")?, road(110.)?.name("other")?])
        .group(CategoryValues::nullable(
            "route",
            [Some("a"), None, Some("a"), None],
        )?)?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(320, 180).add_named(layer, "lines")?;
    let root = plot.element_ref("lines")?;
    let first = plot.element_ref(ElementQuery::children(&root).name("selected"))?;
    let other = plot.element_ref(ElementQuery::children(&root).name("other"))?;
    let selected = first.group("a");
    let plot = plot.edit_elements(
        [selected.clone()],
        [ElementEdit::stroke(StyleOverride::Set(
            Stroke::new(
                Color::rgba(210, 0, 0, if cap == LineCap::Butt { 1. } else { 0.5 })?,
                6.,
            )?
            .cap(cap)
            .pattern(
                LinePattern::dashes([10. / 6., 10. / 6.], 0.5)?.dash_unit(DashUnit::LineWidth),
            ),
        ))],
    )?;
    // One real key plus the anonymous bucket is still ambiguous.
    assert!(plot
        .clone()
        .add(Element::pathtext(&first, "I").gap(5.)?)?
        .render()
        .is_err_and(|e| e.to_string().contains("ambiguous")));
    let before = dash::png(&plot.render()?, 320)?;
    let plot = plot.add_named(
        Element::pathtext(&first, "  ")
            .repeat_groups(true)
            .align(PathAlign::End)
            .at(109.)?
            .gap(8.)?,
        "names",
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let frozen = out.drawn_element(&selected)?;
    assert!((frozen.height() - 6.).abs() < 1e-6);
    let replay = dash::png(&Plot::drawing().size(320, 180).add(frozen)?.render()?, 320)?;
    let actual = dash::png(out, 320)?;
    let (a, b) = out
        .text_metrics(plot.element_ref("names")?.group("a"))?
        .path()
        .unwrap()
        .interval();
    for x in 20..280 {
        let s = f64::from(x) - 19.5;
        if (s - a + 8.).abs() < 1. {
            continue;
        }
        let in_gap = s >= a - 8. && s < b + 8.;
        let expected = if in_gap {
            before.pixel(0, 0)
        } else {
            before.pixel(x, 40)
        };
        assert_eq!(actual.pixel(x, 40), expected, "x={x}");
        assert_eq!(replay.pixel(x, 40), expected, "frozen x={x}");
        assert_eq!(
            frame
                .hit_test((s + 20., 40.))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&selected)),
            !in_gap
                && if cap == LineCap::Square {
                    (s + 6.) % 20. < 16.
                } else {
                    (s + 3.) % 20. < 10.
                }
        );
    }
    for (y, owner) in [(70, first), (110, other.group("a")), (140, other)] {
        assert!(frame
            .hit_test((120., f64::from(y)))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&owner)));
        assert_eq!(replay.pixel(120, y), before.pixel(0, 0));
    }
    Ok(())
}
