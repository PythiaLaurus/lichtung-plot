use super::{buffer, density, Error, PixelBuffer, Result};
use crate::output::format::Webp;
use ::webp::{Encoder, WebPConfig};

pub(crate) fn dimensions(w: u32, h: u32) -> Result<()> {
    if w.max(h) > 16383 || w.min(h) == 0 {
        return Err(Error::Data("WebP dimensions must be in 1..=16383".into()));
    }
    Ok(())
}

pub(crate) fn encode(pixels: &PixelBuffer, options: Webp) -> Result<Vec<u8>> {
    let (w, h) = (pixels.width(), pixels.height());
    let mut config =
        WebPConfig::new().map_err(|()| Error::Render("WebP configuration unavailable".into()))?;
    config.lossless = i32::from(options.lossless);
    config.exact = config.lossless;
    if !options.lossless {
        config.quality = f32::from(options.quality.unwrap_or(80));
    }
    let encoded = Encoder::from_rgba(pixels.as_bytes(), w, h)
        .encode_advanced(&config)
        .map_err(|e| Error::Render(format!("WebP: {e:?}").into()))?;
    let Some(dpi) = pixels.dpi() else {
        return Ok(encoded.to_vec());
    };
    with_density(&encoded, pixels, &density::exif(dpi)?)
}

// Static libwebp emits a simple VP8/VP8L or an extended VP8X + ALPH + VP8.
// Preserve every coded chunk and advertise Exif in exactly one VP8X header.
fn with_density(encoded: &[u8], pixels: &PixelBuffer, exif: &[u8]) -> Result<Vec<u8>> {
    let mut bytes = buffer(encoded.len() + 26 + exif.len())?;
    bytes.extend(b"RIFF\0\0\0\0WEBP");
    if &encoded[12..16] == b"VP8X" {
        bytes.extend(&encoded[12..]);
        bytes[20] |= 0x08;
    } else {
        bytes.extend(b"VP8X\x0a\0\0\0");
        let alpha = pixels.as_bytes().chunks_exact(4).any(|p| p[3] != 255);
        bytes.extend([if alpha { 0x18 } else { 0x08 }, 0, 0, 0]);
        for size in [pixels.width(), pixels.height()] {
            bytes.extend(&(size - 1).to_le_bytes()[..3]);
        }
        bytes.extend(&encoded[12..]);
    }
    bytes.extend(b"EXIF");
    bytes.extend(
        u32::try_from(exif.len())
            .map_err(|_| Error::Render("WebP EXIF size overflow".into()))?
            .to_le_bytes(),
    );
    bytes.extend(exif);
    if !exif.len().is_multiple_of(2) {
        bytes.push(0);
    }
    let size = u32::try_from(bytes.len() - 8)
        .map_err(|_| Error::Render("WebP RIFF size overflow".into()))?;
    bytes[4..8].copy_from_slice(&size.to_le_bytes());
    Ok(bytes)
}
