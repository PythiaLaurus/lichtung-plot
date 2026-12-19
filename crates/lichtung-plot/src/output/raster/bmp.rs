//! Bottom-up BGR24 or straight BGRA with a BITMAPV5HEADER.
use super::{buffer, operation, Error, PixelBuffer, Result};
use crate::output::format::BmpDepth;

pub(in crate::output) fn density(dpi: f64) -> Result<i32> {
    i32::try_from(crate::layout::dpi_to_pixels_per_meter(dpi)?)
        .map_err(|_| Error::Data("BMP density exceeds signed 32-bit pixels per meter".into()))
}

pub(in crate::output) fn encode(pixels: &PixelBuffer, depth: BmpDepth) -> Result<Vec<u8>> {
    let rows = pixels.as_bytes().chunks_exact(pixels.stride());
    let mut alpha = depth == BmpDepth::Rgba32;
    if !alpha {
        for row in rows.clone() {
            operation::checkpoint()?;
            if row.chunks_exact(4).any(|px| px[3] != 255) {
                if depth == BmpDepth::Rgb24 {
                    return Err(Error::Render("RGB24 BMP requires an opaque matte for residual transparency; use RGBA32 to retain alpha".into()));
                }
                alpha = true;
                break;
            }
        }
    }
    let overflow = || Error::Render("BMP exceeds 32-bit dimensions or file size".into());
    let width = i32::try_from(pixels.width()).map_err(|_| overflow())?;
    let height = i32::try_from(pixels.height()).map_err(|_| overflow())?;
    let ppm = pixels.dpi().map(density).transpose()?.unwrap_or(0);
    let (channels, offset) = if alpha { (4u16, 138u32) } else { (3, 54) };
    let row_bytes = pixels
        .width()
        .checked_mul(u32::from(channels))
        .ok_or_else(overflow)?;
    let stride = row_bytes.checked_add(3).ok_or_else(overflow)? & !3;
    let size = stride.checked_mul(pixels.height()).ok_or_else(overflow)?;
    let file_size = offset.checked_add(size).ok_or_else(overflow)?;
    let mut out = buffer(file_size as usize)?;
    out.resize(offset as usize, 0);
    out[..2].copy_from_slice(b"BM");
    out[2..6].copy_from_slice(&file_size.to_le_bytes());
    out[10..14].copy_from_slice(&offset.to_le_bytes());
    out[14..18].copy_from_slice(&(offset - 14).to_le_bytes());
    out[18..22].copy_from_slice(&width.to_le_bytes());
    out[22..26].copy_from_slice(&height.to_le_bytes());
    out[26..28].copy_from_slice(&1u16.to_le_bytes());
    out[28..30].copy_from_slice(&(channels * 8).to_le_bytes());
    out[34..38].copy_from_slice(&size.to_le_bytes());
    out[38..42].copy_from_slice(&ppm.to_le_bytes());
    out[42..46].copy_from_slice(&ppm.to_le_bytes());
    if alpha {
        out[30..34].copy_from_slice(&3u32.to_le_bytes()); // BI_BITFIELDS
        out[54..58].copy_from_slice(&0x00FF_0000u32.to_le_bytes()); // Red mask
        out[58..62].copy_from_slice(&0x0000_FF00u32.to_le_bytes()); // Green mask
        out[62..66].copy_from_slice(&0x0000_00FFu32.to_le_bytes()); // Blue mask
        out[66..70].copy_from_slice(&0xFF00_0000u32.to_le_bytes()); // Alpha mask

        // LCS_sRGB is a DWORD, so its little-endian wire bytes are "BGRs".
        out[70..74].copy_from_slice(&0x7352_4742u32.to_le_bytes());
        out[122..126].copy_from_slice(&4u32.to_le_bytes()); // LCS_GM_IMAGES
    }
    for row in rows.rev() {
        operation::checkpoint()?;
        for pixel in row.chunks_exact(4) {
            out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]][..channels as usize]);
        }
        out.extend_from_slice(&[0; 3][..(stride - row_bytes) as usize]);
    }
    Ok(out)
}
