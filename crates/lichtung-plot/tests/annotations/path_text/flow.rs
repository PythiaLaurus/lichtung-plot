//! One path label has one owner and a fresh pen per placed line.
use super::*;
use lichtung_plot::{Color, TextRunStyle};

fn styled(source: &str) -> Result<Text> {
    Ok(Text::runs(vec![TextRun::from(source).style(
        TextRunStyle::default()
            .font_size(20.)?
            .underline(true)
            .color(Color::rgb(200, 0, 0)),
    )]))
}

fn advance(source: &str) -> Result<f64> {
    Ok(styled(source)?.measure()?.lines()[0].advance())
}

#[test]
fn unequal_parts_keep_one_paragraph_and_freeze_every_pen_once() -> Result<()> {
    let first = advance("  x\u{301}  ")?;
    let second = advance("hy-")?;
    let guide = Path2D::new()
        .move_to(10., 10.)?
        .line_to(310., 10.)?
        .move_to(30., 50.)?
        .line_to(30. + first, 50.)?
        .move_to(120., 30.)?
        .line_to(120., 30. + second)?
        .move_to(50., 130.)?
        .quad_to(140., 195., 265., 120.)?;
    let text = styled("  x\u{301}  hy\u{ad}phen joins")?.alt_text("one reading");
    let item = Element::pathtext(guide, text)
        .transform(Transform2D::figure_px())
        .part(1)
        .reverse(true)
        .upright(true);
    let drawing = Plot::drawing().size(320, 200);
    assert!(drawing.clone().add(item.clone())?.render().is_err());
    let plot = drawing
        .clone()
        .add_named(item.continue_parts(true), "flow")?;
    let layer = plot.element_ref("flow")?;
    let owner = plot.element_ref(ElementQuery::children(&layer).role(ElementRole::PathText))?;
    let out = plot.render()?;
    let metrics = out.text_metrics(&owner)?;
    assert!(metrics.path().is_none());
    assert_eq!(metrics, out.text_metrics(&layer)?);
    let lines = metrics.lines();
    assert_eq!(lines.len(), 3);
    for (index, expected) in [first, second, advance("phen joins")?]
        .into_iter()
        .enumerate()
    {
        let line = &lines[index];
        let path = line.path().unwrap();
        assert_eq!((path.part(), path.source_contour()), (index + 1, index + 1));
        assert_eq!(path.interval(), (0., expected));
        assert!((line.advance() - expected).abs() < 1e-8);
    }
    assert_eq!(lines[0].path().unwrap().units().len(), 5);
    assert_eq!(
        lines[0].page_baseline(),
        Some([(30., 50.), (30. + first, 50.)])
    );
    assert_eq!(
        lines[1].page_baseline(),
        Some([(120., 30. + second), (120., 30.)])
    );
    assert!(lines[2].page_baseline().is_none());
    let piece = out.drawn_element(&owner)?;
    assert_eq!(piece.ink_bounds(), metrics.visible_bounds());
    let replay = drawing.add(piece)?.render()?;
    let svg = replay.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&svg).unwrap();
    assert_eq!(svg.matches("aria-label=\"one reading\"").count(), 1);
    let doc = roxmltree::Document::parse(svg).unwrap();
    let tokens = doc
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .collect::<String>();
    assert_eq!(tokens, "  x\u{301}  hy-phen joins");
    Ok(())
}

#[test]
fn missing_vertices_stay_in_group_and_transparent_lines_leave_ink() -> Result<()> {
    use lichtung_plot::{elements::Layer, CategoryValues, NumericValues};
    let layer = Layer::new([Element::line()])
        .x(NumericValues::new(
            "x",
            [-20., 55., 0., 20., 270., 0., 290.],
        ))?
        .y(NumericValues::nullable(
            "y",
            [40., 40., 0., 90., 90., 130., 130.].map(|y| (y > 0.).then_some(y)),
        ))?
        .group(CategoryValues::new(
            "route",
            ["a", "a", "a", "a", "a", "b", "b"],
        )?)?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(300, 160).add_named(layer, "roads")?;
    let roads = plot.element_ref("roads")?;
    let leaf = plot.element_ref(ElementQuery::children(&roads))?;
    let style = TextRunStyle::default().font_size(20.)?;
    let text = Text::runs(vec![
        TextRun::from("AA ").style(style.clone()),
        TextRun::from("longer").style(style.color(Color::rgba(0, 0, 0, 0.)?)),
    ]);
    let label = Element::pathtext(roads.group("a"), text)
        .continue_parts(true)
        .visible_only(true)
        .align(PathAlign::Center);
    let plot = plot.add_named(label.gap(5.)?, "flow")?;
    let frame = plot.render_for_picking()?;
    let m = frame.output().text_metrics(plot.element_ref("flow")?)?;
    let [first, last] = m.lines() else {
        panic!("two runs")
    };
    assert_eq!(first.path().unwrap().page_samples()[1], (27.5, 40.));
    assert_eq!(last.path().unwrap().page_samples()[1], (145., 90.));
    for (key, point, painted) in [
        ("a", (27.5, 40.), false),
        ("a", (145., 90.), true),
        ("b", (145., 130.), true),
    ] {
        assert_eq!(
            frame
                .hit_test(point)?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf.group(key))),
            painted
        );
    }
    // The next original group has ample room but is not a third part.
    let missing = Element::pathtext(roads.group("a"), styled("longer words")?)
        .part(1)
        .continue_parts(true)
        .at(249. - advance("longer ")?)?
        .gap(2.)?;
    let error = plot.add(missing)?.render().unwrap_err().to_string();
    assert!(
        error.contains("missing pathtext part") && error.contains("part 2"),
        "{error}"
    );
    Ok(())
}

#[test]
fn fitting_rebreaks_the_paragraph_in_a_narrow_interior_cell() -> Result<()> {
    use lichtung_plot::{
        text::{TextFit, TextLayout},
        Theme,
    };
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    let width = |s: &str, size| -> Result<_> {
        Ok(Text::new(s)
            .style(style.clone().font_size(size)?)
            .measure()?
            .lines()[0]
            .advance())
    };
    // At 10 the first pen takes both short words, stranding WWWW on
    // the second. At 16 the third pen is too short. Leave only a quantum
    // between admitting the last word and swallowing the second.
    let middle = 12.345;
    let first = width("W W ", middle)? - 1. / 1024.;
    let last = width("WWWW", middle)?;
    let path = Path2D::new()
        .move_to(-100., 30.)?
        .line_to(first, 30.)?
        .move_to(0., 60.)?
        .line_to(first, 60.)?
        .move_to(0., 90.)?
        .line_to(last, 90.)?;
    let base = Plot::drawing().size(200, 120).add_named(
        Element::path(path).transform(Transform2D::figure_px()),
        "road",
    )?;
    let road = base.element_ref("road")?;
    let stroke = base.element_ref(ElementQuery::children(&road))?;
    let label = Text::new("W W WWWW")
        .style(style.clone().font_size(16.)?)
        .layout(TextLayout::default().fit(TextFit::shrink_to(10.)?));
    let plot = base.add_named(
        Element::pathtext(&road, label)
            .continue_parts(true)
            .visible_only(true)
            .gap(2.)?,
        "words",
    )?;
    let frame = plot.render_for_picking()?;
    let metrics = frame.output().text_metrics(plot.element_ref("words")?)?;
    let size = metrics.font_size();
    assert!(width("W W ", size)? > first && width("WWWW", size)? <= last);
    assert_eq!(metrics.line_count(), 3);
    for (line, word) in metrics.lines().iter().zip(["W ", "W ", "WWWW"]) {
        assert_eq!(line.path().unwrap().interval(), (0., width(word, size)?));
    }
    let edge = width("W ", size)? + 2.;
    for (x, painted) in [(edge - 1., false), (edge + 1., true)] {
        assert_eq!(
            frame
                .hit_test((x, 30.))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke)),
            painted
        );
    }
    Ok(())
}

#[test]
fn exhaustion_hides_the_whole_label_but_requires_a_real_start() -> Result<()> {
    use lichtung_plot::text::{TextLayout, TextOverflow};
    let length = advance("word ")?;
    let path = Path2D::new()
        .move_to(0., 40.)?
        .line_to(length, 40.)?
        .move_to(0., 80.)?
        .line_to(length, 80.)?;
    let base = Plot::drawing().size(200, 120).add_named(
        Element::path(path).transform(Transform2D::figure_px()),
        "road",
    )?;
    let road = base.element_ref("road")?;
    let stroke = base.element_ref(ElementQuery::children(&road))?;
    let text =
        styled("word word word")?.layout(TextLayout::default().overflow(TextOverflow::hide()));
    let label = Element::pathtext(&road, text)
        .continue_parts(true)
        .gap(3.)?;
    let plot = base.clone().add_named(label.clone(), "words")?;
    let frame = plot.render_for_picking()?;
    assert!(frame
        .output()
        .text_metrics(plot.element_ref("words")?)?
        .is_hidden());
    for y in [40., 80.] {
        assert!(frame
            .hit_test((10., y))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke)));
    }
    let error = base.add(label.part(2))?.render().unwrap_err().to_string();
    assert!(error.contains("missing pathtext part"), "{error}");
    Ok(())
}

#[test]
fn uniform_continuation_reopens_a_locally_finished_route() -> Result<()> {
    use lichtung_plot::{
        elements::{ElementEdit, Layer},
        text::{TextFit, TextFitGrouping, TextLayout},
        CategoryValues, NumericValues, Theme,
    };
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    let text =
        |s: &str, size| -> Result<Text> { Ok(Text::new(s).style(style.clone().font_size(size)?)) };
    let width = |s, size| -> Result<_> { Ok(text(s, size)?.measure()?.lines()[0].advance()) };
    // A fits at 16 but strands WWWW on part 1 at 10. B fits in one
    // line at 10 but needs a second part at the only common sizes.
    let a = width("W W ", 12.345)? - 1. / 1024.;
    let edited = "W WW WWWW";
    let b = width(edited, 10.)?;
    let end = width("WWWW", 12.345)?;
    let rows = [
        ("a", -100., Some(30.)),
        ("a", a, Some(30.)),
        ("a", 0., None),
        ("a", 0., Some(60.)),
        ("a", a, Some(60.)),
        ("a", 0., None),
        ("a", 0., Some(90.)),
        ("a", 120., Some(90.)),
        ("b", 0., Some(120.)),
        ("b", b, Some(120.)),
        ("b", 0., None),
        ("b", 0., Some(150.)),
        ("b", end, Some(150.)),
    ];
    let roads = Layer::new([Element::line()])
        .x(NumericValues::new("x", rows.map(|r| r.1)))?
        .y(NumericValues::nullable("y", rows.map(|r| r.2)))?
        .group(CategoryValues::new("g", rows.map(|r| r.0))?)?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(180, 180).add_named(roads, "roads")?;
    let road = plot.element_ref("roads")?;
    let stroke = plot.element_ref(ElementQuery::children(&road))?.group("b");
    let layout =
        TextLayout::default().fit(TextFit::range(10., 16.)?.grouping(TextFitGrouping::Uniform));
    let label = Element::pathtext(road, text("W W WWWW", 16.)?.layout(layout.clone()))
        .repeat_groups(true)
        .continue_parts(true)
        .visible_only(true)
        .gap(2.)?;
    let plot = plot.add_named(label, "names")?;
    let names = plot.element_ref("names")?;
    let plot = plot.edit_elements(
        [names.group("b")],
        [ElementEdit::text(text(edited, 10.)?.layout(layout))],
    )?;
    let frame = plot.render_for_picking()?;
    let ma = frame.output().text_metrics(names.group("a"))?;
    let mb = frame.output().text_metrics(names.group("b"))?;
    let size = ma.font_size();
    assert_eq!(size.to_bits(), mb.font_size().to_bits());
    assert!(width("W W ", size)? > a && width("WWWW", size)? <= end);
    assert_eq!((ma.line_count(), mb.line_count()), (3, 2));
    assert_eq!(
        mb.lines()[0].path().unwrap().interval(),
        (0., width("W WW ", size)?)
    );
    // B's local first-line cut must disappear; its new last line cuts.
    let ink = |p| -> Result<_> {
        Ok(frame
            .hit_test(p)?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke)))
    };
    assert!(ink((b - 4., 120.))? && !ink((8., 150.))?);
    Ok(())
}

#[test]
fn terminal_clip_keeps_the_first_span_and_the_last_suffix_in_separate_windows() -> Result<()> {
    use lichtung_plot::text::{TextElision, TextEllipsis, TextFailure, TextLayout, TextOverflow};
    let text = |s: &str| -> Result<Text> {
        let run = TextRunStyle::default()
            .font_size(20.)?
            .underline(true)
            .offset(6., 0.)?;
        Ok(Text::runs(vec![TextRun::from(s).style(run)]))
    };
    // The middle pen fits exactly. Its displaced underline must overhang.
    let middle = text("WW ")?.measure()?.lines()[0].advance();
    let parts = [
        (20., 40., 16., "WWWW "),
        (90., 80., middle, "WW "),
        (40., 120., 36., "W WWWW"),
    ];
    let base = Plot::drawing().size(220, 150);
    let mut guide = Path2D::new();
    let mut manual = base.clone();
    for (x, y, width, word) in parts {
        guide = guide.move_to(x, y)?.line_to(x + width, y)?;
        let part = Path2D::from_points([(x, y), (x + width, y)], false)?;
        let label = text(word)?.layout(TextLayout::default().overflow(TextOverflow::clip()));
        manual = manual.add(Element::pathtext(part, label).transform(Transform2D::figure_px()))?;
    }
    let expected = manual.render_for_picking()?;
    let reading = "WWWW WW W WWWW";
    // A reached fourth part would be invalid. The cap ends the route.
    let policy = TextEllipsis::new(TextElision::End)
        .marker("WWWWWW")
        .max_lines(Some(3));
    let label = text(reading)?
        .layout(TextLayout::default().overflow(TextOverflow::ellipsis(policy, TextFailure::Clip)));
    let guide = guide.move_to(0., 140.)?.line_to(0., 140.)?;
    let item = Element::pathtext(guide, label)
        .transform(Transform2D::figure_px())
        .continue_parts(true);
    let plot = base.clone().add_named(item, "label")?;
    let reference = plot.element_ref("label")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(&reference)?;
    assert_eq!(m.line_count(), 3);
    for (index, line) in m.lines().iter().enumerate() {
        let (x, y, width, word) = parts[index];
        assert_eq!(line.path().unwrap().part(), index);
        let advance = text(word)?.measure()?.lines()[0].advance();
        assert_eq!(line.page_baseline(), Some([(x, y), (x + advance, y)]));
        assert_eq!(line.path().unwrap().interval(), (0., width));
        for dx in (0..100).step_by(4) {
            let p = (x + f64::from(dx) + 0.5, y - 8.);
            assert_eq!(
                frame.hit_test(p)?.is_empty(),
                expected.hit_test(p)?.is_empty(),
                "{p:?}"
            );
        }
    }
    let piece = out.drawn_element(&reference)?;
    assert_eq!(piece.ink_bounds(), m.visible_bounds());
    let replay = base.add(piece)?.render()?;
    assert_eq!(
        replay.encode(Format::png())?,
        expected.output().encode(Format::png())?
    );
    Ok(())
}

#[test]
fn mandatory_assignments_are_exact_and_never_soft_wrap() -> Result<()> {
    use lichtung_plot::text::{TextBounds, TextLayout, TextOverflow};

    let guide = Path2D::from_points([(0., 30.), (180., 30.)], false)?
        .move_to(0., 60.)?
        .line_to(advance("W ")?, 60.)?;
    let item =
        |text: Text| Element::pathtext(guide.clone(), text).transform(Transform2D::figure_px());
    let label = item(styled("A\r\nW W")?);
    assert!(label.clone().line_parts([]).is_err());
    let render = |label| Plot::drawing().size(200, 100).add(label)?.render();
    let error = render(label.clone().line_parts([0, 1])?)
        .unwrap_err()
        .to_string();
    assert!(error.contains("available length"), "{error}");
    let mapped = label.line_parts([0, 0])?;
    for conflict in [mapped.clone().part(1), mapped.continue_parts(true)] {
        let error = render(conflict).unwrap_err().to_string();
        assert!(error.contains("line_parts conflicts"), "{error}");
    }
    // A blank consumes an assignment, even at the edge of the block.
    let clip = TextLayout::default()
        .overflow(TextOverflow::clip())
        .bounds(TextBounds::new(None, None, Some(2))?);
    let error = render(item(Text::new("\nA\n").layout(clip)).line_parts([1, 0, 1])?)
        .unwrap_err()
        .to_string();
    assert!(error.contains("line cap"), "{error}");
    Ok(())
}

#[test]
fn repeated_line_parts_validate_edits_and_reserve_only_painted_visits() -> Result<()> {
    use lichtung_plot::{
        elements::{ElementEdit, Layer},
        CategoryValues, NumericValues,
    };
    let mut rows = Vec::new();
    for (key, top, start, end) in [("a", 30., 0., 200.), ("b", 120., 200., 0.)] {
        for y in [top, top + 30., top + 60.] {
            rows.extend([(key, start, Some(y)), (key, end, Some(y)), (key, end, None)]);
        }
    }
    rows.extend([("short", 0., Some(210.)), ("short", 200., Some(210.))]);
    let roads = Layer::new([Element::line()])
        .x(NumericValues::new("x", rows.iter().map(|r| r.1)))?
        .y(NumericValues::nullable("y", rows.iter().map(|r| r.2)))?
        .group(CategoryValues::new("road", rows.iter().map(|r| r.0))?)?
        .transform(Transform2D::figure_px())?;
    let base = Plot::drawing().size(200, 230).add_named(roads, "roads")?;
    let roads = base.element_ref("roads")?;
    let stroke = base.element_ref(ElementQuery::children(&roads))?;
    let item = Element::pathtext(roads, styled("I\n\nWW")?)
        .repeat_groups(true)
        .line_parts([0, 2, 0])?
        .visible_only(true)
        .upright(true)
        .at(20.)?;
    let plain = base.clone().add_named(item.clone(), "plain")?;
    let error = plain.render().unwrap_err().to_string();
    assert!(
        error.contains("\"short\"") && error.contains("line 2, part 2"),
        "{error}"
    );
    let plot = base.add_named(item.gap(4.)?, "names")?;
    let names = plot.element_ref("names")?;
    let plot = plot.edit_elements([names.group("short")], [ElementEdit::visible(false)])?;
    let error = plot
        .clone()
        .edit_elements([names.group("b")], [ElementEdit::text("X\nY")])?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("\"b\"") && error.contains("2 mandatory lines"),
        "{error}"
    );
    let plot = plot.edit_elements([names.group("b")], [ElementEdit::text(styled("\nX\n")?)])?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    assert!(out.text_metrics(names.group("short"))?.is_hidden());
    for key in ["a", "b"] {
        let id = names.group(key);
        let metrics = out.text_metrics(&id)?;
        assert_eq!(metrics.line_count(), 3);
        for (line, part) in metrics.lines().iter().zip([0, 2, 0]) {
            let p = line.path().unwrap();
            assert_eq!((p.part(), p.source_contour()), (part, part));
            assert_eq!(p.is_flipped(), key == "b");
        }
    }
    // The longer return visit extends a's hole. Only b paints its last
    // contour. Neither group visits part 1 or cuts a padded blank.
    for (key, x, y, ink) in [
        ("a", 20. + advance("WW")? + 2., 30., false),
        ("a", 20., 60., true),
        ("a", 20., 90., true),
        ("b", 180., 120., true),
        ("b", 180., 150., true),
        ("b", 180., 180., false),
    ] {
        assert_eq!(
            frame
                .hit_test((x, y))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke.group(key))),
            ink,
            "{key} at ({x}, {y})"
        );
    }
    Ok(())
}
