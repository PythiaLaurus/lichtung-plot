use super::{block, first_image, BLUE, RED};
use lichtung_plot::{
    composition::{ImageAsset, ObjectFit, Placement},
    coordinates::{Affine2D, DataClip, Transform2D},
    elements::Path2D,
    layout::Rect,
    output::{ExportRegion, Format, Graphics},
    style::{FillRule, LinePattern, OpaqueColor, Paint, Stroke},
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
fn vector_tiles_keep_their_cell_frame_in_both_devices() -> Result<()> {
    let out = nested()?;
    for format in [Format::ps(), Format::eps()] {
        let strict = out.encode(format.clone().graphics(Graphics::VectorOnly))?;
        assert_eq!(strict, out.encode(format.raster_dpi(192.))?);
        let ps = std::str::from_utf8(&strict).unwrap();
        assert_eq!(ps.matches("/PatternType 1").count(), 2);
        assert!(ps.contains("/BBox [0 0 8 8] /XStep 8 /YStep 8"));
        assert!(ps.contains("eoclip"));
        assert!(!ps.contains("/ImageType"));
    }
    Ok(())
}

#[test]
fn transparent_cells_use_the_underlying_picture_and_leave_cell_gaps_clear() -> Result<()> {
    let paint = stripes(RED.alpha(0.5)?)?;
    let out = sheet(paint.clone())?;
    let bare = Plot::drawing()
        .size(160, 64)
        .add(pattern(paint)?)?
        .render()?;
    for format in [Format::ps(), Format::eps()] {
        let mut stream = b"prior".to_vec();
        let error = out
            .write_to(&mut stream, format.clone().graphics(Graphics::VectorOnly))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("pattern tile") && error.contains("vector_only"),
            "{error}"
        );
        let mixed = format.transparent(true).raster_dpi(192.);
        let error = bare
            .write_to(&mut stream, mixed.clone())
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("matte") && error.contains("pattern tile"),
            "{error}"
        );
        assert_eq!(stream, b"prior");
        bare.encode(mixed.clone().matte(OpaqueColor::rgb(255, 255, 255)))?;
        let data = out.encode(mixed)?;
        let ps = std::str::from_utf8(&data).unwrap();
        assert!(ps.contains("/Width 288 /Height 96") && ps.contains("/ImageType 3"));
        let rows = first_image(ps);
        let stride = 36 + 288 * 3;
        assert_eq!(rows.len(), 96 * stride);
        let row = &rows[..stride];
        // Check the grid phase on opposite sides of a 256-sample block.
        for (x, rgb) in [(22, [128, 0, 128]), (150, [128, 128, 0])] {
            let col = (x - 8) * 2;
            assert_eq!(row[col / 8] & (128 >> (col % 8)), 0);
            assert_eq!(&row[36 + 3 * col..39 + 3 * col], rgb);
        }
        assert_ne!(row[1] & 128, 0);
    }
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
fn image_tiles_reuse_original_samples_and_admit_only_visible_dash_runs() -> Result<()> {
    let out = sheet(photo(255)?)?;
    let pen = scaled_pen(photo(255)?)?;
    for format in [Format::ps(), Format::eps()] {
        let mixed = out.encode(format.clone().raster_dpi(192.))?;
        let ps = std::str::from_utf8(&mixed).unwrap();
        assert!(ps.contains("/PatternType 1") && ps.contains("/Width 2 /Height 1"));
        assert!(!ps.contains("currentfile"));
        let strict = format.graphics(Graphics::VectorOnly);
        let mut stream = b"prior".to_vec();
        let err = out
            .write_to(&mut stream, strict.clone())
            .unwrap_err()
            .to_string();
        for key in ["page 1", "swatch", "pattern tile", "vector_only"] {
            assert!(err.contains(key), "{err}");
        }
        assert_eq!(stream, b"prior");
        let crop =
            |x, y| Rect::new(x, y, 4., 3.).map(|r| strict.clone().region(ExportRegion::rect(r)));
        // Centre at 48, scaled pen covers 40..56. The first run is at
        // 16..36 and the next starts at 76.
        assert!(pen.encode(crop(22., 40.)?).is_err());
        pen.encode(crop(22., 34.)?)?;
        pen.encode(crop(52., 40.)?)?;
        sheet(photo(0)?)?.encode(strict)?;
    }
    Ok(())
}

#[test]
fn scaled_pattern_strokes_honor_the_pen_envelope_and_dash_gaps() -> Result<()> {
    let opaque = scaled_pen(stripes(RED)?)?;
    let translucent = scaled_pen(stripes(RED.alpha(0.5)?)?)?;
    let region = |x, y| Rect::new(x, y, 4., 3.).map(ExportRegion::rect);
    for format in [Format::ps(), Format::eps()] {
        let strict = format.clone().graphics(Graphics::VectorOnly);
        let bytes = opaque.encode(strict.clone())?;
        let ps = std::str::from_utf8(&bytes).unwrap();
        assert!(ps.contains("/PatternType 1") && ps.contains("setdash"));
        assert!(!ps.contains("/ImageType"));
        translucent.encode(strict.clone().region(region(52., 40.)?))?;
        translucent.encode(strict.clone().region(region(16., 34.)?))?;
        let edge = region(16., 40.)?;
        let err = translucent.encode(strict.region(edge.clone())).unwrap_err();
        assert!(err.to_string().contains("pattern tile"), "{err}");
        let bytes = translucent.encode(
            format
                .region(edge)
                .matte(OpaqueColor::rgb(0, 0, 255))
                .transparent(true)
                .raster_dpi(192.),
        )?;
        let ps = std::str::from_utf8(&bytes).unwrap();
        assert!(ps.contains("/Width 8 /Height 6"));
        assert_eq!(first_image(ps), [128, 0, 128].repeat(8 * 6));
    }
    Ok(())
}

#[test]
fn image_tile_alpha_and_dependent_vector_tiles_compose_in_order() -> Result<()> {
    let photo = sheet(photo(128)?)?;
    let overlay = Plot::drawing()
        .size(160, 64)
        .add(block(0., 0., 160., 64., BLUE)?)?
        .add(pattern(stripes(RED)?)?)?
        .add(block(
            16.,
            16.,
            128.,
            32.,
            Color::rgb(0, 255, 0).alpha(0.5)?,
        )?)?
        .render()?;
    for format in [Format::ps(), Format::eps()] {
        let mixed = format.raster_dpi(192.).transparent(true);
        let data = photo.encode(mixed.clone())?;
        let pixels = first_image(std::str::from_utf8(&data).unwrap());
        assert_eq!(pixels.len(), 288 * 96 * 3);
        // The crop starts halfway through a repetition. Check the
        // interpolated transition, then the two solid colour regions.
        assert_eq!(&pixels[..3], [60, 68, 127]);
        assert_eq!(&pixels[30..33], [0, 128, 127]);
        assert_eq!(&pixels[60..63], [128, 0, 127]);
        let data = overlay.encode(mixed)?;
        let ps = std::str::from_utf8(&data).unwrap();
        assert!(ps.contains("/PatternType 1") && ps.contains("/Width 256 /Height 64"));
        let pixels = first_image(ps);
        assert_eq!(&pixels[..3], [0, 128, 128]);
        assert_eq!(&pixels[24..27], [128, 128, 0]);
    }
    Ok(())
}
