//! The transfer and range here must agree with both the bitstream and track.
use super::PixelBuffer;
use oxideav_core::VideoPlane;

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "limited-range 8-bit samples"
)]
fn byte(value: f64) -> u8 {
    value.round() as u8
}

/// BT.601 limited range, retaining the source sRGB transfer. An incomplete
/// chroma cell repeats the last row or column without changing display size.
pub(super) fn yuv420(pixels: &PixelBuffer) -> [Vec<u8>; 3] {
    let (width, height) = (pixels.width() as usize, pixels.height() as usize);
    let bytes = pixels.as_bytes();
    let rgb = |i: usize| [bytes[i * 4], bytes[i * 4 + 1], bytes[i * 4 + 2]].map(f64::from);
    let y = (0..width * height)
        .map(|i| {
            let [red, green, blue] = rgb(i);
            byte(16. + (0.299 * red + 0.587 * green + 0.114 * blue) * (219. / 255.))
        })
        .collect();
    let count = width.div_ceil(2) * height.div_ceil(2);
    let mut u = Vec::with_capacity(count);
    let mut v = Vec::with_capacity(count);
    for row in (0..height).step_by(2) {
        for col in (0..width).step_by(2) {
            let mut sum = [0.; 3];
            for y in [row, (row + 1).min(height - 1)] {
                for x in [col, (col + 1).min(width - 1)] {
                    for (total, ch) in sum.iter_mut().zip(rgb(y * width + x)) {
                        *total += ch;
                    }
                }
            }
            let [red, green, blue] = sum.map(|s| s / 4.);
            u.push(byte(
                128. + (-0.168_736 * red - 0.331_264 * green + 0.5 * blue) * (224. / 255.),
            ));
            v.push(byte(
                128. + (0.5 * red - 0.418_688 * green - 0.081_312 * blue) * (224. / 255.),
            ));
        }
    }
    [y, u, v]
}

fn bt709(sample: u8) -> f64 {
    let s = f64::from(sample) / 255.;
    let linear = if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    };
    if linear < 0.018 {
        4.5 * linear
    } else {
        1.099 * linear.powf(0.45) - 0.099
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "10-bit samples in little-endian words"
)]
fn word(value: f64) -> [u8; 2] {
    (value.round() as u16).to_le_bytes()
}

/// Apply the BT.709 OETF before computing Y'CbCr. Alpha stays linear.
pub(super) fn prores(pixels: &PixelBuffer, alpha: bool) -> Vec<VideoPlane> {
    let (width, height) = (pixels.width() as usize, pixels.height() as usize);
    let step = if alpha { 1 } else { 2 };
    let cw = width.div_ceil(step);
    let plane = |stride| VideoPlane {
        stride,
        data: Vec::with_capacity(height * stride),
    };
    let mut y = plane(width * 2);
    let mut cb = plane(cw * 2);
    let mut cr = plane(cw * 2);
    let mut a = alpha.then(|| plane(width * 2));
    let table: Vec<_> = (0..=255).map(bt709).collect();
    for row in pixels.as_bytes().chunks_exact(width * 4) {
        for cell in row.chunks(step * 4) {
            let mut sum = [0.; 3];
            for pixel in cell.chunks_exact(4) {
                let [red, green, blue] = [pixel[0], pixel[1], pixel[2]].map(|s| table[s as usize]);
                y.data.extend(word(
                    64. + (0.2126 * red + 0.7152 * green + 0.0722 * blue) * 876.,
                ));
                if let Some(plane) = &mut a {
                    plane.data.extend(word(f64::from(pixel[3]) * 1023. / 255.));
                }
                for (total, ch) in sum.iter_mut().zip([red, green, blue]) {
                    *total += ch;
                }
            }
            let [red, green, blue] = if cell.len() == 8 {
                sum.map(|v| v * 0.5)
            } else {
                sum
            };
            cb.data.extend(word(
                512. + (-0.114_572 * red - 0.385_428 * green + 0.5 * blue) * 896.,
            ));
            cr.data.extend(word(
                512. + (0.5 * red - 0.454_153 * green - 0.045_847 * blue) * 896.,
            ));
        }
    }
    let mut planes = vec![y, cb, cr];
    planes.extend(a);
    planes
}
