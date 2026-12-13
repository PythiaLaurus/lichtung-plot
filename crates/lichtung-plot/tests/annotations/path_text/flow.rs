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
    let frame = plot.render_for_picking()?;
    let out = frame.output();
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
        let mut hit = false;
        for unit in path.units() {
            let [(x, y), (u, v)] = unit.page_baseline();
            let (tx, ty) = unit.tangent();
            for rise in -4..15 {
                let point = (
                    x.midpoint(u) + ty * f64::from(rise),
                    y.midpoint(v) - tx * f64::from(rise),
                );
                hit |= frame
                    .hit_test(point)?
                    .iter()
                    .any(|h| h.element().and_then(|e| e.reference()) == Some(&owner));
            }
            if hit {
                break;
            }
        }
        assert!(hit, "part {}", index + 1);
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
    assert!(frame.hit_test((90., 48.))?.is_empty());
    let piece = out.drawn_element(&owner)?;
    assert_eq!(piece.ink_bounds(), metrics.visible_bounds());
    let replay = drawing.add(piece)?.render()?;
    for native in [false, true] {
        let svg = replay.encode(Format::svg().preserve_text(native))?;
        let svg = std::str::from_utf8(&svg).unwrap();
        assert_eq!(svg.matches("aria-label=\"one reading\"").count(), 1);
        let doc = roxmltree::Document::parse(svg).unwrap();
        let tokens = doc
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text())
            .collect::<String>();
        assert_eq!(
            tokens,
            if native {
                "  x\u{301}  hy-phen joins"
            } else {
                ""
            }
        );
    }
    let png = Format::png().sizing(PngSizing::Width(640));
    assert_eq!(out.encode(png.clone())?, replay.encode(png)?);
    Ok(())
}

#[test]
fn continuation_never_skips_a_short_part_or_drops_the_suffix() -> Result<()> {
    // Whitespace counts even when all visible glyphs would fit.
    let length = advance("word  ")?;
    let plot = |source: &str, width: f64, more: bool| -> Result<_> {
        let mut path = Path2D::new().move_to(0., 40.)?.line_to(width, 40.)?;
        if more {
            path = path.move_to(10., 90.)?.line_to(300., 90.)?;
        }
        Plot::drawing().size(320, 120).add(
            Element::pathtext(path, styled(source)?)
                .continue_parts(true)
                .transform(Transform2D::figure_px()),
        )
    };
    for source in ["word  more", "word\u{a0}more", "wordmore"] {
        let error = plot(source, length.next_down(), true)?
            .render()
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("part 0") && error.contains("available"),
            "{error}"
        );
    }
    let short = plot("word  more", length, false)?
        .render()
        .unwrap_err()
        .to_string();
    assert!(short.contains("missing pathtext part"), "{short}");
    let fits = plot("word  ", length, true)?;
    let m = fits
        .render()?
        .text_metrics(fits.element_ref(ElementQuery::root())?)?;
    assert_eq!(m.path().unwrap().interval(), (0., length));
    Ok(())
}

#[test]
fn a_break_in_one_contour_preserves_paragraph_direction_and_line_local_paint() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisInterval,
        text::{font_families, FontFamily, FontStack},
    };
    if !font_families()?.iter().any(|name| name == "DejaVu Sans") {
        return Ok(());
    }
    // The second line starts with Latin, but the paragraph is RTL: A
    // remains to the right of the Hebrew token, not to its left.
    let style = TextRunStyle::default()
        .font_size(20.)?
        .family(FontStack::new([FontFamily::named("DejaVu Sans")?])?);
    let text = Text::runs(vec![
        TextRun::from("אב A ").style(style.clone()),
        TextRun::from("ב").style(style.color(Color::rgb(255, 0, 0))),
    ]);
    let guide = Path2D::from_points([(3.2, 5.), (10., 5.)], false)?;
    let plot = Plot::drawing()
        .size(400, 120)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .x_breaks([AxisInterval::open(4., 6.)?])?
        .add_named(Element::pathtext(guide, text).continue_parts(true), "label")?;
    let out = plot.render()?;
    let m = out.text_metrics(plot.element_ref("label")?)?;
    let lines = m.lines();
    assert_eq!(lines.len(), 2);
    for (i, line) in lines.iter().enumerate() {
        let path = line.path().unwrap();
        assert_eq!((path.part(), path.source_contour()), (i, 0));
        assert_eq!(path.interval(), (0., line.advance()));
    }
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let tokens: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .collect();
    assert_eq!(
        tokens
            .iter()
            .filter_map(roxmltree::Node::text)
            .collect::<String>(),
        "אב A ב"
    );
    let position = |node: roxmltree::Node<'_, '_>| {
        let coord = |key| node.attribute(key).unwrap().parse::<f64>().unwrap();
        svg_transform(node) * kurbo::Point::new(coord("x"), coord("y"))
    };
    let latin = tokens
        .iter()
        .find(|n| n.text().unwrap().contains('A'))
        .unwrap();
    let last = *tokens.last().unwrap();
    assert!(position(*latin).x > position(last).x && position(last).x >= 208.);
    assert_ne!(latin.attribute("fill"), last.attribute("fill"));
    Ok(())
}

#[test]
fn referenced_parts_reserve_each_offset_visit_even_under_a_label_clip() -> Result<()> {
    use lichtung_plot::{
        coordinates::DataClip,
        elements::{AngleUnit, ArcEnd},
    };
    let first = advance("A ")?;
    let carrier = Path2D::new()
        .move_to(20., 20.)?
        .line_to(290., 20.)?
        .move_to(20., 50.)?
        .line_to(20. + first + 7., 50.)?
        .move_to(240., 90.)?
        .append_arc((180., 90.), 60., 0., ArcEnd::sweep(180.), AngleUnit::Degree)?
        // This unused corner cannot support the requested offset.
        .move_to(15., 120.)?
        .line_to(80., 120.)?
        .line_to(80., 155.)?;
    let base = Plot::drawing().size(320, 190).add_named(
        Element::path(carrier).transform(Transform2D::figure_px()),
        "road",
    )?;
    let road = base.element_ref("road")?;
    let leaf = base.element_ref(ElementQuery::children(&road))?;
    let label = Element::pathtext(&road, styled("A longer")?.alt_text("one route"))
        .part(1)
        .continue_parts(true)
        .reverse(true)
        .upright(true)
        .normal_offset(12.)?
        .at(4.)?;
    let plain = base.clone().add_named(label.clone(), "plain")?;
    let control = plain.render()?.text_metrics(plain.element_ref("plain")?)?;
    let clip =
        DataClip::path(Path2D::rect(100., 0., 220., 190.)?)?.transform(Transform2D::figure_px())?;
    let plot = base.add_named(Element::from(label.gap(8.)?).clip(clip), "label")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let target = plot.element_ref("label")?;
    let metrics = out.text_metrics(&target)?;
    assert_eq!(metrics.lines(), control.lines());
    let [a, b] = metrics.lines() else {
        panic!("two parts")
    };
    let (start, arc) = (a.path().unwrap(), b.path().unwrap());
    assert_eq!((start.part(), start.source_contour()), (1, 1));
    assert_eq!((arc.part(), arc.source_contour()), (2, 2));
    assert!((arc.length() - 48. * std::f64::consts::PI).abs() < 1e-7);
    let hit = |p| -> Result<_> {
        Ok(frame
            .hit_test(p)?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)))
    };
    assert!(hit((28., 20.))? && !hit((28., 50.))? && hit((28., 120.))?);
    // The second cut is measured on the inner parallel, then transferred
    // to the same angle on P. The first line's excess padding stops there.
    for (delta, painted) in [(-1., false), (1., true)] {
        let angle = (4. + advance("longer")? + 8. + delta) / 48.;
        assert_eq!(
            hit((180. - 60. * angle.cos(), 90. + 60. * angle.sin()))?,
            painted
        );
    }
    assert!(metrics.visible_bounds().unwrap().left() > 100.);
    let frozen = out.drawn_element(&target)?;
    assert_eq!(frozen.ink_bounds(), metrics.visible_bounds());
    let svg = Plot::drawing()
        .size(320, 190)
        .add(frozen)?
        .render()?
        .encode(Format::svg().preserve_text(true))?;
    assert_eq!(
        std::str::from_utf8(&svg)
            .unwrap()
            .matches("aria-label=\"one route\"")
            .count(),
        1
    );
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
            [
                Some(40.),
                Some(40.),
                None,
                Some(90.),
                Some(90.),
                Some(130.),
                Some(130.),
            ],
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
    assert_eq!(
        (
            last.path().unwrap().part(),
            last.path().unwrap().source_contour()
        ),
        (1, 1)
    );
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
fn repeated_visible_paragraphs_cut_only_their_own_selected_lines() -> Result<()> {
    use lichtung_plot::{
        elements::{ElementEdit, Layer},
        CategoryValues, NumericValues,
    };
    // The first leg fits the whole text before panel clipping. Only a
    // needs its second leg; b fits after editing, c fits unchanged.
    let rows = [
        ("a", -160., Some(30.)),
        ("a", 42., Some(30.)),
        ("a", 0., None),
        ("a", 0., Some(60.)),
        ("a", 220., Some(60.)),
        ("b", 0., Some(90.)),
        ("b", 42., Some(90.)),
        ("c", 0., Some(120.)),
        ("c", 220., Some(120.)),
        ("d", -160., Some(150.)),
        ("d", 2., Some(150.)),
    ];
    let layer = Layer::new([Element::line()])
        .x(NumericValues::new("x", rows.map(|r| r.1)))?
        .y(NumericValues::nullable("y", rows.map(|r| r.2)))?
        .group(CategoryValues::new("road", rows.map(|r| r.0))?)?
        .transform(Transform2D::figure_px())?;
    let base = Plot::drawing().size(240, 175).add_named(layer, "roads")?;
    let roads = base.element_ref("roads")?;
    let stroke = base.element_ref(ElementQuery::children(&roads))?;
    let each = Element::pathtext(&roads, styled("A longer")?.alt_text("road name"))
        .repeat_groups(true)
        .continue_parts(true)
        .visible_only(true)
        .gap(4.)?;
    // Force projection of d. Its pre-hidden repeated member must not
    // ask for a line on the two visible pixels of this shared route.
    let plot = base
        .add(Element::pathtext(roads.group("d"), "I").gap(1.)?)?
        .add_named(each, "names")?;
    let names = plot.element_ref("names")?;
    let plot = plot.edit_elements([names.group("d")], [ElementEdit::visible(false)])?;
    // No borrowing c's ample travel to complete b.
    let error = plot.render().unwrap_err().to_string();
    assert!(
        error.contains("missing pathtext part") && error.contains("\"b\""),
        "{error}"
    );
    let plot = plot.edit_elements(
        [names.group("b")],
        [ElementEdit::text(styled("I")?.alt_text("edited name"))],
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    assert!(out.text_metrics(names.group("d"))?.is_hidden());
    for (key, top, words) in [
        ("a", 30., &["A ", "longer"][..]),
        ("b", 90., &["I"][..]),
        ("c", 120., &["A longer"][..]),
    ] {
        let target = names.group(key);
        let m = out.text_metrics(&target)?;
        assert_eq!(m.line_count(), words.len());
        assert_eq!(out.drawn_element(&target)?.ink_bounds(), m.visible_bounds());
        for (i, (line, word)) in m.lines().iter().zip(words).enumerate() {
            let y = if i == 0 { top } else { 60. };
            let path = line.path().unwrap();
            let width = advance(word)?;
            assert_eq!((path.part(), path.source_contour()), (i, i));
            assert_eq!(path.interval(), (0., width));
            let hit = |x| -> Result<_> {
                Ok(frame
                    .hit_test((x, y))?
                    .iter()
                    .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke.group(key))))
            };
            assert!(!hit(width + 3.)? && hit(width + 5.)?, "{key} part {i}");
        }
    }
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&svg).unwrap();
    assert_eq!(svg.matches("aria-label=\"road name\"").count(), 2);
    assert_eq!(svg.matches("aria-label=\"edited name\"").count(), 1);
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
    let label = Element::pathtext(&road, text.clone())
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
    let error = base
        .clone()
        .add(label.part(2))?
        .render()
        .unwrap_err()
        .to_string();
    assert!(error.contains("missing pathtext part"), "{error}");
    let point = Path2D::new().move_to(10., 10.)?.line_to(10., 10.)?;
    let error = base
        .add(
            Element::pathtext(point, text)
                .continue_parts(true)
                .transform(Transform2D::figure_px()),
        )?
        .render()
        .unwrap_err()
        .to_string();
    assert!(error.contains("tangent"), "{error}");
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
fn start_ellipsis_can_unlock_the_next_part_before_shrinking() -> Result<()> {
    use lichtung_plot::text::{
        TextElision, TextEllipsis, TextFailure, TextFit, TextFitPriority, TextLayout, TextOverflow,
    };
    let style = lichtung_plot::Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .font_size(20.)?;
    let text = |source: &str| Text::new(source).style(style.clone());
    let width = |s| -> Result<_> { Ok(text(s).measure()?.lines()[0].advance()) };
    let suffix = "x\u{301}x";
    let path = Path2D::new()
        .move_to(-120., 30.)?
        .line_to(width(".WW ")?, 30.)?
        .move_to(0., 70.)?
        .line_to(60., 70.)?;
    let base = Plot::drawing().size(160, 100).add_named(
        Element::path(path).transform(Transform2D::figure_px()),
        "road",
    )?;
    let road = base.element_ref("road")?;
    let stroke = base.element_ref(ElementQuery::children(&road))?;
    let label = |marker: &str, priority| -> Result<_> {
        let policy = TextEllipsis::new(TextElision::Start)
            .marker(marker)
            .max_lines(None);
        let layout = TextLayout::default()
            .fit(TextFit::shrink_to(7.)?)
            .fit_priority(priority)
            .overflow(TextOverflow::ellipsis(policy, TextFailure::Error));
        let source = text(&format!("WWWWWW {suffix}")).layout(layout);
        base.clone().add_named(
            Element::pathtext(&road, source)
                .visible_only(true)
                .continue_parts(true)
                .gap(2.)?,
            "name",
        )
    };
    // Complete text cannot start at 20. A successful shrink must not admit the marker.
    let full = label("\u{10ffff}", TextFitPriority::ContentFirst)?;
    assert!(
        full.render()?
            .text_metrics(full.element_ref("name")?)?
            .font_size()
            < 20.
    );
    let plot = label(".", TextFitPriority::PreferredSizeFirst)?;
    let frame = plot.render_for_picking()?;
    let m = frame.output().text_metrics(plot.element_ref("name")?)?;
    assert_eq!(m.font_size().to_bits(), 20_f64.to_bits());
    assert_eq!(m.line_count(), 2);
    for (line, word) in m.lines().iter().zip([".WW ", suffix]) {
        assert_eq!(line.path().unwrap().interval(), (0., width(word)?));
    }
    let ink = |x| -> Result<_> {
        Ok(frame
            .hit_test((x, 70.))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke)))
    };
    assert!(!ink(width(suffix)? + 1.)? && ink(width(suffix)? + 3.)?);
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
    let continued = |path, overflow| -> Result<_> {
        let label = text(reading)?.layout(TextLayout::default().overflow(overflow));
        Ok(Element::pathtext(path, label)
            .transform(Transform2D::figure_px())
            .continue_parts(true))
    };
    // A reached fourth part would be invalid. The cap ends the route.
    let policy = TextEllipsis::new(TextElision::End)
        .marker("WWWWWW")
        .max_lines(Some(3));
    let capped = continued(
        guide.clone().move_to(0., 140.)?.line_to(0., 140.)?,
        TextOverflow::ellipsis(policy, TextFailure::Clip),
    )?;
    let mapped = text("W WWWW\nWW \nWWWW ")?
        .alt_text(reading)
        .layout(TextLayout::default().overflow(TextOverflow::clip()));
    let mapped = Element::pathtext(guide.clone(), mapped)
        .transform(Transform2D::figure_px())
        .line_parts([2, 1, 0])?;
    for (item, order) in [
        (continued(guide, TextOverflow::clip())?, [0, 1, 2]),
        (capped, [0, 1, 2]),
        (mapped, [2, 1, 0]),
    ] {
        let plot = base.clone().add_named(item, "label")?;
        let reference = plot.element_ref("label")?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let m = out.text_metrics(&reference)?;
        assert_eq!(m.line_count(), 3);
        for (line, index) in m.lines().iter().zip(order) {
            let (x, y, width, word) = parts[index];
            assert_eq!(line.path().unwrap().part(), index);
            let advance = text(word)?.measure()?.lines()[0].advance();
            assert_eq!(line.page_baseline(), Some([(x, y), (x + advance, y)]));
            assert_eq!(line.path().unwrap().interval(), (0., width));
            for dx in 0..100 {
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
        let replay = base.clone().add(piece)?.render()?;
        for native in [true, false] {
            let svg = replay.encode(Format::svg().preserve_text(native))?;
            let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
            assert_eq!(
                doc.descendants()
                    .filter(|n| n.attribute("aria-label") == Some(reading))
                    .count(),
                1
            );
        }
        assert_eq!(
            replay.encode(Format::png())?,
            expected.output().encode(Format::png())?
        );
    }
    Ok(())
}

#[test]
fn mandatory_lines_follow_their_parts_in_text_order_including_the_blank() -> Result<()> {
    let path = Path2D::new()
        .move_to(40., 20.)?
        .line_to(40., 170.)?
        .move_to(70., 90.)?
        .line_to(210., 90.)?
        .move_to(70., 120.)?
        .line_to(71., 120.)?
        .move_to(70., 150.)?
        .line_to(210., 150.)?;
    let style = TextRunStyle::default().font_size(20.)?.underline(true);
    let first = TextRun::from("A B").style(style.clone());
    let stack = TextRun::Math(r"1\\2".into()).style(style);
    let text =
        Text::runs(vec![first.clone(), "\r\n\u{2028}".into(), stack.clone()]).alt_text("one label");
    let place = |label: lichtung_plot::elements::PathText| {
        label.reverse(true).upright(true).normal_offset(4.)?.at(18.)
    };
    let base = Plot::drawing().size(240, 200);
    let item =
        place(Element::pathtext(path.clone(), text.clone()).transform(Transform2D::figure_px()))?
            .line_parts([3, 1, 0])?;
    let plot = base.clone().add_named(item, "label")?;
    let label = plot.element_ref("label")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&label)?;
    assert_eq!(metrics.line_count(), 3);
    let mut manual = base.clone();
    for (line, part) in [(first, 3), (stack, 0)] {
        let item = Element::pathtext(path.clone(), Text::runs(vec![line]))
            .transform(Transform2D::figure_px())
            .part(part);
        manual = manual.add(place(item)?)?;
    }
    let expected = manual.render_for_picking()?;
    for (line, part) in metrics.lines().iter().zip([3, 1, 0]) {
        let p = line.path().unwrap();
        assert_eq!((p.part(), p.source_contour()), (part, part));
        if part == 1 {
            assert!(p.units().is_empty() && line.ink_bounds().is_none());
            assert_eq!(line.page_baseline(), Some([(192., 94.); 2]));
        }
    }
    let piece = out.drawn_element(&label)?;
    assert_eq!(piece.ink_bounds(), metrics.visible_bounds());
    let replay = base.clone().add(piece)?.render()?;
    for native in [true, false] {
        let svg = replay.encode(Format::svg().preserve_text(native))?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        assert_eq!(
            doc.descendants()
                .filter(|n| n.attribute("aria-label") == Some("one label"))
                .count(),
            1
        );
        let tokens = doc
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text())
            .collect::<String>();
        assert_eq!(tokens, if native { "A B12" } else { "" });
    }
    assert_eq!(
        replay.encode(Format::png())?,
        expected.output().encode(Format::png())?
    );
    let roads = base.add_named(
        Element::path(path).transform(Transform2D::figure_px()),
        "road",
    )?;
    let road = roads.element_ref("road")?;
    let stroke = roads.element_ref(ElementQuery::children(&road))?;
    let item = place(Element::pathtext(road, text))?
        .line_parts([3, 1, 0])?
        .gap(3.)?;
    let plot = roads.add_named(item, "label")?;
    let frame = plot.render_for_picking()?;
    assert_eq!(
        frame.output().text_metrics(plot.element_ref("label")?)?,
        metrics
    );
    for (p, ink) in [
        ((192., 150.), false),
        ((192., 90.), true),
        ((40., 152.), false),
    ] {
        assert_eq!(
            frame
                .hit_test(p)?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&stroke)),
            ink
        );
    }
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
    for (parts, reason) in [
        (vec![0], "2 mandatory lines"),
        (vec![0, 1], "available length"),
        (vec![0, 2], "part 2"),
    ] {
        let error = render(label.clone().line_parts(parts)?)
            .unwrap_err()
            .to_string();
        assert!(error.contains(reason), "{error}");
    }
    let mapped = label.line_parts([0, 0])?;
    render(mapped.clone())?;
    assert!(render(mapped.clone().part(1)).is_err());
    assert!(render(mapped.continue_parts(true)).is_err());
    // A blank consumes an assignment, even at the edge of the block.
    let blanks = item(Text::new("\nA\n"));
    render(blanks.clone().line_parts([1, 0, 1])?)?;
    let missing = render(blanks.line_parts([1, 0, 2])?).unwrap_err();
    assert!(missing.to_string().contains("part 2"), "{missing}");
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
    let ids = plain.element_ref("plain")?;
    let plain = plain
        .edit_elements([ids.group("short")], [ElementEdit::visible(false)])?
        .render()?;
    assert!(plain.text_metrics(ids.group("b"))?.lines()[0]
        .path()
        .unwrap()
        .is_flipped());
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
    assert_eq!(
        out.text_metrics(names.group("a"))?,
        plain.text_metrics(ids.group("a"))?
    );
    for key in ["a", "b"] {
        let id = names.group(key);
        let metrics = out.text_metrics(&id)?;
        assert_eq!(metrics.line_count(), 3);
        assert_eq!(
            out.drawn_element(&id)?.ink_bounds(),
            metrics.visible_bounds()
        );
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
