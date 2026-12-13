//! Assignment is the available visual pen on Q, not the ink box.
use super::*;
use lichtung_plot::{
    elements::Layer,
    text::{TextFit, TextLayout, TextOverflow},
    CategoryValues, NumericValues, TextRunStyle, Theme,
};

#[test]
fn an_off_center_station_admits_the_complete_mixed_pen_at_its_floor() -> Result<()> {
    let asset = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="8"><rect width="10" height="8" fill="red"/></svg>"#)?;
    let marker = FormulaBox::with_metrics(asset, 24., 8., 0., Rect::new(0., -8., 10., 8.)?)?;
    let source = Text::runs(vec![
        "  ".into(),
        TextRun::formula(marker).style(TextRunStyle::default().offset(75., 0.)?),
        TextRun::Math(r"\frac{a}{b}".into()),
        "  ".into(),
    ]);
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    let floor = 9.25;
    let expected = source
        .clone()
        .style(style.clone().font_size(floor)?)
        .measure()?;
    let advance = expected.lines()[0].advance();
    let label = source.style(style.font_size(32.)?).layout(
        TextLayout::default()
            .fit(TextFit::shrink_to(floor)?)
            .overflow(TextOverflow::complete()),
    );
    let path = Path2D::from_points([(20., 80.), (300., 80.)], false)?;
    let item = Element::pathtext(path, label)
        .transform(Transform2D::figure_px())
        .align(PathAlign::Center)
        .at(advance / 2.)?;
    let drawing = Plot::drawing().size(320, 160);
    let plot = drawing.clone().add_named(item.clone(), "mark")?;
    let metrics = plot.render()?.text_metrics(plot.element_ref("mark")?)?;
    let path = metrics.path().unwrap();
    assert_eq!(path.interval(), (0., advance));
    assert_eq!(metrics.font_size().to_bits(), floor.to_bits());
    assert!(metrics.width() > advance);
    assert!((path.units()[2].advance() - 24.).abs() < 1e-8);
    // Even a sub-quantum deficit is a miss: never round the assignment up.
    let short = item.at((advance / 2.).next_down())?;
    let error = drawing.add(short)?.render().unwrap_err().to_string();
    assert!(error.contains("available length"), "{error}");
    Ok(())
}

#[test]
fn repeated_gaps_follow_independent_advance_fits_and_release_hidden_routes() -> Result<()> {
    let roads = Layer::new([Element::line()])
        .x(NumericValues::new("x", [20., 120., 20., 40., 20., 280.]))?
        .y(NumericValues::new("y", [40., 40., 80., 80., 120., 120.]))?
        .group(CategoryValues::new(
            "route",
            ["fit", "fit", "hide", "hide", "full", "full"],
        )?)?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(320, 160).add_named(roads, "roads")?;
    let line = plot.element_ref(ElementQuery::children(&plot.element_ref("roads")?))?;
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .font_size(24.)?;
    let text = Text::new(" WWW ").style(style).layout(
        TextLayout::default()
            .fit(TextFit::range(10.25, 30.)?)
            .overflow(TextOverflow::hide()),
    );
    let item = Element::pathtext(&line, text)
        .repeat_groups(true)
        .align(PathAlign::Center)
        .at(PathStation::Fraction(0.75))?
        .gap(2.)?;
    let plot = plot.add_named(item, "labels")?;
    let names = plot.element_ref("labels")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let full = out.text_metrics(names.group("full"))?;
    assert_eq!(full.font_size().to_bits(), 24_f64.to_bits());
    let fit = out.text_metrics(names.group("fit"))?;
    assert!((10.25..24.).contains(&fit.font_size()));
    let (start, end) = fit.path().unwrap().interval();
    assert!(start >= 0. && end <= 100. && (start.midpoint(end) - 75.).abs() < 1e-7);
    let on_line = |key: &str, x, y| -> Result<bool> {
        Ok(frame
            .hit_test((x, y))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&line.group(key))))
    };
    let edge = 20. + start - 2.;
    assert!(on_line("fit", edge - 1., 40.)? && !on_line("fit", edge + 1., 40.)?);
    let hidden = out.text_metrics(names.group("hide"))?;
    assert!(hidden.is_hidden() && hidden.path().is_none());
    assert!(out.drawn_element(&names.group("hide")).is_err());
    assert!(on_line("hide", 35., 80.)?);
    Ok(())
}

#[test]
fn a_reversed_inner_parallel_can_use_one_turn_across_the_seam() -> Result<()> {
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .font_size(24.)?;
    let source = Text::new("WWWW").style(style);
    let natural = source.measure()?.lines()[0].advance();
    let r = natural / std::f64::consts::TAU;
    let guide = Path2D::circle(100., 100., r * 1.5)?;
    let text = source.layout(TextLayout::default().fit(TextFit::shrink_to(10.)?));
    let item = Element::pathtext(guide, text)
        .transform(Transform2D::figure_px())
        .reverse(true)
        .normal_offset(r * 0.75)?
        .align(PathAlign::End)
        .at(2.)?;
    let plot = Plot::drawing().size(200, 200).add_named(item, "ring")?;
    let metrics = plot.render()?.text_metrics(plot.element_ref("ring")?)?;
    let path = metrics.path().unwrap();
    let (a, b) = path.interval();
    assert!(a < 0. && (b - 2.).abs() < 1e-8);
    assert!((path.length() - natural * 0.75).abs() < 1e-7);
    assert!((10. ..24.).contains(&metrics.font_size()) && b - a <= path.length());
    Ok(())
}

#[test]
fn hide_cannot_turn_a_forced_break_into_a_spatial_miss() -> Result<()> {
    let text =
        Text::new("first\nsecond").layout(TextLayout::default().overflow(TextOverflow::hide()));
    let path = Path2D::from_points([(10., 20.), (11., 20.)], false)?;
    let err = Plot::drawing()
        .add(Element::pathtext(path, text).transform(Transform2D::figure_px()))?
        .render()
        .unwrap_err()
        .to_string();
    assert!(err.contains("single line"), "{err}");
    Ok(())
}
