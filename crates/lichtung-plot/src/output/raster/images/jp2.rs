//! JP2 Part 1 resolution: samples per metre = numerator / denominator × 10^exponent.
use crate::{numeric::binary, Error, Result};
use num_bigint::BigUint;
use std::sync::Arc;

// Last continued-fraction convergent whose terms fit the two 16-bit fields.
// Any matching fraction must be a convergent: its absolute error is bounded
// by 65535 * 2^-53, below 1/(2*q^2) even at the largest denominator q.
// Two distinct fractions this small differ by at least 1/65535^2.
fn bounded_fraction(mut a: BigUint, mut b: BigUint) -> (u16, u16) {
    let mut previous = (0_u16, 1_u16);
    let mut current = (1_u16, 0_u16);
    while b != BigUint::ZERO {
        let Ok(k) = u16::try_from(&a / &b) else {
            break;
        };
        let Some(next_n) = k
            .checked_mul(current.0)
            .and_then(|v| v.checked_add(previous.0))
        else {
            break;
        };
        let Some(next_d) = k
            .checked_mul(current.1)
            .and_then(|v| v.checked_add(previous.1))
        else {
            break;
        };
        (previous, current) = (current, (next_n, next_d));
        let remainder = a % &b;
        (a, b) = (b, remainder);
    }
    current
}

pub(in crate::output) fn resolution(dpi: f64) -> Result<[u8; 10]> {
    let invalid =
        || Error::Data(format!("DPI {dpi} cannot be represented in JP2 resolution fields").into());
    if !dpi.is_finite() || dpi <= 0. {
        return Err(invalid());
    }
    let units = binary::units(dpi)?.into_parts().1;
    // An inch is exactly 127/5000 m. Prefer nonnegative exponents for
    // interoperability with readers that treat the exponent as unsigned.
    for exponent in (0..=i8::MAX).chain((i8::MIN..0).rev()) {
        let power = BigUint::from(10_u8).pow(u32::from(exponent.unsigned_abs()));
        let (top, bottom) = if exponent >= 0 {
            (power * 127_u32, BigUint::from(5000_u32))
        } else {
            (BigUint::from(127_u32), power * 5000_u32)
        };
        let (n, d) = bounded_fraction(&units * &bottom, &top << 1074_usize);
        if n == 0 || d == 0 {
            continue;
        }
        // Convert back with a single nearest-even rounding. Never substitute
        // a nearby density for a value that cannot survive a round trip.
        if binary::signed_ratio((top * n).into(), bottom * d)?.to_bits() == dpi.to_bits() {
            let [nh, nl] = n.to_be_bytes();
            let [dh, dl] = d.to_be_bytes();
            let [exp] = exponent.to_be_bytes();
            return Ok([nh, nl, dh, dl, nh, nl, dh, dl, exp, exp]);
        }
    }
    Err(invalid())
}

// OpenJPEG emits ordinary length-prefixed boxes up to and including jp2h.
// Walk siblings so a profile or codestream can never be mistaken for a box.
pub(super) fn with_resolution(bytes: &[u8], resolution: [u8; 10]) -> Result<Arc<[u8]>> {
    let invalid = || Error::Render("unexpected OpenJPEG JP2 header layout".into());
    let mut offset = 0;
    loop {
        let header = bytes[offset..].first_chunk::<8>().ok_or_else(invalid)?;
        let len = u32::from_be_bytes(header[..4].try_into().unwrap());
        if len < 8 || len as usize > bytes.len() - offset {
            return Err(invalid());
        }
        let end = offset + len as usize;
        if &header[4..] == b"jp2h" {
            // The requested DPI sets both the grid sampled by the renderer
            // and the intended physical display size.
            const EXTRA: u32 = 8 + 2 * 18;
            let length = len.checked_add(EXTRA).ok_or_else(invalid)?;
            let mut out = super::super::buffer(
                bytes
                    .len()
                    .checked_add(EXTRA as usize)
                    .ok_or_else(invalid)?,
            )?;
            out.extend(&bytes[..offset]);
            out.extend(length.to_be_bytes());
            out.extend(&bytes[offset + 4..end]);
            out.extend(EXTRA.to_be_bytes());
            out.extend(b"res ");
            for kind in [b"resc", b"resd"] {
                out.extend(18_u32.to_be_bytes());
                out.extend(kind);
                out.extend(resolution);
            }
            out.extend(&bytes[end..]);
            return Ok(out.into());
        }
        offset = end;
    }
}
