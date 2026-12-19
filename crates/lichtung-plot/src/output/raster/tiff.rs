use super::{density, operation, Error, PixelBuffer, Result};
use crate::{
    output::{Format, PngSizing, TiffCompression},
    Output,
};
use ::tiff::{
    encoder::{colortype::RGB8, Compression, DeflateLevel, Rational, TiffEncoder},
    tags::{ExtraSamples, ResolutionUnit, Tag},
    TiffError,
};
use std::io::Cursor;

fn error(e: &TiffError) -> Error {
    Error::Render(format!("TIFF: {e}").into())
}

pub(crate) fn encode<'a>(
    pages: impl IntoIterator<Item = (&'a Output, PngSizing)>,
    format: &Format,
    mode: TiffCompression,
) -> Result<Vec<u8>> {
    let compression = match mode {
        TiffCompression::None => Compression::Uncompressed,
        TiffCompression::Deflate => Compression::Deflate(DeflateLevel::Balanced),
        TiffCompression::Lzw => Compression::Lzw,
    };
    let mut bytes = Cursor::new(Vec::new());
    let mut doc = TiffEncoder::new(&mut bytes)
        .map_err(|e| error(&e))?
        .with_compression(compression);
    for (index, (page, default)) in pages.into_iter().enumerate() {
        operation::checkpoint()?;
        page.scene()
            .pixels(&format.pixel_options(default), None)
            .and_then(|pixels| write_page(&mut doc, &pixels))
            .map_err(|e| e.with_prefix(&format!("TIFF page {}", index + 1)))?;
    }
    Ok(bytes.into_inner())
}

fn write_page(doc: &mut TiffEncoder<&mut Cursor<Vec<u8>>>, pixels: &PixelBuffer) -> Result<()> {
    let mut page = doc
        .new_image::<RGB8>(pixels.width(), pixels.height())
        .map_err(|e| error(&e))?;
    page.extra_samples(&[ExtraSamples::UnassociatedAlpha])
        .map_err(|e| error(&e))?;
    if let Some(dpi) = pixels.dpi() {
        let (n, d) = density::rational(dpi)?;
        let ifd = page.encoder();
        ifd.write_tag(Tag::ResolutionUnit, ResolutionUnit::Inch)
            .map_err(|e| error(&e))?;
        for tag in [Tag::XResolution, Tag::YResolution] {
            ifd.write_tag(tag, Rational { n, d })
                .map_err(|e| error(&e))?;
        }
    }
    page.write_data(pixels.as_bytes()).map_err(|e| error(&e))
}
