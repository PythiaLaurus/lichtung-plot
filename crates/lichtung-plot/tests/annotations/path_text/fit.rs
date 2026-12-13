//! Assignment is the available visual pen on Q, not the ink box.
use super::*;
use lichtung_plot::{
    elements::{ElementEdit, ElementRef, Layer, PickFrame},
    text::{
        TextElision, TextEllipsis, TextFailure, TextFit, TextFitGrouping, TextFitPriority,
        TextLayout, TextOverflow,
    },
    theme::TextTheme,
    CategoryValues, NumericValues, TextRunStyle, Theme,
};

fn title_style() -> TextTheme {
    Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
}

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
    let style = title_style();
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
fn hide_cannot_turn_a_forced_break_into_a_spatial_miss() {
    let text =
        Text::new("first\nsecond").layout(TextLayout::default().overflow(TextOverflow::hide()));
    let err = path_label(text, 1.).unwrap_err().to_string();
    assert!(err.contains("single line"), "{err}");
}

fn uniform(fit: TextFit) -> TextLayout {
    TextLayout::default()
        .fit(fit.grouping(TextFitGrouping::Uniform))
        .overflow(TextOverflow::hide())
}

#[test]
fn a_prehidden_route_constrains_the_uniform_interval_only_when_revealed() -> Result<()> {
    let roads = Layer::new([Element::line()])
        .x(NumericValues::new("x", [20., 65., 20., 260., 20., 260.]))?
        .y(NumericValues::new("y", [40., 40., 90., 90., 140., 140.]))?
        .group(CategoryValues::new(
            "route",
            ["short", "short", "wide", "wide", "other", "other"],
        )?)?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(300, 180).add_named(roads, "roads")?;
    let label = Text::new("WWW")
        .layout(uniform(TextFit::shrink_to(8.)?))
        .style(title_style().font_size(24.)?);
    let item = Element::pathtext(plot.element_ref("roads")?, label)
        .repeat_groups(true)
        .align(PathAlign::Center);
    let plot = plot.add_named(item, "labels")?;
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
    let style = title_style().font_size(24.)?;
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
    Ok(())
}

#[test]
fn empty_marker_retains_a_whole_box_but_never_creates_an_empty_placement() -> Result<()> {
    let fraction = TextRun::Math(r"\frac{a}{b}".into());
    let role = title_style();
    let width = Text::runs(vec![fraction.clone()])
        .style(role.clone())
        .measure()?
        .lines()[0]
        .advance();
    let text = Text::runs(vec![fraction, "WWWW".into()]).style(role);
    let layout = TextLayout::default().overflow(marked(""));
    let selected = path_label(text.clone().layout(layout.clone()), width)?;
    assert_eq!(selected.path().unwrap().units().len(), 1);
    assert!(path_label(text.clone().layout(layout.clone()), 1.)?.is_hidden());
    let capped = layout.overflow(TextOverflow::ellipsis(
        TextEllipsis::new(TextElision::End).max_lines(Some(0)),
        TextFailure::Hide,
    ));
    assert!(path_label(text.layout(capped), 200.)?.is_hidden());
    Ok(())
}

#[test]
fn oblique_ports_cut_the_original_shifted_glyph_and_rule() -> Result<()> {
    let text = Text::runs(vec![TextRun::from("O").style(
        TextRunStyle::default()
            .font_size(48.)?
            .offset(3., 2.)?
            .underline(true),
    )]);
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
    let piece = frame.output().drawn_element(&reference)?;
    let bounds = m.visible_bounds().unwrap();
    assert_eq!(piece.ink_bounds(), Some(bounds));
    assert!(bounds.width() < m.page_ink_bounds().unwrap().width());
    Ok(())
}

fn on_road(frame: &PickFrame, stroke: &ElementRef, key: &str, x: f64, y: f64) -> Result<bool> {
    let group = stroke.group(key);
    Ok(frame
        .hit_test((x, y))?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&group)))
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
    let role = title_style();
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
        assert_eq!(on_road(&frame, &stroke, key, 10., y)?, ink);
    }
    Ok(())
}

#[test]
fn uniform_continuation_clips_the_original_before_testing_later_duplicates() -> Result<()> {
    let base = continued_roads()?;
    let road = base.element_ref("roads")?;
    let stroke = base.element_ref(ElementQuery::children(&road))?;
    let role = title_style();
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
    let plot = base.edit_elements(
        [names.group("b")],
        [
            ElementEdit::text("WWWWWWW W"),
            ElementEdit::font_size(24.)?,
            ElementEdit::text_layout(common),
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
    assert!(!on_road(&frame, &stroke, "a", 10., 60.)? && on_road(&frame, &stroke, "c", 10., 150.)?);
    assert!(!on_road(&frame, &stroke, "b", 10., 120.)?);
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
    let style = title_style().font_size(24.)?;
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
        assert_eq!(on_road(&frame, &stroke, key, 10., y)?, ink);
    }
    Ok(())
}

#[test]
fn mapped_clip_remeasures_the_original_at_the_local_or_common_floor() -> Result<()> {
    let base = continued_roads()?;
    let road = base.element_ref("roads")?;
    let stroke = base.element_ref(ElementQuery::children(&road))?;
    let style = title_style();
    // A is already clipped at 14. B raises the common floor, so even
    // A's fitting first pen and its gap must be measured again at 20.
    let size = 20_f64;
    let layout = |floor| -> Result<_> {
        Ok(uniform(TextFit::shrink_to(floor)?).overflow(TextOverflow::clip()))
    };
    let source = Text::new("WW\r\nWWW").style(style.clone().font_size(24.)?);
    let item = Element::pathtext(&road, source.clone().layout(layout(14.)?))
        .line_parts([0, 1])?
        .repeat_groups(true)
        .visible_only(true)
        .gap(0.)?;
    let plot = base.add_named(item, "label")?;
    let label = plot.element_ref("label")?;
    let plot = plot
        .edit_elements([label.group("c")], [ElementEdit::visible(false)])?
        .edit_elements(
            [label.group("b")],
            [
                ElementEdit::text("\nI"),
                ElementEdit::text_layout(layout(size)?),
            ],
        )?;
    let frame = plot.render_for_picking()?;
    let a = frame.output().text_metrics(label.group("a"))?;
    let b = frame.output().text_metrics(label.group("b"))?;
    let expected = source.style(style.font_size(size)?).measure()?;
    assert_eq!(a.font_size().to_bits(), size.to_bits());
    assert_eq!(b.font_size().to_bits(), size.to_bits());
    assert_eq!(a.line_count(), 2);
    for (line, original) in a.lines().iter().zip(expected.lines()) {
        assert_eq!(line.advance().to_bits(), original.advance().to_bits());
        let part = line.path().unwrap();
        assert_eq!(part.interval(), (0., original.advance().min(part.length())));
    }
    assert!(on_road(&frame, &stroke, "b", 10., 90.)? && !on_road(&frame, &stroke, "a", 32., 60.)?);
    let end = expected.lines()[0].advance();
    assert!(
        !on_road(&frame, &stroke, "a", end - 2., 30.)?
            && on_road(&frame, &stroke, "a", end + 2., 30.)?
    );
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
    let role = title_style();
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
        assert_eq!(on_road(&frame, &stroke, "c", 10., 150.)?, duplicate);
    }
    Ok(())
}
