//! Physical resolution shared by TIFF and the minimal Exif IFD for JPEG/WebP.
use crate::{Error, Result};

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "positive finite DPI and capped denominator bound both rounded integers to u32"
)]
pub(crate) fn rational(dpi: f64) -> Result<(u32, u32)> {
    if !(1. / f64::from(u32::MAX)..=f64::from(u32::MAX)).contains(&dpi) {
        return Err(Error::Data(
            "DPI cannot be represented as an unsigned TIFF rational".into(),
        ));
    }
    // Prefer a short exact decimal fraction for conventional print densities.
    let max = (f64::from(u32::MAX) / dpi).floor().min(f64::from(u32::MAX)) as u32;
    let mut d = 1u32;
    loop {
        let n = (dpi * f64::from(d)).round() as u32;
        if (f64::from(n) / f64::from(d)).to_bits() == dpi.to_bits() || d == max {
            return Ok((n, d));
        }
        d = d.saturating_mul(10).min(max);
    }
}

pub(in crate::output) fn exif(dpi: f64) -> Result<Vec<u8>> {
    let (n, d) = rational(dpi)?;
    // Little endian TIFF, one IFD at 8, three entries, no thumbnail.
    let mut bytes = b"II\x2a\0\x08\0\0\0\x03\0".to_vec();
    for (tag, ty, value) in [(282u16, 5u16, 50u32), (283, 5, 58), (296, 3, 2)] {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(ty.to_le_bytes());
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(0u32.to_le_bytes());
    for _ in 0..2 {
        bytes.extend(n.to_le_bytes());
        bytes.extend(d.to_le_bytes());
    }
    Ok(bytes)
}
