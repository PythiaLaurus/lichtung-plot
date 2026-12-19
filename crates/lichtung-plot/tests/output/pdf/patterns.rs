use super::boxes;
use lichtung_plot::{
    composition::{ImageAsset, ObjectFit, Placement},
    coordinates::{Affine2D, DataClip, Transform2D},
    elements::Path2D,
    layout::Rect,
    output::{ExportRegion, Format, Graphics},
    style::{BlendMode, ColorStop, FillRule, LineCap, LineJoin, LinePattern, Paint, Stroke},
    Color, Element, Output, Plot, Result,
};

const RED: Color = Color::rgb(255, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 255);

fn strict() -> Format {
    Format::pdf().graphics(Graphics::VectorOnly)
}

fn block(paint: Paint) -> Result<Element> {
    Ok(Element::path(Path2D::rect(8., 8., 176., 112.)?)
        .no_stroke()
        .fill_paint(paint)
        .transform(Transform2D::figure_px()))
}

fn page(element: Element) -> Result<Output> {
    Plot::drawing().size(192, 128).add(element)?.render()
}

fn photo(alpha: u8) -> Result<Paint> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[0, 255, 0, alpha, 255, 0, 0, alpha])
        .unwrap();
    writer.finish().unwrap();
    Paint::tile_image(ImageAsset::from_png_bytes(&bytes)?, (16., 12.))
}

#[test]
fn hatch_is_a_single_coloured_cell_with_independent_alpha_and_clip() -> Result<()> {
    let hatch = Paint::hatch(0., 16., 6., RED.alpha(0.5)?)?
        .background(BLUE.alpha(0.25)?)?
        .origin((3., 2.))?;
    let mask = Path2D::rect(32., 20., 128., 80.)?
        .extend_path(&Path2D::rect(80., 40., 32., 40.)?)
        .fill_rule(FillRule::EvenOdd);
    let clip = DataClip::path(mask)?.transform(Transform2D::figure_px())?;
    let out = page(block(hatch)?.clip(clip))?;
    let pdf = out.encode(strict())?;
    assert_eq!(pdf, out.encode(Format::pdf().raster_dpi(600.))?);
    let text = String::from_utf8_lossy(&pdf);
    assert_eq!(text.matches("/PatternType 1").count(), 1);
    assert!(text.contains("/PaintType 1") && text.contains("/Pattern cs"));
    assert!(text.contains("/ca 0.5") && text.contains("/ca 0.25"));
    assert!(text.contains("W*") && !text.contains("/Image"));
    assert_eq!(boxes(&pdf, "/BBox"), [vec![0., 0., 16., 16.]]);
    assert_eq!(
        boxes(&pdf, "/Matrix"),
        [vec![0.75, 0., 0., -0.75, 2.25, 94.5]]
    );
    Ok(())
}

#[test]
fn nested_cell_keeps_shading_hatch_and_complementary_dashed_strokes() -> Result<()> {
    let gradient = Paint::linear(
        (0., 0.),
        (1., 0.),
        [
            ColorStop::new(0., RED.alpha(0.25)?)?,
            ColorStop::new(1., BLUE)?,
        ],
    )?;
    let child = Element::rect(-4., 0., 16., 16.)?
        .fill_paint(gradient)
        .stroke(Stroke::new(Paint::hatch(90., 8., 4., RED)?, 2.)?);
    let tile = Paint::tile_element(child, (16., 16.))?
        .origin((3., 5.))?
        .transform(Affine2D::matrix(2., 0., 0., 1., 2., 1.)?)?;
    let pen = Stroke::new(tile, 32.)?
        .pattern(LinePattern::dashes([32., 16.], 0.)?.gap_paint(Paint::hatch(0., 16., 6., BLUE)?));
    let path = Path2D::new().move_to(16., 64.)?.line_to(176., 64.)?;
    let el = Element::path(path)
        .transform(Transform2D::figure_px())
        .no_fill()
        .stroke(pen);
    let pdf = page(Element::group([el]).composite(0.5, BlendMode::Normal)?)?.encode(strict())?;
    let text = String::from_utf8_lossy(&pdf);
    assert_eq!(text.matches("/PatternType 1").count(), 3);
    assert!(text.contains("/ShadingType 2") && text.contains("/Luminosity"));
    assert!(text.contains("/Pattern CS") && !text.contains("/Image"));
    assert!(text.contains("[32 16] 0 d") && text.contains("[16 32] 16 d"));
    assert!(boxes(&pdf, "/Matrix").contains(&vec![2., 0., 0., 1., 5., 6.]));
    Ok(())
}

#[test]
fn vector_only_checks_the_painted_region_and_skips_invisible_images() -> Result<()> {
    let out = page(block(photo(128)?)?.name("sensor")?)?;
    let mut stream = b"before".to_vec();
    let error = out.write_to(&mut stream, strict()).unwrap_err();
    assert!(
        error.to_string().contains("pattern tile") && error.to_string().contains("sensor"),
        "{error}"
    );
    assert_eq!(stream, b"before");
    let crop = ExportRegion::rect(Rect::new(0., 0., 6., 96.)?);
    for pdf in [
        out.encode(strict().region(crop))?,
        page(block(photo(0)?)?)?.encode(strict())?,
        page(block(photo(128)?)?.opacity(0.)?)?.encode(strict())?,
    ] {
        assert!(!String::from_utf8_lossy(&pdf).contains("/Image"));
    }
    let tile = |x, opacity| -> Result<_> {
        let child = Element::rect(x, 2., 6., 6.)?
            .fill_paint(photo(255)?)
            .no_stroke()
            .opacity(opacity)?;
        page(block(Paint::tile_element(child, (16., 16.))?)?.name("sensor")?)
    };
    assert!(tile(5., 1.)?
        .encode(strict())
        .unwrap_err()
        .to_string()
        .contains("sensor"));
    tile(25., 1.)?.encode(strict())?;
    tile(5., 0.)?.encode(strict())?;
    let pdf = out.encode(Format::pdf().raster_dpi(600.))?;
    let text = String::from_utf8_lossy(&pdf);
    assert_eq!(text.matches("/PatternType 1").count(), 1);
    assert!(text.contains("/SMask") && text.contains("/Width 2") && text.contains("/Height 1"));
    Ok(())
}

#[test]
fn vector_only_rejects_exposed_edge_of_scaled_tile_pen() -> Result<()> {
    let line = Path2D::new().move_to(8., 24.)?.line_to(85., 24.)?;
    let source = page(
        Element::path(line)
            .no_fill()
            .stroke(Stroke::new(photo(255)?, 8.)?)
            .transform(Transform2D::figure_px()),
    )?;
    let base = Plot::drawing().size(192, 128).render()?;
    let scaled = base.compose([
        Placement::boxed(&source, Rect::new(0., 0., 384., 256.)?)?.fit(ObjectFit::Fill)
    ])?;
    let strip =
        |y| -> Result<_> { Ok(strict().region(ExportRegion::rect(Rect::new(32., y, 64., 4.)?))) };
    // The centre is at 48. The final width is 16, not the unplaced 8.
    let error = scaled.encode(strip(40.)?).unwrap_err();
    assert!(error.to_string().contains("pattern tile"), "{error}");
    scaled.encode(strip(32.)?)?;
    let svg = Format::svg().graphics(Graphics::VectorOnly);
    let edge = ExportRegion::rect(Rect::new(32., 40., 64., 4.)?);
    assert!(scaled.encode(svg.region(edge)).is_err());

    let dashed = |cycle, phase| -> Result<_> {
        page(
            Element::path(Path2D::new().move_to(8., 24.)?.line_to(85., 24.)?)
                .no_fill()
                .stroke(
                    Stroke::new(photo(255)?, 4.)?
                        .cap(LineCap::Butt)
                        .pattern(LinePattern::dashes(cycle, phase)?),
                )
                .transform(Transform2D::figure_px()),
        )
    };
    let band = |x| Rect::new(x, 22., 4., 4.).map(ExportRegion::rect);
    // Both cycles start with ten painted pixels and a twenty-pixel gap.
    for line in [
        dashed([10., 4., 0., 16.], 0.)?,
        dashed([0., 4., 10., 16.], 4.)?,
    ] {
        line.encode(strict().region(band(24.)?))?;
        assert!(line.encode(strict().region(band(12.)?)).is_err());
    }
    dashed([0., 1e-7, 0., 1e-7], 0.)?.encode(strict())?;

    // A square cap immediately before a turn extends past the bevel.
    let corner = Path2D::new()
        .move_to(0., 64.)?
        .line_to(64., 64.)?
        .line_to(64., 128.)?;
    let stroke = Stroke::new(photo(255)?, 40.)?
        .cap(LineCap::Square)
        .join(LineJoin::Bevel)
        .pattern(LinePattern::dashes([63., 100.], 0.)?);
    let out = page(
        Element::path(corner)
            .no_fill()
            .stroke(stroke)
            .transform(Transform2D::figure_px()),
    )?;
    let crop = ExportRegion::rect(Rect::new(78., 45., 4., 4.)?);
    assert!(out.encode(strict().region(crop)).is_err());
    Ok(())
}

#[test]
fn svg_image_sampling_includes_each_cell_transform_and_placement_once() -> Result<()> {
    let asset=ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><rect width="4" height="4" fill="red"/></svg>"#)?;
    let inner = Paint::tile_image(asset, (8., 4.))?.transform(Affine2D::scale(2., 1.)?)?;
    let child = Element::rect(0., 0., 32., 16.)?
        .fill_paint(inner)
        .no_stroke();
    let tile = Paint::tile_element(child, (32., 16.))?.transform(Affine2D::scale(1., 3.)?)?;
    let source = page(block(tile)?)?;
    let base = Plot::drawing().size(192, 128).render()?;
    let placed = base.compose([
        Placement::boxed(&source, Rect::new(16., 16., 96., 96.)?)?.fit(ObjectFit::Fill)
    ])?;
    assert!(placed
        .encode(strict())
        .unwrap_err()
        .to_string()
        .contains("pattern tile"));
    let pdf = placed.encode(Format::pdf().raster_dpi(192.))?;
    let text = String::from_utf8_lossy(&pdf);
    assert_eq!(text.matches("/PatternType 1").count(), 2);
    assert!(
        text.contains("/Width 16") && text.contains("/Height 18"),
        "{text}"
    );
    Ok(())
}

#[test]
fn unsupported_visible_tile_children_fail_before_publication() -> Result<()> {
    let rect = Element::rect(0., 0., 8., 8.)?;
    let text = Element::text("tile");
    let image = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><rect width="4" height="4" fill="red"/></svg>"#)?;
    for (child, reason) in [
        (text.clone(), "text"),
        (
            Element::group([rect.clone(), Element::group([text])]),
            "text",
        ),
        (
            Element::group([rect.clone(), Element::image_asset(image)]),
            "image",
        ),
        (
            rect.clone()
                .clip(DataClip::path(Path2D::rect(1., 1., 2., 2.)?)?),
            "clip",
        ),
        (
            Element::group([rect.clone()]).composite(0.5, BlendMode::Multiply)?,
            "blend modes",
        ),
        (
            rect.clone()
                .path_effects([lichtung_plot::style::PathEffect::shadow(RED, (1., 1.))?]),
            "effects",
        ),
        (Element::group([rect, Element::line()]), "geometry"),
    ] {
        let tile = Paint::tile_element(child, (16., 16.))?;
        let error = page(block(tile)?).expect_err("incomplete tile").to_string();
        assert!(
            error.contains("tile_element") && error.contains(reason),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn positioned_lettering_can_be_frozen_as_vector_geometry() -> Result<()> {
    let glyph = lichtung_plot::Text::new("A").outline()?;
    let letter = Element::path(glyph)
        .offset(2., 20.)?
        .fill_paint(RED)
        .no_stroke();
    let pdf = page(block(Paint::tile_element(letter, (32., 24.))?)?)?.encode(strict())?;
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/PatternType 1") && text.contains("1 0 0 rg"));
    assert!(!text.contains("/Image"));
    Ok(())
}

#[test]
fn tile_skips_hidden_branches_and_paints_point_outline_and_gap() -> Result<()> {
    let pen = Stroke::new(RED, 2.)?.pattern(LinePattern::dashes([3., 2.], 0.)?.gap_paint(BLUE));
    let point = Element::point_at(8., 8.)?.no_fill().point_outline(pen);
    let cell = Element::group([
        Element::group([Element::text("hidden")]).visible(false),
        point,
    ]);
    let pdf = page(block(Paint::tile_element(cell, (16., 16.))?)?)?.encode(strict())?;
    let text = String::from_utf8_lossy(&pdf);
    assert!(
        text.contains("[3 2] 0 d") && text.contains("[2 3] 2 d"),
        "{text}"
    );
    Ok(())
}

#[test]
fn primary_dash_gap_propagates_nested_tile_failure() -> Result<()> {
    use lichtung_plot::{
        elements::{ElementEdit, ElementQuery, ElementRole, LayerSlot},
        NumericValues,
    };
    let plot = Plot::line_path(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .show_markers(false);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let road = plot.element_ref(ElementQuery::children(&root).role(ElementRole::Line))?;
    let inner = Paint::tile_element(Element::text("tile"), (16., 16.))?;
    let cell = Element::group([
        Element::rect(0., 0., 4., 4.)?,
        Element::rect(4., 4., 8., 8.)?.fill_paint(inner),
    ]);
    let gap = Paint::tile_element(cell, (16., 16.))?;
    let pen = Stroke::new(RED, 4.)?.pattern(LinePattern::dashes([8., 8.], 0.)?.gap_paint(gap));
    let plot = plot.edit_elements([road], [ElementEdit::stroke(pen)])?;
    let error = plot
        .render()
        .expect_err("incomplete primary gap")
        .to_string();
    assert!(
        error.contains("tile_element") && error.contains("text"),
        "{error}"
    );
    Ok(())
}

#[test]
fn tile_opacity_composites_overlapping_paint_once() -> Result<()> {
    let gradient = Paint::linear(
        (0., 0.),
        (1., 0.),
        [ColorStop::new(0., RED)?, ColorStop::new(1., BLUE)?],
    )?;
    let leaf = Element::rect(0., 0., 12., 16.)?
        .fill_paint(gradient)
        .stroke(Stroke::new(RED, 4.)?)
        .opacity(0.5)?;
    let cover = Element::rect(8., 0., 8., 16.)?.fill_paint(RED).no_stroke();
    let tile = Paint::tile_element(Element::group([leaf, cover]).opacity(0.5)?, (16., 16.))?;
    let out = page(block(tile)?)?;
    let pdf = out.encode(strict())?;
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.matches("/Subtype /Form").count() >= 2 && !text.contains("/Subtype /Image"));
    let svg = out.encode(Format::svg())?;
    let xml = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let pattern = xml
        .descendants()
        .find(|n| n.has_tag_name("pattern"))
        .unwrap();
    assert_eq!(
        pattern
            .descendants()
            .filter(|n| n.attribute("opacity") == Some("0.5"))
            .count(),
        2
    );
    Ok(())
}
