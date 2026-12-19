//! SGI Iris: four bottom-up planes and optional per-scanline RLE.
use super::{buffer, operation, Error, PixelBuffer, Result};
use crate::output::SgiCompression;

pub(in crate::output) fn encode(
    pixels: &PixelBuffer,
    compression: SgiCompression,
) -> Result<Vec<u8>> {
    let overflow = || Error::Render("SGI exceeds 16-bit dimensions or 32-bit row offsets".into());
    let xsize = u16::try_from(pixels.width()).map_err(|_| overflow())?;
    let ysize = u16::try_from(pixels.height()).map_err(|_| overflow())?;
    let width = usize::from(xsize);
    let lines = 4 * usize::from(ysize);
    let rle = compression == SgiCompression::Rle;
    let data_start = 512 + if rle { 8 * lines } else { 0 };
    // A literal packet adds one control byte per 127 samples. Any shorter
    // non-final packet is followed by a run saving at least one byte.
    let bound = if rle {
        width + width.div_ceil(127) + 1
    } else {
        width
    };
    let capacity = lines
        .checked_mul(bound)
        .and_then(|n| n.checked_add(data_start))
        .ok_or_else(overflow)?;
    if rle && capacity > u32::MAX as usize {
        return Err(overflow());
    }
    let mut out = buffer(capacity)?;
    out.resize(data_start, 0);
    out[..2].copy_from_slice(&474u16.to_be_bytes());
    out[2] = u8::from(rle);
    out[3] = 1;
    out[4..6].copy_from_slice(&3u16.to_be_bytes());
    out[6..8].copy_from_slice(&xsize.to_be_bytes());
    out[8..10].copy_from_slice(&ysize.to_be_bytes());
    out[10..12].copy_from_slice(&4u16.to_be_bytes());
    out[16..20].copy_from_slice(&255u32.to_be_bytes());

    let mut plane = buffer(if rle { width } else { 0 })?;
    let mut index = 512;
    for channel in 0..4 {
        for row in pixels.as_bytes().chunks_exact(pixels.stride()).rev() {
            operation::checkpoint()?;
            let samples = row.chunks_exact(4).map(|px| px[channel]);
            if !rle {
                out.extend(samples);
                continue;
            }
            plane.clear();
            plane.extend(samples);
            let start = out.len();
            encode_scanline(&plane, &mut out);
            let length = u32::try_from(out.len() - start).map_err(|_| overflow())?;
            let start = u32::try_from(start).map_err(|_| overflow())?;
            let size_index = index + 4 * lines;
            out[index..index + 4].copy_from_slice(&start.to_be_bytes());
            out[size_index..size_index + 4].copy_from_slice(&length.to_be_bytes());
            index += 4;
        }
    }
    Ok(out)
}

fn encode_scanline(row: &[u8], out: &mut Vec<u8>) {
    let n = row.len();
    let mut i = 0;
    while i < n {
        let mut run = 1usize;
        while i + run < n && run < 127 && row[i + run] == row[i] {
            run += 1;
        }
        if run >= 3 {
            out.push(u8::try_from(run).expect("run limited to 127"));
            out.push(row[i]);
            i += run;
        } else {
            let lit_start = i;
            while i < n && (i - lit_start) < 127 {
                let mut next_run = 1usize;
                while i + next_run < n && next_run < 3 && row[i + next_run] == row[i] {
                    next_run += 1;
                }
                if next_run >= 3 {
                    break;
                }
                i += 1;
            }
            let count = i - lit_start;
            out.push(0x80 | u8::try_from(count).expect("literal limited to 127"));
            out.extend_from_slice(&row[lit_start..i]);
        }
    }
    out.push(0);
}
