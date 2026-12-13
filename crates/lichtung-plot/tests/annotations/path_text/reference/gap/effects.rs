//! Effects see an original shape; reservations belong only to its strokes.
use super::dash::png;
use lichtung_plot::{
    coordinates::Transform2D,
    elements::{ElementEdit, ElementQuery, Path2D},
    style::{
        ArrowEnds, ArrowHead, ArrowStyle, ColorStop, DashUnit, LineCap, LinePattern, Paint,
        PathEffect, Stroke,
    },
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn a_reserved_path_needs_a_stroke_somewhere_in_its_effective_passes() -> Result<()> {
    let color = Color::rgb(220, 50, 40);
    let fill = PathEffect::paint(Some(Paint::Solid(color)), None)?;
    let shadow = PathEffect::shadow(color, (12., 35.))?;
    let pen = Stroke::new(Color::rgb(2, 12, 222), 5.)?;
    let path = Element::path(Path2D::rect(25., 45., 260., 80.)?)
        .transform(Transform2D::figure_px())
        .fill_paint(color)
        .no_stroke();
    for (carrier, effects) in [
        (path.clone(), vec![fill.clone()]),
        (path.clone(), vec![shadow, PathEffect::Normal]),
        (path.clone().stroke(pen.clone()), vec![fill.clone()]),
        (
            path.clone(),
            vec![
                fill.clone(),
                PathEffect::stroke(Stroke::new(Color::rgba(0, 0, 0, 0.)?, 5.)?),
            ],
        ),
    ] {
        let plot = Plot::drawing()
            .size(320, 200)
            .add_named(carrier.path_effects(effects), "link")?;
        let label = Element::pathtext(plot.element_ref("link")?, "I")
            .at(70.)?
            .gap(9.)?;
        assert!(plot
            .add(label)?
            .render()
            .is_err_and(|e| e.to_string().contains("gap requires a carrier stroke")));
    }
    // Even when the stroke is wholly removed, an earlier fill remains.
    let plot = Plot::drawing().size(320, 200).add_named(path, "link")?;
    let road = plot.element_ref("link")?;
    let frame = plot
        .edit_elements(
            [road.clone()],
            [ElementEdit::path_effects([fill, PathEffect::stroke(pen)])],
        )?
        .add(Element::pathtext(&road, " ").gap(1000.)?)?
        .render_for_picking()?;
    assert!(!frame.hit_test((85., 50.))?.is_empty());
    assert!(frame.hit_test((85., 44.))?.is_empty());
    Ok(())
}

#[test]
fn replacement_pens_keep_their_shifted_boxes_and_clocks_without_a_base_stroke() -> Result<()> {
    let carrier = Element::path(Path2D::from_points(
        [(20., 20.), (20., 48.), (280., 48.)],
        false,
    )?)
    .transform(Transform2D::figure_px())
    .no_stroke();
    let plot = Plot::drawing().size(320, 180).add_named(carrier, "road")?;
    let road = plot.element_ref("road")?;
    let gradient = Paint::linear(
        (0., 0.),
        (1., 0.),
        [
            ColorStop::new(0., Color::rgb(240, 0, 0))?,
            ColorStop::new(1., Color::rgb(0, 0, 240))?,
        ],
    )?;
    let dash = LinePattern::dashes([3., 2.], 0.5)?
        .dash_unit(DashUnit::LineWidth)
        .gap_paint(Color::rgb(0, 180, 0));
    let effects = [
        PathEffect::stroke(
            Stroke::new(gradient, 8.)?
                .cap(LineCap::Square)
                .pattern(dash),
        )
        .offset((9., 14.))?,
        PathEffect::paint(
            Some(Paint::Solid(Color::rgb(230, 180, 100))),
            Some(Stroke::new(Color::rgb(20, 40, 80), 12.)?),
        )?
        .offset((-8., 88.))?,
    ];
    let plot = plot.edit_elements([road.clone()], [ElementEdit::path_effects(effects)])?;
    let before = png(&plot.render()?, 320)?;
    let label = Element::pathtext(&road, " ")
        .align(PathAlign::Center)
        .at(148.)?;
    let plot = plot.add_named(label.gap(18.)?, "space")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(plot.element_ref("space")?)?;
    assert_eq!(m.path().unwrap().page_samples()[1], (140., 48.));
    let after = png(out, 320)?;
    let replay = Plot::drawing()
        .size(320, 180)
        .add(out.drawn_element(&road)?)?
        .render()?;
    assert_eq!(after.data(), png(&replay, 320)?.data());
    let blank = after.pixel(0, 0);
    assert_eq!(after.pixel(80, 48), blank);
    for (x, y) in [(149, 62), (132, 140)] {
        assert_ne!(before.pixel(x, y), blank);
        assert_eq!(after.pixel(x, y), blank);
        assert!(frame.hit_test((f64::from(x), f64::from(y)))?.is_empty());
    }
    // The fill crosses the gap. Both passes keep their actual widths.
    for (x, y) in [(132, 128), (78, 65), (220, 141)] {
        assert_ne!(after.pixel(x, y), blank);
        assert_eq!(after.pixel(x, y), before.pixel(x, y));
        assert!(!frame.hit_test((f64::from(x), f64::from(y)))?.is_empty());
    }
    // First leg 28, offset 4, period 40. Compare both dash paints
    // after the cut with the uncut operation, including its box origin.
    for x in [175, 189, 215, 229, 255, 269] {
        assert_eq!(after.pixel(x, 62), before.pixel(x, 62), "{x}");
    }
    assert_ne!(after.pixel(175, 62), after.pixel(255, 62));
    assert_eq!(after.pixel(189, 62).unwrap().green(), 180);
    Ok(())
}

#[test]
fn translucent_shadow_keeps_its_fill_and_applies_alpha_once() -> Result<()> {
    let path = Element::path(Path2D::rect(20., 30., 250., 40.)?)
        .transform(Transform2D::figure_px())
        .fill_paint(Color::rgb(120, 180, 80))
        .stroke(Stroke::new(Color::rgb(0, 0, 180), 10.)?)
        .path_effects([
            PathEffect::shadow(Color::rgba(0, 0, 0, 0.5)?, (17., 70.))?,
            PathEffect::Normal,
        ])
        .opacity(0.8)?;
    let plot = Plot::drawing().size(320, 180).add_named(path, "road")?;
    let road = plot.element_ref("road")?;
    let before = png(&plot.render()?, 320)?;
    let frame = plot
        .add(
            Element::pathtext(&road, " ")
                .align(PathAlign::Center)
                .at(110.)?
                .gap(16.)?,
        )?
        .render_for_picking()?;
    let out = frame.output();
    let after = png(out, 320)?;
    let frozen = Plot::drawing()
        .size(320, 180)
        .add(out.drawn_element(&road)?)?
        .render()?;
    assert_eq!(after.data(), png(&frozen, 320)?.data());
    for (x, y) in [(130, 27), (147, 97)] {
        assert_ne!(before.pixel(x, y), after.pixel(x, y));
        assert!(frame.hit_test((f64::from(x), f64::from(y)))?.is_empty());
        assert_eq!(after.pixel(x, y + 8), before.pixel(x, y + 8));
        assert!(!frame.hit_test((f64::from(x), f64::from(y + 8)))?.is_empty());
    }
    let overlap = after.pixel(80, 102);
    assert_eq!(overlap, before.pixel(80, 102));
    assert_eq!(overlap, after.pixel(147, 102));
    assert_eq!(overlap, after.pixel(80, 114));
    Ok(())
}

#[test]
fn a_row_keeps_its_arrow_passes_and_lies_above_the_next_rows_shadow() -> Result<()> {
    let bars = Element::segments([20., 20.], [70., 120.], [260., 260.], [70., 120.])?
        .transform(Transform2D::figure_px())
        .stroke(Stroke::new(Color::rgb(220, 0, 0), 6.)?)
        .arrow(ArrowStyle::new(
            ArrowHead::Filled,
            ArrowEnds::End,
            16.,
            16.,
        )?)
        .path_effects([
            PathEffect::shadow(Color::rgb(0, 0, 180), (15., -50.))?,
            PathEffect::Normal,
        ]);
    let plot = Plot::drawing().size(320, 180).add_named(bars, "bars")?;
    let root = plot.element_ref("bars")?;
    let leaf = plot.element_ref(ElementQuery::children(&root))?;
    let selected = leaf.row_slot(0);
    // The second row still has both pens. Neither can supply the first.
    let missing = plot
        .clone()
        .edit_elements(
            [selected.clone()],
            [ElementEdit::stroke(
                lichtung_plot::style::StyleOverride::Disabled,
            )],
        )?
        .add(Element::pathtext(&selected, " ").gap(10.)?)?;
    assert!(missing.render().is_err_and(|e| {
        let message = e.to_string();
        message.contains("row_slot(0)") && message.contains("gap requires a carrier stroke")
    }));
    let frame = plot
        .add(Element::pathtext(&selected, " ").at(215.)?.gap(40.)?)?
        .render_for_picking()?;
    let out = frame.output();
    let all = png(out, 320)?;
    let replay = Plot::drawing()
        .size(320, 180)
        .add(out.drawn_element(&selected)?)?
        .render()?;
    let one = png(&replay, 320)?;
    for (x, owner) in [
        (90, selected.clone()),
        (222, leaf.row_slot(1)),
        (251, selected.clone()),
    ] {
        assert_eq!(
            all.pixel(x, 70).unwrap().red(),
            if owner == selected { 220 } else { 0 }
        );
        assert_eq!(
            frame
                .hit_test((f64::from(x), 70.))?
                .iter()
                .find_map(|h| h.element()?.reference()),
            Some(&owner)
        );
    }
    assert_eq!(one.pixel(222, 70), one.pixel(0, 0));
    assert_eq!(one.pixel(237, 20), one.pixel(0, 0));
    assert_eq!(one.pixel(251, 70).unwrap().red(), 220);
    assert_eq!(one.pixel(266, 20).unwrap().blue(), 180);
    Ok(())
}
