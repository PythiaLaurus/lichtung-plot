use super::{block, first_image, BLUE, RED};
use lichtung_plot::{
    composition::{ImageAsset, ObjectFit, Placement},
    coordinates::{Affine2D, DataClip, Transform2D},
    elements::Path2D,
    layout::Rect,
    output::{ExportRegion, Format, Graphics},
    style::{FillRule, LinePattern, Paint, Stroke},
    Color, Element, Output, Plot, Result,
};

fn photo(alpha: u8) -> Result<Paint> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[255, 0, 0, alpha, 0, 255, 0, alpha])
        .unwrap();
    writer.finish().unwrap();
    Paint::tile_image(ImageAsset::from_png_bytes(&bytes)?, (16., 8.))
}

fn stripes(color: Color) -> Result<Paint> {
    // The negative extent must be clipped to the cell, with no wrap to
    // the right half. The period in page coordinates is 16 by 8.
    Paint::tile_element(
        Element::rect(-4., 0., 8., 8.)?
            .fill_paint(color)
            .no_stroke(),
        (8., 8.),
    )?
    .transform(Affine2D::scale(2., 1.)?)?
    .origin((2., 0.))
}

fn pattern(paint: Paint) -> Result<Element> {
    Ok(block(8., 8., 144., 48., RED)?.fill_paint(paint))
}

fn sheet(paint: Paint) -> Result<Output> {
    Plot::drawing()
        .size(160, 64)
        .add(block(0., 0., 80., 64., BLUE)?)?
        .add(block(80., 0., 80., 64., Color::rgb(0, 255, 0))?)?
        .add(pattern(paint)?.name("swatch")?)?
        .render()
}

fn nested() -> Result<Output> {
    let tile = Paint::tile_element(
        Element::rect(0., 0., 32., 8.)?
            .fill_paint(stripes(RED)?)
            .no_stroke(),
        (32., 8.),
    )?;
    let ring = Path2D::rect(8., 8., 144., 48.)?
        .extend_path(&Path2D::rect(32., 24., 32., 16.)?)
        .fill_rule(FillRule::EvenOdd);
    let clip = DataClip::path(ring)?.transform(Transform2D::figure_px())?;
    Plot::drawing()
        .size(160, 64)
        .add(block(0., 0., 160., 64., BLUE)?)?
        .add(pattern(tile)?.clip(clip))?
        .render()
}

#[test]
fn nested_vector_patterns_keep_the_inner_cell_boundary() -> Result<()> {
    let bytes = nested()?.encode(Format::ps().graphics(Graphics::VectorOnly))?;
    let ps = std::str::from_utf8(&bytes).unwrap();
    assert_eq!(ps.matches("/PatternType 1").count(), 2);
    assert!(ps.contains("/BBox [0 0 8 8] /XStep 8 /YStep 8"));
    Ok(())
}

#[test]
fn a_partial_stripe_does_not_wrap_onto_the_empty_half_of_its_cell() -> Result<()> {
    let out = sheet(stripes(RED.alpha(0.5)?)?)?;
    let data = out.encode(Format::ps().transparent(true).raster_dpi(96.))?;
    let ps = std::str::from_utf8(&data).unwrap();
    assert!(ps.contains("/ImageType 3"));
    let mask = first_image(ps);
    // Origin x=2, period 16. At the crop origin x=8 the stripe has two pixels left.
    assert_eq!(mask[0] & 0b1110_0000, 0b0010_0000);
    Ok(())
}

fn scaled_pen(paint: Paint) -> Result<Output> {
    let path = Element::path(Path2D::new().move_to(8., 24.)?.line_to(76., 24.)?)
        .no_fill()
        .stroke(Stroke::new(paint, 8.)?.pattern(LinePattern::dashes([10., 20.], 0.)?))
        .transform(Transform2D::figure_px());
    let src = Plot::drawing().size(96, 64).add(path)?.render()?;
    let base = Plot::drawing().size(160, 96).render()?;
    let scaled = base
        .compose([Placement::boxed(&src, Rect::new(0., 0., 192., 128.)?)?.fit(ObjectFit::Fill)])?;
    Ok(scaled.output().clone())
}

#[test]
fn image_pattern_reuses_the_original_two_samples_at_print_resolution() -> Result<()> {
    let bytes = sheet(photo(255)?)?.encode(Format::ps().raster_dpi(192.))?;
    let ps = std::str::from_utf8(&bytes).unwrap();
    assert!(ps.contains("/PatternType 1") && ps.contains("/Width 2 /Height 1"));
    assert!(!ps.contains("currentfile"));
    Ok(())
}

#[test]
fn a_translucent_pattern_needs_rasterization_only_inside_the_scaled_dash() -> Result<()> {
    let pen = scaled_pen(stripes(RED.alpha(0.5)?)?)?;
    let crop = |x| -> Result<_> {
        Ok(Format::eps()
            .graphics(Graphics::VectorOnly)
            .region(ExportRegion::rect(Rect::new(x, 40., 4., 3.)?)))
    };
    // The scaled stroke reaches y=40. The first dash ends at x=36.
    pen.encode(crop(52.)?)?;
    let err = pen.encode(crop(22.)?).unwrap_err();
    assert!(err.to_string().contains("pattern tile"), "{err}");
    Ok(())
}

#[test]
fn translucent_tile_blends_with_the_underlying_blue_layer() -> Result<()> {
    let crop = ExportRegion::rect(Rect::new(12., 12., 1., 1.)?);
    let bytes =
        sheet(photo(128)?)?.encode(Format::eps().transparent(true).region(crop).raster_dpi(96.))?;
    let pixels = first_image(std::str::from_utf8(&bytes).unwrap());
    // Both source samples have alpha 128 and no blue. Interpolation cannot
    // change the remaining blue contribution from the opaque backdrop.
    assert_eq!(pixels[2], 127);
    Ok(())
}
