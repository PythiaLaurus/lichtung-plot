use super::{density, Error, PixelBuffer, Result};
use jpeg_encoder::{ColorType, Encoder, EncodingError, PixelDensity};

fn error(e: &EncodingError) -> Error {
    Error::Render(format!("JPEG: {e}").into())
}

pub(crate) fn dimensions(width: u32, height: u32) -> Result<(u16, u16)> {
    let dimension =
        |v| u16::try_from(v).map_err(|_| Error::Data("JPEG dimensions must fit in 16 bits".into()));
    Ok((dimension(width)?, dimension(height)?))
}

pub(crate) fn encode(pixels: &PixelBuffer, quality: u8) -> Result<Vec<u8>> {
    let (w, h) = dimensions(pixels.width(), pixels.height())?;
    let mut bytes = Vec::new();
    let mut encoder = Encoder::new(&mut bytes, quality);
    if let Some(dpi) = pixels.dpi() {
        let (n, d) = density::rational(dpi)?;
        if let (Ok(value), 1) = (u16::try_from(n), d) {
            encoder.set_density(PixelDensity::dpi(value));
        } else {
            encoder
                .add_exif_metadata(&density::exif(dpi)?)
                .map_err(|e| error(&e))?;
        }
    }
    encoder
        .encode(pixels.as_bytes(), w, h, ColorType::Rgb)
        .map_err(|e| error(&e))?;
    Ok(bytes)
}
