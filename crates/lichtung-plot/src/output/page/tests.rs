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
            PublicationItem::Stroke { paint, style, .. } => pens.push((
                paint.opaque_srgb8(),
                style.cap,
                style.dashes.clone(),
                style.dash_offset,
            )),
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
    for item in page.items() {
        match item {
            PublicationItem::Image { rect, sampling, .. } => images.push((rect.left(), sampling)),
            PublicationItem::Fill { path, .. }
                if path.verbs().any(|v| matches!(v, PathVerb::Arc(_))) =>
            {
                assert_eq!(images.len(), 1);
                marker = true;
            }
            PublicationItem::GlyphRun {
                source: "AΩ",
                font,
                glyphs,
                ..
            } => {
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
