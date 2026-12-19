//! Netpbm P3/P6 from already composited, top-down sRGB8.
use super::{buffer, operation, Error, PixelBuffer, Result};
use crate::output::format::{Ppm, PpmEncoding, PpmTransfer};

fn srgb_to_linear(u: f64) -> f64 {
    if u <= 0.04045 {
        u / 12.92
    } else {
        ((u + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_bt709(l: f64) -> f64 {
    if l < 0.018 {
        4.5 * l
    } else {
        1.099 * l.powf(0.45) - 0.099
    }
}

pub(in crate::output) fn encode(pixels: &PixelBuffer, ppm: Ppm) -> Result<Vec<u8>> {
    let maxval = ppm.maxval;
    let mut samples = [0u16; 256];
    for (ch, sample) in (0..=u8::MAX).zip(&mut samples) {
        let norm = f64::from(ch) / 255.;
        let transferred = match ppm.transfer {
            PpmTransfer::Srgb => norm,
            PpmTransfer::Bt709 => linear_to_bt709(srgb_to_linear(norm)),
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the rounded sample is in 0..=maxval, which fits u16"
        )]
        let quantized = (transferred * f64::from(maxval)).round_ties_even() as u16;
        *sample = quantized;
    }
    let (magic, bound) = match ppm.encoding {
        PpmEncoding::P3 => ("P3", maxval.ilog10() as usize + 2),
        PpmEncoding::P6 => ("P6", if maxval > 255 { 2 } else { 1 }),
    };
    let header = format!(
        "{magic}\n{} {}\n{maxval}\n",
        pixels.width(),
        pixels.height()
    );
    let capacity = pixels
        .as_bytes()
        .len()
        .checked_mul(bound)
        .and_then(|n| n.checked_add(header.len()))
        .ok_or_else(|| Error::Render("PPM size overflow".into()))?;
    let mut out = buffer(capacity)?;
    out.extend_from_slice(header.as_bytes());
    let tokens = (ppm.encoding == PpmEncoding::P3).then(|| samples.map(|n| n.to_string()));
    let mut line_len = 0;
    for row in pixels.as_bytes().chunks_exact(pixels.stride()) {
        operation::checkpoint()?;
        for &ch in row {
            if let Some(tokens) = &tokens {
                let token = &tokens[ch as usize];
                if line_len + 1 + token.len() > 70 {
                    out.push(b'\n');
                    line_len = 0;
                } else if line_len > 0 {
                    out.push(b' ');
                    line_len += 1;
                }
                out.extend_from_slice(token.as_bytes());
                line_len += token.len();
            } else {
                let sample = samples[ch as usize];
                if maxval <= 255 {
                    out.push(sample.to_be_bytes()[1]);
                } else {
                    out.extend_from_slice(&sample.to_be_bytes());
                }
            }
        }
    }
    if tokens.is_some() {
        out.push(b'\n');
    }
    Ok(out)
}
