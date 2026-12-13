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
    let text = source.layout(uniform(TextFit::shrink_to(10.)?).overflow(TextOverflow::clip()));
    let item = Element::pathtext(guide, text)
        .transform(Transform2D::figure_px())
        .reverse(true)
        .normal_offset(r * 0.75)?
        .align(PathAlign::End)
        .at(2.)?;
    let plot = Plot::drawing().size(200, 200).add_named(item, "ring")?;
    let ring = plot.element_ref("ring")?;
    let metrics = plot.render()?.text_metrics(&ring)?;
    let path = metrics.path().unwrap();
    let (a, b) = path.interval();
    assert!(a < 0. && (b - 2.).abs() < 1e-8);
    assert!((path.length() - natural * 0.75).abs() < 1e-7);
    assert!((10. ..24.).contains(&metrics.font_size()) && b - a <= path.length());
    let clipped = plot
        .edit_elements([ring.clone()], [ElementEdit::text("W".repeat(40))])?
        .render()?;
    let metrics = clipped.text_metrics(ring)?;
    let clipped_path = metrics.path().unwrap();
    assert_eq!(metrics.font_size().to_bits(), 10_f64.to_bits());
    assert_eq!(clipped_path.interval(), (2. - clipped_path.length(), 2.));
    assert_eq!(clipped_path.units().len(), 40);
    assert_eq!(
        clipped_path.units()[0].interval(),
        (2. - clipped_path.length(), 2. - clipped_path.length())
    );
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

#[test]
fn oblique_ports_cut_the_original_shifted_glyph_and_rule() -> Result<()> {
    let text = Text::runs(vec![TextRun::from("O").style(
        TextRunStyle::default()
            .font_size(48.)?
            .offset(3., 2.)?
            .underline(true),
    )])
    .alt_text("ring");
    let draw = |extra: f64| -> Result<_> {
        let path = Path2D::from_points(
            [
                (120. - 0.8 * extra, 90. - 0.6 * extra),
                (128. + 0.8 * extra, 96. + 0.6 * extra),
            ],
            false,
        )?;
        let item = Element::pathtext(
            path,
            text.clone()
                .layout(TextLayout::default().overflow(TextOverflow::clip())),
        )
        .transform(Transform2D::figure_px())
        .reverse(true)
        .upright(true)
        .normal_offset(5.)?
        .align(PathAlign::Center)
        .at(extra + 2.)?;
        Plot::drawing().size(240, 180).add_named(item, "ring")
    };
    let short = draw(0.)?;
    let long = draw(80.)?;
    let frame = short.render_for_picking()?;
    let full = long.render_for_picking()?;
    let reference = short.element_ref("ring")?;
    let m = frame.output().text_metrics(&reference)?;
    let original = full.output().text_metrics(long.element_ref("ring")?)?;
    assert_same_line_geometry(&m, &original);
    assert_ne!(
        m.lines()[0].path().unwrap().interval(),
        original.lines()[0].path().unwrap().interval()
    );
    let edges = |b: Rect| [b.left(), b.top(), b.width(), b.height()];
    for (a, b) in edges(m.page_ink_bounds().unwrap())
        .into_iter()
        .zip(edges(original.page_ink_bounds().unwrap()))
    {
        assert!((a - b).abs() < 1e-7);
    }
    let guide = m.path().unwrap();
    assert!(guide.is_flipped());
    assert_eq!(guide.interval(), (0., 10.));
    assert_eq!(
        guide.page_samples(),
        [(125., 100.), (121., 97.), (117., 94.)]
    );
    // Independent oracle: intersect uncut hits with the two normal planes.
    let mut counts = [0; 3];
    for x in 100..166 {
        for y in 54..116 {
            let p = (f64::from(x) + 0.25, f64::from(y) + 0.25);
            let s = (125. - p.0) * 0.8 + (100. - p.1) * 0.6;
            let inside = !full.hit_test(p)?.is_empty();
            let side = if s < 0. {
                0
            } else if s > 10. {
                2
            } else {
                1
            };
            counts[side] += usize::from(inside);
            assert_eq!(!frame.hit_test(p)?.is_empty(), inside && side == 1, "{p:?}");
        }
    }
    assert!(counts.iter().all(|&c| c > 0));
    let svg = frame.output().encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&svg).unwrap();
    assert_eq!(svg.matches("aria-label=\"ring\"").count(), 1);
    assert!(svg.contains(">O</") && svg.contains("clip-path="));
    let piece = frame.output().drawn_element(&reference)?;
    let bounds = m.visible_bounds().unwrap();
    assert_eq!(piece.ink_bounds(), Some(bounds));
    assert!(bounds.width() < m.page_ink_bounds().unwrap().width());
    let replay = Plot::drawing().size(240, 180).add(piece)?.render()?;
    assert_eq!(
        frame.output().encode(Format::png())?,
        replay.encode(Format::png())?
    );
    Ok(())
}

#[test]
fn uniform_clip_uses_the_common_floor_and_only_reserves_occupied_travel() -> Result<()> {
    let layout = uniform(TextFit::shrink_to(10.)?).overflow(TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End).marker("WWWWWWWW"),
        TextFailure::Clip,
    ));
    let text = Text::new(" WWWWWW ").layout(layout);
    let plot = roads(true, text)?;
    let labels = plot.element_ref("labels")?;
    let line = plot.element_ref(ElementQuery::children(&plot.element_ref("roads")?))?;
    let plot = plot.edit_elements(
        [labels.group("other")],
        [ElementEdit::text_layout(uniform(TextFit::shrink_to(16.)?))],
    )?;
    let frame = plot.render_for_picking()?;
    let short = frame.output().text_metrics(labels.group("short"))?;
    let wide = frame.output().text_metrics(labels.group("wide"))?;
    assert_eq!(short.font_size().to_bits(), 16_f64.to_bits());
    assert_eq!(wide.font_size().to_bits(), short.font_size().to_bits());
    assert_eq!(
        short.lines()[0].advance().to_bits(),
        wide.lines()[0].advance().to_bits()
    );
    assert_eq!(short.path().unwrap().units().len(), 8);
    assert_eq!(short.path().unwrap().interval(), (0., 45.));
    let b = short.visible_bounds().unwrap();
    assert!(b.left() >= 20. && b.left() + b.width() <= 65.);
    assert!(frame
        .hit_test((22., 40.))?
        .iter()
        .all(|hit| hit.element().and_then(|e| e.reference()) != Some(&line.group("short"))));
    Ok(())
}

#[test]
fn a_clipped_inline_box_keeps_its_pen_even_under_an_empty_ancestor() -> Result<()> {
    use lichtung_plot::coordinates::DataClip;
    let asset = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="14"><rect width="40" height="14" fill="red"/></svg>"#)?;
    let object = FormulaBox::with_metrics(asset, 50., 14., 0., Rect::new(0., -14., 40., 14.)?)?;
    let text = Text::runs(vec![TextRun::formula(object).alt_text("box")])
        .layout(TextLayout::default().overflow(TextOverflow::clip()));
    let path = Path2D::from_points([(80., 80.), (96., 92.)], false)?;
    let item = Element::from(Element::pathtext(path, text).transform(Transform2D::figure_px()));
    for right in [94., 79.] {
        let clip = DataClip::path(Path2D::rect(0., 0., right, 150.)?)?
            .transform(Transform2D::figure_px())?;
        let plot = Plot::drawing()
            .size(200, 150)
            .add_named(item.clone().clip(clip), "item")?;
        let reference = plot.element_ref("item")?;
        let frame = plot.render_for_picking()?;
        let m = frame.output().text_metrics(&reference)?;
        assert_eq!(m.lines()[0].advance().to_bits(), 50_f64.to_bits());
        assert_eq!(m.path().unwrap().interval(), (0., 20.));
        let piece = frame.output().drawn_element(&reference)?;
        if right < 80. {
            assert!(m.visible_bounds().is_none() && piece.is_empty());
        } else {
            // Clipping the rotated viewport at x=94 cuts y at 80+14*3/4.
            let b = m.visible_bounds().unwrap();
            assert_eq!(piece.ink_bounds(), Some(b));
            assert!((b.left() - 80.).abs() < 1e-6 && (b.width() - 14.).abs() < 1e-6);
            assert!((b.top() + b.height() - 90.5).abs() < 1e-6);
            assert!(!frame.hit_test((90., 80.))?.is_empty());
            assert!(frame.hit_test((95., 84.))?.is_empty());
        }
    }
    Ok(())
}

fn continued_roads() -> Result<Plot<lichtung_plot::kind::Drawing>> {
    let roads = Layer::new([Element::line()])
        .x(NumericValues::new(
            "x",
            [-90., 78., 0., 0., 34., 0., 78., 0., 0., 34., 0., 180.],
        ))?
        .y(NumericValues::nullable(
            "y",
            [30., 30., 0., 60., 60., 90., 90., 0., 120., 120., 150., 150.]
                .map(|y| (y > 0.).then_some(y)),
        ))?
        .group(CategoryValues::new(
            "g",
            ["a", "a", "a", "a", "a", "b", "b", "b", "b", "b", "c", "c"],
        )?)?
        .transform(Transform2D::figure_px())?;
    Plot::drawing().size(200, 180).add_named(roads, "roads")
}

#[test]
fn uniform_continuation_reopens_local_views_before_distinctness_and_gaps() -> Result<()> {
    // At 24 both short routes abbreviate the first word on part zero.
    // At 16 one expands completely, the other needs a new inline view.
    let plot = continued_roads()?;
    let road = plot.element_ref("roads")?;
    let stroke = plot.element_ref(ElementQuery::children(&road))?;
    let layout = uniform(TextFit::shrink_to(12.)?)
        .fit_priority(TextFitPriority::PreferredSizeFirst)
        .overflow(TextOverflow::ellipsis(
            TextEllipsis::new(TextElision::End)
                .marker(".")
                .max_lines(Some(2))
                .distinct(true),
            TextFailure::Hide,
        ));
    let role = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    let text = Text::new("WWWW WW")
        .style(role.clone().font_size(24.)?)
        .layout(layout);
    let plot = plot.add_named(
        Element::pathtext(&road, text)
            .continue_parts(true)
            .repeat_groups(true)
            .visible_only(true)
            .gap(1.)?,
        "names",
    )?;
    let names = plot.element_ref("names")?;
    let fixed = |s: &str| -> Result<_> {
        Ok(TextRun::from(s).style(TextRunStyle::default().font_size(12.)?))
    };
    let suffix = Text::runs(vec!["WWWW ".into(), fixed("WWWWWWWW")?]);
    let duplicate = [
        ElementEdit::text("WWWW \u{200e}WW"),
        ElementEdit::font_size(16.)?,
    ];
    let plot = plot
        .edit_elements([names.group("b")], [ElementEdit::text(suffix)])?
        .edit_elements([names.group("c")], duplicate)?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let a = out.text_metrics(names.group("a"))?;
    let b = out.text_metrics(names.group("b"))?;
    assert_eq!((a.line_count(), b.line_count()), (2, 2));
    let last = Text::runs(vec![fixed("WW")?, ".".into()]);
    for (metrics, line) in [(a, Text::new("WW")), (b, last)] {
        assert_eq!(metrics.font_size().to_bits(), 16_f64.to_bits());
        let expected = line.style(role.clone().font_size(16.)?).measure()?;
        assert_eq!(
            metrics.lines()[1].path().unwrap().interval(),
            (0., expected.lines()[0].advance())
        );
    }
    // The one-line edit duplicates a only after reflow, ignoring LRM.
    assert!(out.text_metrics(names.group("c"))?.is_hidden());
    for (key, y, ink) in [("a", 60., false), ("b", 120., false), ("c", 150., true)] {
        assert_eq!(
            frame
                .hit_test((10., y))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke.group(key))),
            ink
        );
    }
    Ok(())
}

#[test]
fn uniform_continuation_clips_the_original_before_testing_later_duplicates() -> Result<()> {
    let base = continued_roads()?;
    let road = base.element_ref("roads")?;
    let stroke = base.element_ref(ElementQuery::children(&road))?;
    let role = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    // A can shorten at its own preference (12), but even its marker
    // cannot fit at the common floor. C can show the same original on one line.
    let ellipsis = TextEllipsis::new(TextElision::End)
        .marker("WWWWW")
        .max_lines(Some(2))
        .distinct(true);
    let layout = uniform(TextFit::range(12., 24.)?)
        .fit_priority(TextFitPriority::PreferredSizeFirst)
        .overflow(TextOverflow::ellipsis(ellipsis.clone(), TextFailure::Clip));
    let label = Text::new("WWWWWWW WW")
        .style(role.clone().font_size(12.)?)
        .layout(layout);
    let item = Element::pathtext(road, label)
        .continue_parts(true)
        .repeat_groups(true)
        .visible_only(true)
        .gap(0.)?;
    let base = base.add_named(item, "names")?;
    let names = base.element_ref("names")?;
    let duplicate = uniform(TextFit::range(12., 24.)?)
        .overflow(TextOverflow::ellipsis(ellipsis, TextFailure::Hide));
    let base = base.edit_elements([names.group("c")], [ElementEdit::text_layout(duplicate)])?;
    // Only B raises the floor, even when B itself needs terminal Clip.
    let common = uniform(TextFit::range(18., 24.)?).overflow(TextOverflow::clip());
    for b in ["I", "WWWWWWW W"] {
        let plot = base.clone().edit_elements(
            [names.group("b")],
            [
                ElementEdit::text(b),
                ElementEdit::font_size(24.)?,
                ElementEdit::text_layout(common.clone()),
            ],
        )?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let a = out.text_metrics(names.group("a"))?;
        assert_eq!(a.font_size().to_bits(), 18_f64.to_bits());
        assert_eq!(a.line_count(), 2);
        for (line, s) in a.lines().iter().zip(["WWWWWWW ", "WW"]) {
            let expected = Text::new(s).style(role.clone().font_size(18.)?).measure()?;
            assert_eq!(
                line.advance().to_bits(),
                expected.lines()[0].advance().to_bits()
            );
            let path = line.path().unwrap();
            assert_eq!(path.interval(), (0., path.length()));
        }
        assert!(out.text_metrics(names.group("c"))?.is_hidden());
        let road_at = |key: &str, y| -> Result<_> {
            Ok(frame
                .hit_test((10., y))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke.group(key))))
        };
        assert!(!road_at("a", 60.)? && road_at("c", 150.)?);
        assert_eq!(road_at("b", 120.)?, b == "I");
    }
    Ok(())
}

#[test]
fn mapped_members_fit_every_pen_and_hide_the_whole_gap_at_the_common_floor() -> Result<()> {
    // Same first part and longer first pen. Only the second assignment
    // differs, so caching by the first capacity would reuse the wrong size.
    let roads = Layer::new([Element::line()])
        .x(NumericValues::new(
            "x",
            [0., 180., 0., 0., 36., 0., 180., 0., 0., 180.],
        ))?
        .y(NumericValues::nullable(
            "y",
            [30., 30., 0., 60., 60., 90., 90., 0., 120., 120.].map(|y| (y > 0.).then_some(y)),
        ))?
        .group(CategoryValues::new(
            "g",
            ["a", "a", "a", "a", "a", "b", "b", "b", "b", "b"],
        )?)?
        .transform(Transform2D::figure_px())?;
    let base = Plot::drawing().size(200, 150).add_named(roads, "roads")?;
    let road = base.element_ref("roads")?;
    let stroke = base.element_ref(ElementQuery::children(&road))?;
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .font_size(24.)?;
    let content = Text::runs(vec![
        TextRun::from("WWW").style(TextRunStyle::default().font_size(16.)?),
        "W\nWWW".into(),
    ])
    .style(style.clone());
    let fit = TextFit::shrink_to(8.)?;
    let item = |layout| {
        Element::pathtext(&road, content.clone().layout(layout))
            .line_parts([0, 1])
            .map(|i| i.repeat_groups(true))
    };
    let plot = base
        .clone()
        .add_named(item(TextLayout::default().fit(fit))?, "local")?;
    let local = plot.element_ref("local")?;
    let out = plot.render()?;
    let small = out.text_metrics(local.group("a"))?;
    let size = small.font_size();
    assert!((8. ..24.).contains(&size));
    assert_eq!(
        out.text_metrics(local.group("b"))?.font_size().to_bits(),
        24_f64.to_bits()
    );
    let expected = content.clone().style(style.font_size(size)?).measure()?;
    for (actual, pen) in small.lines().iter().zip(expected.lines()) {
        assert_eq!(actual.advance().to_bits(), pen.advance().to_bits());
    }
    let plot = base.add_named(item(uniform(fit))?.gap(3.)?, "joint")?;
    let joint = plot.element_ref("joint")?;
    let out = plot.render()?;
    for key in ["a", "b"] {
        assert_eq!(
            out.text_metrics(joint.group(key))?.font_size().to_bits(),
            size.to_bits()
        );
    }
    // Both fit locally. The edited floor forces a joint miss on a's second pen.
    let plot = plot.edit_elements(
        [joint.group("b")],
        [ElementEdit::text_layout(uniform(TextFit::shrink_to(20.)?))],
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let hidden = out.text_metrics(joint.group("a"))?;
    assert!(hidden.is_hidden() && hidden.font_size().to_bits() == 20_f64.to_bits());
    assert_eq!(
        out.text_metrics(joint.group("b"))?.font_size().to_bits(),
        20_f64.to_bits()
    );
    for (key, y, ink) in [
        ("a", 30., true),
        ("a", 60., true),
        ("b", 90., false),
        ("b", 120., false),
    ] {
        assert_eq!(
            frame
                .hit_test((10., y))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke.group(key))),
            ink
        );
    }
    Ok(())
}

#[test]
fn mapped_clip_remeasures_the_original_at_the_local_or_common_floor() -> Result<()> {
    let base = continued_roads()?;
    let road = base.element_ref("roads")?;
    let stroke = base.element_ref(ElementQuery::children(&road))?;
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    // At 8 A can fit both pens; at 14 the second already needs Clip.
    // B raises the shared floor to 20 in either case.
    for (grouping, minimum, size) in [
        (TextFitGrouping::Independent, 14., 14.),
        (TextFitGrouping::Uniform, 8., 20.),
        (TextFitGrouping::Uniform, 14., 20.),
    ] {
        let layout = |floor| -> Result<_> {
            Ok(TextLayout::default()
                .fit(TextFit::shrink_to(floor)?.grouping(grouping))
                .overflow(TextOverflow::clip()))
        };
        let source = Text::new("WW\r\nWWW").style(style.clone().font_size(24.)?);
        let item = Element::pathtext(&road, source.clone().layout(layout(minimum)?))
            .line_parts([0, 1])?
            .repeat_groups(true)
            .visible_only(true)
            .gap(0.)?;
        let plot = base.clone().add_named(item, "label")?;
        let label = plot.element_ref("label")?;
        let plot = plot
            .edit_elements([label.group("c")], [ElementEdit::visible(false)])?
            .edit_elements(
                [label.group("b")],
                [
                    ElementEdit::text("\nI"),
                    ElementEdit::text_layout(layout(20.)?),
                ],
            )?;
        let frame = plot.render_for_picking()?;
        let a = frame.output().text_metrics(label.group("a"))?;
        let b = frame.output().text_metrics(label.group("b"))?;
        let expected = source.style(style.clone().font_size(size)?).measure()?;
        assert_eq!(a.font_size().to_bits(), size.to_bits());
        let other: f64 = if grouping == TextFitGrouping::Uniform {
            size
        } else {
            24.
        };
        assert_eq!(b.font_size().to_bits(), other.to_bits());
        assert_eq!(a.line_count(), 2);
        for (line, original) in a.lines().iter().zip(expected.lines()) {
            assert_eq!(line.advance().to_bits(), original.advance().to_bits());
            let part = line.path().unwrap();
            assert_eq!(part.interval(), (0., original.advance().min(part.length())));
        }
        let ink = |key: &str, x, y| -> Result<_> {
            Ok(frame
                .hit_test((x, y))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke.group(key))))
        };
        assert!(ink("b", 10., 90.)? && !ink("a", 32., 60.)?);
        let end = expected.lines()[0].advance();
        assert!(!ink("a", end - 2., 30.)? && ink("a", end + 2., 30.)?);
    }
    Ok(())
}

#[test]
fn mapped_hide_validates_even_a_blank_after_an_impossible_pen_or_line_cap() -> Result<()> {
    use lichtung_plot::text::TextBounds;
    let path = Path2D::new()
        .move_to(0., 10.)?
        .line_to(2., 10.)?
        .move_to(0., 40.)?
        .line_to(20., 40.)?
        .line_to(20., 60.)?;
    let label = |text: &str, parts: [usize; 2], cap| -> Result<_> {
        let layout = TextLayout::default()
            .overflow(TextOverflow::hide())
            .bounds(TextBounds::new(None, None, cap)?);
        let item = Element::pathtext(path.clone(), Text::new(text).layout(layout))
            .transform(Transform2D::figure_px())
            .line_parts(parts)?
            .align(PathAlign::Center);
        let plot = Plot::drawing().size(100, 80).add_named(item, "label")?;
        plot.render()?.text_metrics(plot.element_ref("label")?)
    };
    assert!(label("W\n", [0, 0], None)?.is_hidden());
    assert!(label("\n", [0, 0], Some(1))?.is_hidden());
    for (parts, reason) in [([0, 2], "missing pathtext part"), ([0, 1], "tangent")] {
        let err = label("W\n", parts, Some(0)).unwrap_err().to_string();
        assert!(err.contains("line 2") && err.contains(reason), "{err}");
    }
    assert!(label("W", [0, 0], Some(0))
        .unwrap_err()
        .to_string()
        .contains("assignments"));
    Ok(())
}

#[test]
fn mapped_uniform_clip_keeps_other_members_marked_before_distinctness() -> Result<()> {
    let base = continued_roads()?;
    let road = base.element_ref("roads")?;
    let stroke = base.element_ref(ElementQuery::children(&road))?;
    let layout = |minimum, marker: &str, failure| -> Result<_> {
        Ok(
            uniform(TextFit::shrink_to(minimum)?).overflow(TextOverflow::ellipsis(
                TextEllipsis::new(TextElision::End)
                    .marker(marker)
                    .max_lines(None)
                    .distinct(true),
                failure,
            )),
        )
    };
    let role = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    let label = Text::new("WWWWWW\r\nI")
        .style(role.clone().font_size(24.)?)
        .layout(layout(10., ".", TextFailure::Hide)?);
    let item = Element::pathtext(road, label)
        .line_parts([0, 0])?
        .repeat_groups(true)
        .visible_only(true)
        .gap(0.)?;
    let plot = base.add_named(item, "names")?;
    let names = plot.element_ref("names")?;
    // B's first pen can shorten. Its second can only disappear, so B
    // must clip both originals and still raise A's floor to 20.
    let b = Text::runs(vec![
        "WWWWWW\n".into(),
        TextRun::from("W").style(TextRunStyle::default().font_size(100.)?),
    ]);
    let plot = plot.edit_elements(
        [names.group("b")],
        [
            ElementEdit::text(b),
            ElementEdit::text_layout(layout(20., "", TextFailure::Clip)?),
        ],
    )?;
    for (c, duplicate) in [("WWW.\nI", true), ("\nWWW.I", false)] {
        let edited = plot
            .clone()
            .edit_elements([names.group("c")], [ElementEdit::text(c)])?;
        let frame = edited.render_for_picking()?;
        let out = frame.output();
        for (group, first) in [("a", "WWW."), ("b", "WWWWWW")] {
            let metrics = out.text_metrics(names.group(group))?;
            assert_eq!(metrics.font_size().to_bits(), 20_f64.to_bits());
            let expected = Text::new(first)
                .style(role.clone().font_size(20.)?)
                .measure()?;
            assert_eq!(
                metrics.lines()[0].advance().to_bits(),
                expected.lines()[0].advance().to_bits()
            );
        }
        assert_eq!(out.text_metrics(names.group("c"))?.is_hidden(), duplicate);
        assert_eq!(
            frame
                .hit_test((10., 150.))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke.group("c"))),
            duplicate
        );
    }
    Ok(())
}
