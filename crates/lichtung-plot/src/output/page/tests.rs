use super::{PathVerb, PublicationItem, PublicationPage};
use crate::composition::{ImageAsset, ImageRendering, Placement};
use crate::coordinates::{DataClip, Transform2D};
use crate::elements::Path2D;
use crate::layout::PaintRole;
use crate::style::{BlendMode, FillRule, LineCap, LinePattern, Stroke};
use crate::{Color, Element, NumericFormat, NumericValues, Plot, Result};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

fn black(path: Path2D) -> Element {
    Element::path(path)
        .transform(Transform2D::figure_px())
        .fill_paint(Color::rgb(0, 0, 0))
        .no_stroke()
}

#[test]
fn mask_printer_reads_compound_fills_after_output_drop() -> Result<()> {
    fn shared<T: Send + Sync>() {}
    shared::<PublicationPage>();
    let ring = Path2D::rect(10., 20., 60., 50.)?
        .extend_path(&Path2D::rect(20., 30., 20., 20.)?)
        .fill_rule(FillRule::EvenOdd);
    let page = Plot::drawing()
        .size(192, 96)
        .add(black(ring))?
        .render()?
        .publication_page()?;
    assert_eq!(page.size_css_px(), (192., 96.));
    let mut rings = 0;
    for item in page.items() {
        let PublicationItem::Fill {
            path, paint, rule, ..
        } = item
        else {
            panic!("unexpected mask operation: {item:?}")
        };
        match paint.opaque_srgb8() {
            Some([0, 0, 0]) => {
                assert_eq!(rule, FillRule::EvenOdd);
                assert_eq!(
                    path.verbs()
                        .filter(|v| matches!(v, PathVerb::Close))
                        .count(),
                    2
                );
                rings += 1;
            }
            Some([255, 255, 255]) => {}
            _ => panic!("non-binary ink"),
        }
    }
    assert_eq!(rings, 1);
    assert!(page.fonts().is_empty() && page.images().is_empty());
    Ok(())
}

#[test]
fn clip_and_opacity_scope_both_paints_and_the_gap_pen() -> Result<()> {
    let mask = Path2D::rect(0., 0., 100., 100.)?
        .extend_path(&Path2D::rect(60., 60., 5., 5.)?)
        .fill_rule(FillRule::EvenOdd);
    let clip = DataClip::path(mask)?.transform(Transform2D::figure_px())?;
    let pen = Stroke::new(Color::rgb(230, 0, 0), 3.)?
        .cap(LineCap::Round)
        .pattern(LinePattern::dashes([7., 3.], 2.)?.gap_paint(Color::rgb(0, 0, 230)));
    let shape = black(Path2D::rect(10., 20., 30., 40.)?).stroke(pen);
    let group = Element::group([shape, black(Path2D::rect(20., 30., 30., 30.)?)])
        .composite(0.5, BlendMode::Multiply)?
        .clip(clip);
    let page = Plot::drawing()
        .size(120, 120)
        .add(group)?
        .render()?
        .publication_page()?;
    let mut stack = Vec::new();
    let mut fills = 0;
    let mut pens = Vec::new();
    for item in page.items() {
        match item {
            PublicationItem::PushClip {
                rule: FillRule::EvenOdd,
                ..
            } => stack.push("clip"),
            PublicationItem::PushGroup {
                opacity: 0.5,
                blend: BlendMode::Multiply,
                ..
            } => stack.push("group"),
            PublicationItem::PushTransform(_)
            | PublicationItem::PushGroup { .. }
            | PublicationItem::PushClip { .. } => stack.push("other"),
            PublicationItem::Pop => {
                stack.pop().unwrap();
            }
            PublicationItem::Fill { paint, .. } if paint.opaque_srgb8() == Some([0; 3]) => {
                assert!(stack.contains(&"group") && stack.contains(&"clip"));
                fills += 1;
            }
            PublicationItem::Stroke { paint, style, .. } => {
                assert!(stack.contains(&"group") && stack.contains(&"clip"));
                pens.push((
                    paint.opaque_srgb8(),
                    style.cap,
                    style.dashes.clone(),
                    style.dash_offset,
                ));
            }
            _ => {}
        }
    }
    assert!(stack.is_empty());
    assert_eq!(fills, 2);
    assert_eq!(
        pens,
        [
            (Some([0, 0, 230]), LineCap::Butt, vec![3., 7.], 5.),
            (Some([230, 0, 0]), LineCap::Round, vec![7., 3.], 2.)
        ]
    );
    Ok(())
}

#[test]
fn composition_interleaves_pixels_and_retained_glyphs_without_formatting_again() -> Result<()> {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let base = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [1., 2.]),
    )
    .size_with_unit(210., 148., crate::layout::SizeUnit::Millimeter)?
    .title("AΩ")
    .x_tick_format(NumericFormat::default().value_function(move |context| {
        counter.fetch_add(1, Ordering::Relaxed);
        context.format_builtin()
    }))
    .render()?;
    let count = calls.load(Ordering::Relaxed);
    assert!(count > 0);
    let cut = base
        .layout_report()?
        .boundaries()
        .iter()
        .find(|gap| {
            gap.ahead()
                .is_some_and(|batch| matches!(batch.role(), PaintRole::Primary | PaintRole::Body))
        })
        .unwrap();
    let uri = crate::render::pixel_field::encode_rgba8_png_data_uri(1, 1, &[5, 7, 11, 123])?;
    let (_, bytes) = crate::composition::read_data_uri(&uri)?;
    let image = ImageAsset::from_png_bytes(&bytes)?;
    let composed = base.compose([
        Placement::at(&image, (20., 25.))?
            .image_rendering(ImageRendering::CrispEdges)
            .at_boundary(cut.clone()),
        Placement::at(&image, (35., 25.))?,
    ])?;
    let page = composed.output().publication_page()?;
    let (w, h) = page.size_css_px();
    assert_eq!((w, h), (base.width(), base.height()));
    assert_eq!(page.physical_size(), base.physical_size());
    let Some(PublicationItem::Fill { path, .. }) = page.items().next() else {
        panic!("missing paper")
    };
    assert!(path.verbs().any(|v| v == PathVerb::LineTo(w, h)));
    assert_eq!(page.images().len(), 1);
    assert_eq!(page.images()[0].as_bytes(), bytes);
    assert_eq!(page.images()[0].decode_srgba8()?.2, [5, 7, 11, 123]);
    assert!(page.description().contains("AΩ"));
    let mut images = Vec::new();
    let mut glyph = false;
    let mut marker = false;
    for (index, item) in page.items().enumerate() {
        let node = page
            .item_node(index)
            .and_then(|i| page.accessibility().node(i));
        match item {
            PublicationItem::Image { rect, sampling, .. } => {
                assert_eq!(node.unwrap().placement(), Some(images.len()));
                images.push((rect.left(), sampling));
            }
            PublicationItem::Fill { path, .. }
                if path.verbs().any(|v| matches!(v, PathVerb::Arc(_))) =>
            {
                assert_eq!(images.len(), 1);
                assert_eq!(node.unwrap().omitted_markers(), 2);
                marker = true;
            }
            PublicationItem::GlyphRun {
                source: "AΩ",
                font,
                glyphs,
                ..
            } => {
                assert_eq!(node.unwrap().label(), Some("AΩ"));
                assert!(page
                    .fonts()
                    .iter()
                    .any(|f| f.file_digest() == font.file_digest()
                        && f.face_index() == font.face_index()));
                for g in glyphs {
                    assert!("AΩ".is_char_boundary(g.cluster as usize));
                    assert!(g.glyph_id > 0 && g.outline.verbs().len() > 0);
                    assert!(g.position().0 > 0. && g.position().1 > 0.);
                    glyph = true;
                }
            }
            _ => {}
        }
    }
    assert_eq!(
        images,
        [
            (20., ImageRendering::CrispEdges),
            (35., ImageRendering::Auto)
        ]
    );
    assert!(marker && glyph);
    assert_eq!(calls.load(Ordering::Relaxed), count);
    Ok(())
}

#[test]
fn tile_keeps_its_own_image_and_translucent_gradient_is_not_solid() -> Result<()> {
    use super::PublicationPaint;
    use crate::style::{ColorStop, Paint};
    let uri = crate::render::pixel_field::encode_rgba8_png_data_uri(1, 1, &[40, 60, 80, 100])?;
    let (_, bytes) = crate::composition::read_data_uri(&uri)?;
    let asset = ImageAsset::from_png_bytes(&bytes)?;
    let tile = Paint::tile_image(asset, (6., 8.))?;
    let stops = [
        ColorStop::new(0., Color::rgb(0, 0, 0))?,
        ColorStop::new(1., Color::rgba(0, 0, 0, 0.25)?)?,
    ];
    let fade = Paint::linear((0., 0.), (1., 0.), stops)?;
    let page = Plot::drawing()
        .size(120, 96)
        .add(black(Path2D::rect(10., 10., 50., 40.)?).fill_paint(tile))?
        .add(black(Path2D::rect(40., 30., 50., 40.)?).fill_paint(fade))?
        .render()?
        .publication_page()?;
    assert_eq!(page.images().len(), 1);
    let mut paints = Vec::new();
    for item in page.items() {
        match item {
            PublicationItem::Fill {
                paint: PublicationPaint::Tile(tile),
                ..
            } => {
                assert_eq!(tile.size, (6., 8.));
                let mut cell = tile.items();
                let Some(PublicationItem::Image { image, .. }) = cell.next() else {
                    panic!("missing tile resource")
                };
                assert_eq!(image.as_bytes(), bytes);
                assert_eq!(cell.len(), 0);
                paints.push("tile");
            }
            PublicationItem::Fill {
                paint: paint @ PublicationPaint::Linear { stops: actual, .. },
                ..
            } => {
                assert_eq!(paint.opaque_srgb8(), None);
                assert_eq!(actual, &stops);
                paints.push("fade");
            }
            PublicationItem::Image { .. } => panic!("tile leaked into page marks"),
            _ => {}
        }
    }
    assert_eq!(paints, ["tile", "fade"]);
    Ok(())
}

#[test]
fn sub_millionth_controls_and_clip_survive_frozen_translation() -> Result<()> {
    let delta = 1. / 4_194_304.;
    let path = Path2D::new()
        .move_to(12. + delta, 8.)?
        .cubic_to(30., 9. + delta, 55. - delta, 40., 61., 18.)?
        .line_to(60., 50.)?
        .close();
    let mask = Path2D::new()
        .move_to(10., 6. + delta)?
        .quad_to(80. - delta, 2., 75., 52.)?
        .line_to(10., 53.)?
        .close()
        .fill_rule(FillRule::EvenOdd);
    let clip = DataClip::path(mask)?.transform(Transform2D::figure_px())?;
    let plot = Plot::drawing()
        .size(128, 96)
        .add_named(black(path).clip(clip), "ink")?;
    let out = plot.render()?;
    let piece = out.drawn_element(&plot.element_ref("ink")?)?;
    let shifted = Plot::drawing()
        .size(128, 96)
        .add(Element::frozen(piece).offset(3., 4.)?)?
        .render()?;
    for (output, dx, dy) in [(&out, 0., 0.), (&shifted, 3., 4.)] {
        let page = output.publication_page()?;
        let actual = page
            .items()
            .filter_map(|item| match item {
                PublicationItem::PushClip {
                    path,
                    rule: FillRule::EvenOdd,
                } => Some(path.verbs().collect::<Vec<_>>()),
                PublicationItem::Fill { path, paint, .. }
                    if paint.opaque_srgb8() == Some([0; 3]) =>
                {
                    Some(path.verbs().collect())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            [
                vec![
                    PathVerb::MoveTo(10. + dx, 6. + delta + dy),
                    PathVerb::QuadTo(80. - delta + dx, 2. + dy, 75. + dx, 52. + dy),
                    PathVerb::LineTo(10. + dx, 53. + dy),
                    PathVerb::Close,
                ],
                vec![
                    PathVerb::MoveTo(12. + delta + dx, 8. + dy),
                    PathVerb::CubicTo(
                        30. + dx,
                        9. + delta + dy,
                        55. - delta + dx,
                        40. + dy,
                        61. + dx,
                        18. + dy
                    ),
                    PathVerb::LineTo(60. + dx, 50. + dy),
                    PathVerb::Close,
                ]
            ]
        );
    }
    Ok(())
}

#[test]
fn scientific_markers_are_inside_the_projected_domain_with_its_hole() -> Result<()> {
    use crate::coordinates::{CoordinateFrame, Coordinates, Domain2D};
    let edge = 1. / 3.;
    let domain = Domain2D::polygon(
        vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        vec![vec![[edge, edge], [edge, 0.6], [0.6, 0.6], [0.6, edge]]],
    )?;
    let coords = Coordinates::affine([[1., 0.], [0., 1.]], [0., 0.], Some(domain))?
        .frame(CoordinateFrame::Domain)
        .projected_window((0., 1.), (0., 1.))?;
    let page = Plot::scatter(
        NumericValues::new("x", [0.1, 0.9]),
        NumericValues::new("y", [0.2, 0.8]),
    )
    .size(503, 371)
    .coordinates(coords)
    .render()?
    .publication_page()?;
    let mut stack = Vec::new();
    let mut count = 0;
    for item in page.items() {
        match item {
            PublicationItem::PushClip {
                path,
                rule: FillRule::EvenOdd,
            } => {
                let starts = path
                    .verbs()
                    .filter_map(|v| match v {
                        PathVerb::MoveTo(x, y) => Some((x, y)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(starts.len(), 2);
                let right = path
                    .verbs()
                    .filter_map(|v| match v {
                        PathVerb::LineTo(x, _) => Some(x),
                        _ => None,
                    })
                    .fold(f64::NEG_INFINITY, f64::max);
                let want = starts[0].0 + (right - starts[0].0) * edge;
                assert!((starts[1].0 - want).abs() < 1e-10, "{starts:?} {want}");
                stack.push(true);
            }
            PublicationItem::PushTransform(_)
            | PublicationItem::PushClip { .. }
            | PublicationItem::PushGroup { .. } => stack.push(false),
            PublicationItem::Pop => {
                stack.pop().unwrap();
            }
            PublicationItem::Fill { path, .. }
                if path.verbs().any(|v| matches!(v, PathVerb::Arc(_))) =>
            {
                assert!(stack.contains(&true));
                count += 1;
            }
            _ => {}
        }
    }
    assert!(stack.is_empty());
    assert_eq!(count, 2);
    Ok(())
}

#[test]
fn dash_lengths_and_complementary_phase_use_the_scaled_cycle() -> Result<()> {
    let delta = 1. / 8_388_608.;
    let pen = Stroke::new(Color::rgb(1, 2, 3), 2.)?.pattern(
        LinePattern::dashes([1. + delta, 2. - delta], 0.5)?
            .dash_unit(crate::style::DashUnit::LineWidth)
            .gap_paint(Color::rgb(3, 2, 1)),
    );
    let out = Plot::drawing()
        .size(128, 96)
        .add(
            Element::path(Path2D::new().move_to(5., 6.)?.line_to(90., 20.)?)
                .transform(Transform2D::figure_px())
                .no_fill()
                .stroke(pen),
        )?
        .render()?;
    let page = out.publication_page()?;
    let pens = page
        .items()
        .filter_map(|item| match item {
            PublicationItem::Stroke { style, .. } => {
                Some((style.dashes.clone(), style.dash_offset))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let (on, off) = (2. + 2. * delta, 4. - 2. * delta);
    assert_eq!(pens, [(vec![off, on], 1. + off), (vec![on, off], 1.)]);
    Ok(())
}

#[test]
fn rotated_frame_and_both_decorations_surround_the_glyphs() -> Result<()> {
    use crate::style::{Paint, StyleOverride};
    use crate::text::{TextFrame, TextLayout, TextRotation};
    use crate::{Text, TextRun, TextRunStyle};
    let ink = Color::rgb(75, 2, 203);
    let frame = TextFrame::pill()
        .stroke(StyleOverride::Disabled)
        .fill(Paint::solid(Color::rgb(42, 190, 87)));
    let layout = TextLayout::default()
        .frame(frame)
        .rotation(TextRotation::degrees(30.)?);
    let label = Text::runs(vec![TextRun::from("ABC").style(
        TextRunStyle::default()
            .color(ink)
            .underline(true)
            .strikethrough(true),
    )])
    .layout(layout);
    let page = Plot::drawing()
        .size(192, 120)
        .add(Element::text(label).at((80., 60.), Transform2D::figure_px())?)?
        .render()?
        .publication_page()?;
    let mut marks = vec![];
    for item in page.items() {
        match item {
            PublicationItem::Fill { paint, path, .. }
                if paint.opaque_srgb8() == Some([42, 190, 87]) =>
            {
                assert!(path.verbs().any(|v| matches!(v, PathVerb::CubicTo(..))));
                marks.push("frame");
            }
            PublicationItem::GlyphRun { paint, glyphs, .. } if paint == ink => {
                assert_eq!(glyphs.len(), 3);
                marks.push("glyphs");
            }
            PublicationItem::Fill { paint, path, .. }
                if paint.opaque_srgb8() == Some([75, 2, 203]) =>
            {
                let mut verbs = path.verbs();
                let (Some(PathVerb::MoveTo(x, y)), Some(PathVerb::LineTo(a, b))) =
                    (verbs.next(), verbs.next())
                else {
                    panic!("missing rule edge")
                };
                assert!((b - y).abs() > 0. && (a - x).abs() > 0.);
                marks.push("rule");
            }
            _ => {}
        }
    }
    assert_eq!(marks, ["frame", "glyphs", "rule", "rule"]);
    Ok(())
}

#[test]
fn transparent_pages_keep_logical_indices_when_paper_is_omitted() -> Result<()> {
    let out = Plot::drawing().title("Heading").render()?;
    let ordinary = out.publication_page()?;
    let transparent = out.device_page(true)?;
    let owners = |p: &PublicationPage| {
        p.items()
            .enumerate()
            .filter_map(|(i, _)| p.item_node(i))
            .collect::<Vec<_>>()
    };
    assert!(ordinary.items().len() > transparent.items().len());
    assert!(!owners(&ordinary).is_empty());
    assert_eq!(owners(&ordinary), owners(&transparent));
    Ok(())
}
