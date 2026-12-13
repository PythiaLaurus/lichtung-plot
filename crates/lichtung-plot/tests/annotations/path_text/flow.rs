//! A continuation has one owner and one paragraph, but a fresh pen per part.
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
