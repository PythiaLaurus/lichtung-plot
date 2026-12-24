use super::{webp, PixelBuffer, Result};
use crate::{
    composition::{decode_raster_rgba8, Composite, ImageAsset},
    output::{format::Webp, Format, Pages, PixelFormat, RowOrder},
    Drawing,
};
use ::tiff::decoder::Decoder;
use std::io::Cursor;

#[test]
fn lossless_webp_preserves_colour_under_zero_alpha() -> Result<()> {
    let pixels = PixelBuffer::new(
        vec![220, 60, 2, 0],
        1,
        1,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        None,
    );
    let bytes = webp::encode(
        &pixels,
        Webp {
            lossless: true,
            quality: None,
        },
    )?;
    assert_eq!(decode_raster_rgba8("webp", &bytes)?.2, [220, 60, 2, 0]);
    Ok(())
}

#[test]
fn tiff_does_not_resample_a_flat_page_at_the_drawing_dpi() -> Result<()> {
    let native = Drawing::new().size(16, 8).render()?;
    let flat = Composite::new(ImageAsset::from_pixels(native.pixels()?)?, [])?;
    let pages = Pages::new(&[&native, &flat])?;
    let mut doc = Decoder::new(Cursor::new(pages.encode(Format::tiff())?)).unwrap();
    assert_eq!(doc.dimensions().unwrap(), (50, 25));
    doc.next_image().unwrap();
    assert_eq!(doc.dimensions().unwrap(), (16, 8));
    Ok(())
}
