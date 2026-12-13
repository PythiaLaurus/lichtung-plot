//! Assignment is the available visual pen on Q, not the ink box.
use super::*;
use lichtung_plot::{
    elements::{ElementEdit, Layer},
    text::{
        TextElision, TextEllipsis, TextFailure, TextFit, TextFitGrouping, TextFitPriority,
        TextLayout, TextOverflow,
    },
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
    let text = source.layout(
        TextLayout::default().fit(TextFit::shrink_to(10.)?.grouping(TextFitGrouping::Uniform)),
    );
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

fn uniform_roads(gap: bool) -> Result<Plot<lichtung_plot::kind::Drawing>> {
    roads(
        gap,
        Text::new("WWW").layout(uniform(TextFit::shrink_to(8.)?)),
    )
}

fn roads(gap: bool, label: Text) -> Result<Plot<lichtung_plot::kind::Drawing>> {
    let roads = Layer::new([Element::line()])
        .x(NumericValues::new("x", [20., 65., 20., 260., 20., 260.]))?
        .y(NumericValues::new("y", [40., 40., 90., 90., 140., 140.]))?
        .group(CategoryValues::new(
            "route",
            ["short", "short", "wide", "wide", "other", "other"],
        )?)?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(300, 180).add_named(roads, "roads")?;
    let label = label.style(
        Theme::publication()
            .typography()
            .get_root()
            .get_title()
            .clone()
            .font_size(24.)?,
    );
    let item = Element::pathtext(plot.element_ref("roads")?, label)
        .repeat_groups(true)
        .align(PathAlign::Center);
    plot.add_named(if gap { item.gap(3.)? } else { item }, "labels")
}

fn uniform(fit: TextFit) -> TextLayout {
    TextLayout::default()
        .fit(fit.grouping(TextFitGrouping::Uniform))
        .overflow(TextOverflow::hide())
}

#[test]
fn uniform_reflows_the_edited_box_before_cutting_and_hides_at_the_common_floor() -> Result<()> {
    let plot = uniform_roads(true)?;
    let labels = plot.element_ref("labels")?;
    let line = plot.element_ref(ElementQuery::children(&plot.element_ref("roads")?))?;
    let wide = labels.group("wide");
    let rich = Text::runs(vec!["  ".into(), TextRun::Math(r"\frac{ab}{c}".into())]);
    let plot = plot
        .edit_elements(
            [wide.clone()],
            [
                ElementEdit::text(rich.clone()),
                ElementEdit::font_size(31.)?,
            ],
        )?
        .edit_elements(
            [labels.group("other")],
            [ElementEdit::text_layout(
                TextLayout::default().fit(TextFit::fixed()),
            )],
        )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let size = out.text_metrics(labels.group("short"))?.font_size();
    assert!((8. ..18.25).contains(&size));
    assert_eq!(
        out.text_metrics(labels.group("other"))?
            .font_size()
            .to_bits(),
        24_f64.to_bits()
    );
    let measured = out.text_metrics(&wide)?;
    assert_eq!(measured.font_size().to_bits(), size.to_bits());
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .font_size(size)?;
    let advance = rich.style(style).measure()?.lines()[0].advance();
    let edge = 140. + advance / 2. + 3.;
    let hit = |x| -> Result<bool> {
        Ok(frame
            .hit_test((x, 90.))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&line.group("wide"))))
    };
    assert!(!hit(edge - 1.)? && hit(edge + 1.)?);

    // A higher floor on the edited member prevents the short label's
    // otherwise valid local shrink. Its gap must disappear with it.
    let raised = plot.edit_elements(
        [wide.clone()],
        [ElementEdit::text_layout(uniform(TextFit::shrink_to(
            18.25,
        )?))],
    )?;
    let frame = raised.render_for_picking()?;
    let hidden = frame.output().text_metrics(labels.group("short"))?;
    assert!(hidden.is_hidden() && hidden.path().is_none());
    assert_eq!(hidden.font_size().to_bits(), 18.25_f64.to_bits());
    assert!(frame
        .hit_test((42., 40.))?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&line.group("short"))));
    assert_eq!(
        frame.output().text_metrics(wide)?.font_size().to_bits(),
        18.25_f64.to_bits()
    );
    Ok(())
}

#[test]
fn a_prehidden_route_constrains_the_uniform_interval_only_when_revealed() -> Result<()> {
    let plot = uniform_roads(false)?;
    let labels = plot.element_ref("labels")?;
    let other = labels.group("other");
    let plot = plot.edit_elements(
        [other.clone()],
        [
            ElementEdit::text_layout(uniform(TextFit::range(6., 6.)?)),
            ElementEdit::visible(false),
        ],
    )?;
    let out = plot.render()?;
    let small = out.text_metrics(labels.group("short"))?;
    assert_eq!(
        small.font_size().to_bits(),
        out.text_metrics(labels.group("wide"))?
            .font_size()
            .to_bits()
    );
    let plot = plot.edit_elements([other.clone()], [ElementEdit::visible(true)])?;
    // A local Hide removes the same constraint as pre-hiding the row.
    let local = plot
        .clone()
        .edit_elements([other.clone()], [ElementEdit::text("W".repeat(80))])?
        .render()?;
    assert!(local.text_metrics(other)?.is_hidden());
    let err = plot.render().unwrap_err().to_string();
    assert!(err.contains("no common permitted font size"), "{err}");
    Ok(())
}

fn marked(marker: &str) -> TextOverflow {
    TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End).marker(marker),
        TextFailure::Hide,
    )
}

fn path_label(text: Text, length: f64) -> Result<lichtung_plot::text::TextMetrics> {
    let plot = single_label(text, length)?;
    plot.render()?.text_metrics(plot.element_ref("label")?)
}

fn single_label(text: Text, length: f64) -> Result<Plot<lichtung_plot::kind::Drawing>> {
    let path = Path2D::from_points([(20., 60.), (20. + length, 60.)], false)?;
    Plot::drawing().size(240, 120).add_named(
        Element::pathtext(path, text).transform(Transform2D::figure_px()),
        "label",
    )
}

#[test]
fn priority_orders_whole_and_marked_pens_and_admits_only_reached_markers() -> Result<()> {
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .font_size(24.)?;
    let source = "  WWWW  ";
    let text = Text::new(source).style(style.clone());
    let view = Text::new("  W. ").style(style);
    let length = view.measure()?.lines()[0].advance();
    let layout = TextLayout::default()
        .fit(TextFit::shrink_to(6.)?)
        .overflow(marked("\u{10ffff}"));
    let full = path_label(text.clone().layout(layout.clone()), length)?;
    assert!(full.font_size() < 24. && !full.is_hidden());
    let first = layout.fit_priority(TextFitPriority::PreferredSizeFirst);
    let err = path_label(text.clone().layout(first.clone()), length).unwrap_err();
    assert!(err.to_string().contains("10FFFF"), "{err}");

    let plot = single_label(text.layout(first.overflow(marked(". "))), length)?;
    let out = plot.render()?;
    let selected = out.text_metrics(plot.element_ref("label")?)?;
    assert_eq!(selected.font_size().to_bits(), 24_f64.to_bits());
    assert_eq!(selected.path().unwrap().interval(), (0., length));
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    assert!(doc
        .descendants()
        .any(|n| n.attribute("aria-label") == Some(source)));
    let painted: String = doc
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(painted, view.as_str());
    assert_eq!(
        out.encode(Format::png())?,
        single_label(view, length)?
            .render()?
            .encode(Format::png())?
    );
    Ok(())
}

#[test]
fn empty_marker_retains_a_whole_box_but_never_creates_an_empty_placement() -> Result<()> {
    let fraction = TextRun::Math(r"\frac{a}{b}".into());
    let role = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    let width = Text::runs(vec![fraction.clone()])
        .style(role.clone())
        .measure()?
        .lines()[0]
        .advance();
    let text = Text::runs(vec![fraction, "WWWW".into()])
        .style(role)
        .alt_text("original formula");
    let layout = TextLayout::default().overflow(marked(""));
    let plot = single_label(text.clone().layout(layout.clone()), width)?;
    let out = plot.render()?;
    assert_eq!(
        out.text_metrics(plot.element_ref("label")?)?
            .path()
            .unwrap()
            .units()
            .len(),
        1
    );
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&svg).unwrap();
    assert_eq!(svg.matches("aria-label=\"original formula\"").count(), 1);
    assert!(path_label(text.clone().layout(layout.clone()), 1.)?.is_hidden());
    let capped = layout.overflow(TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End).max_lines(Some(0)),
        TextFailure::Hide,
    ));
    assert!(path_label(text.layout(capped), 200.)?.is_hidden());
    // A required marker cannot silently turn into an empty marker.
    let required =
        TextLayout::default()
            .fit(TextFit::shrink_to(8.)?)
            .overflow(TextOverflow::ellipsis(
                TextEllipsis::new(TextElision::End).marker("WW"),
                TextFailure::Error,
            ));
    let err = path_label(Text::new("iiiiiiiiiiii").layout(required), 8.).unwrap_err();
    assert!(
        err.to_string().contains("no nonempty ellipsis view"),
        "{err}"
    );
    Ok(())
}

#[test]
fn uniform_reselects_each_view_before_distinctness_and_reservation() -> Result<()> {
    let layout = uniform(TextFit::shrink_to(8.)?)
        .fit_priority(TextFitPriority::PreferredSizeFirst)
        .overflow(marked("."));
    let plot = roads(true, Text::new("WWWWWW").layout(layout.clone()))?;
    let names = plot.element_ref("labels")?;
    let other = names.group("other");
    let line = plot.element_ref(ElementQuery::children(&plot.element_ref("roads")?))?;
    let distinct = layout.overflow(TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End)
            .marker(".")
            .distinct(true),
        TextFailure::Hide,
    ));
    let plot = plot.edit_elements(
        [other.clone()],
        [
            ElementEdit::text("WW."),
            ElementEdit::font_size(16.)?,
            ElementEdit::text_layout(distinct),
        ],
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let short = out.text_metrics(names.group("short"))?;
    let wide = out.text_metrics(names.group("wide"))?;
    assert_eq!(short.font_size().to_bits(), 16_f64.to_bits());
    assert_eq!(short.font_size().to_bits(), wide.font_size().to_bits());
    assert_eq!(short.path().unwrap().units().len(), 3);
    assert_eq!(wide.path().unwrap().units().len(), 6);
    assert!(out.text_metrics(other)?.is_hidden());
    assert!(frame
        .hit_test((140., 140.))?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&line.group("other"))));
    Ok(())
}
