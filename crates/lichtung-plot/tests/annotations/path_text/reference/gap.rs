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
    coordinates::{DataClip, Transform2D},
    elements::{ElementEdit, ElementQuery, Layer, Path2D},
    output::Format,
    style::{LinePattern, Stroke},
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
    let out = canvas
        .edit_elements([group], [ElementEdit::opacity(0.)?])?
        .render()?;
    assert!(out.drawn_element(&left)?.is_empty());
    assert!((out.drawn_element(&right)?.width() - 260.).abs() < 1e-6);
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
    // The width-4 clock is [8,12] at phase 10. Station 460
    // returns vertically through the gap in the complementary color.
    for (x, red) in [
        (24, Some(false)),
        (34, Some(true)),
        (133, None),
        (140, Some(false)),
        (146, None),
        (174, Some(true)),
        (184, Some(false)),
    ] {
        let p = after.pixel(x, 90).unwrap();
        if let Some(red) = red {
            assert_ne!(p.red(), p.blue());
            assert_eq!(p.red() > p.blue(), red, "x={x}");
        } else {
            assert_eq!(p, after.pixel(0, 0).unwrap());
        }
        assert_eq!(
            frame
                .hit_test((f64::from(x) + 0.5, 90.))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)),
            red.is_some()
        );
    }
    Ok(())
}
