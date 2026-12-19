//! Independent, full-canvas animation frames.
use super::{operation, Error, PixelBuffer, Result};
use crate::output::{
    format::{Gif, Webp},
    PixelFormat, PngCompression, RowOrder,
};
use std::time::Duration;
mod mux;
#[cfg(test)]
mod tests;

fn canvas<'a>(pixels: &'a [PixelBuffer], durations: &[Duration]) -> Result<&'a PixelBuffer> {
    operation::checkpoint()?;
    let Some(first) = pixels.first().filter(|_| pixels.len() == durations.len()) else {
        return Err(Error::Data(
            "animation requires frames with one duration each".into(),
        ));
    };
    for (i, p) in pixels.iter().enumerate() {
        if p.width().min(p.height()) == 0
            || p.width() != first.width()
            || p.height() != first.height()
            || p.dpi() != first.dpi()
            || p.pixel_format() != PixelFormat::Rgba8
            || p.row_order() != RowOrder::TopDown
            || (p.width() as usize)
                .checked_mul(p.height() as usize)
                .and_then(|n| n.checked_mul(4))
                != Some(p.as_bytes().len())
        {
            return Err(Error::Data(
                format!(
                    "frame {i}: animation requires one common top-down RGBA8 canvas and density"
                )
                .into(),
            ));
        }
    }
    Ok(first)
}

fn fraction(index: usize, duration: Duration) -> Result<(u16, u16)> {
    let n = duration.as_nanos();
    let d = Duration::from_secs(1).as_nanos();
    let (mut a, mut b) = (n, d);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    match (u16::try_from(n / a), u16::try_from(d / a)) {
        (Ok(num), Ok(den)) if num != 0 => Ok((num, den)),
        _ => Err(Error::Data(
            format!(
            "APNG frame {index}: duration {duration:?} requires a positive 16-bit fraction in seconds"
        )
            .into(),
        )),
    }
}

pub(in crate::output) fn apng(
    pixels: &[PixelBuffer],
    durations: &[Duration],
    loop_count: u32,
    options: Option<PngCompression>,
) -> Result<Vec<u8>> {
    let first = canvas(pixels, durations)?;
    let count = u32::try_from(pixels.len())
        .map_err(|_| Error::Data("APNG frame count exceeds 32 bits".into()))?;
    let error = |e| Error::Render(format!("APNG encoding: {e}").into());
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, first.width(), first.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(match options.unwrap_or_default() {
        PngCompression::None => png::Compression::NoCompression,
        PngCompression::Fast => png::Compression::Fast,
        PngCompression::Balanced => png::Compression::Balanced,
        PngCompression::High => png::Compression::High,
    });
    if let Some(dpi) = first.dpi() {
        let ppm = crate::layout::dpi_to_pixels_per_meter(dpi)?;
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: ppm,
            yppu: ppm,
            unit: png::Unit::Meter,
        }));
    }
    encoder.set_animated(count, loop_count).map_err(error)?;
    encoder.set_blend_op(png::BlendOp::Source).map_err(error)?;
    let mut writer = encoder.write_header().map_err(error)?;
    for (i, (p, &duration)) in pixels.iter().zip(durations).enumerate() {
        operation::checkpoint()?;
        let (n, d) = fraction(i, duration)?;
        writer.set_frame_delay(n, d).map_err(error)?;
        writer.write_image_data(p.as_bytes()).map_err(error)?;
    }
    writer.finish().map_err(error)?;
    Ok(bytes)
}

pub(in crate::output) fn gif(
    pixels: &[PixelBuffer],
    durations: &[Duration],
    loop_count: u32,
    options: &Gif,
) -> Result<Vec<u8>> {
    use gif::{DisposalMethod, Encoder, Extension, Repeat};
    let first = canvas(pixels, durations)?;
    let repeat = match loop_count {
        0 => Some(Repeat::Infinite),
        1 => None,
        n => Some(Repeat::Finite(u16::try_from(n - 1).map_err(|_| {
            Error::Data("GIF loop_count must be in 0..=65536".into())
        })?)),
    };
    let error = |e| Error::Render(format!("GIF encoding: {e}").into());
    let mut frame = super::gif::indexed_frame(first, options)?;
    // Readers establish canvas alpha from the first graphic control extension.
    if frame.transparent.is_none() && has_transparency(&pixels[1..], options)? {
        reserve_transparency(&mut frame, first, options)?;
    }
    let mut encoder = Encoder::new(Vec::new(), frame.width, frame.height, &[]).map_err(error)?;
    if let Some(repeat) = repeat {
        encoder.set_repeat(repeat).map_err(error)?;
    }
    if let Some(comment) = &options.comment {
        encoder
            .write_raw_extension(Extension::Comment.into(), &[comment.as_bytes()])
            .map_err(error)?;
    }
    for (i, (p, &duration)) in pixels.iter().zip(durations).enumerate() {
        operation::checkpoint()?;
        if i != 0 {
            frame = super::gif::indexed_frame(p, options)?;
        }
        frame.delay = u16::try_from(duration.as_nanos() / 10_000_000)
            .ok()
            .filter(|&v| v != 0 && duration.as_nanos().is_multiple_of(10_000_000))
            .ok_or_else(|| {
                Error::Data(
                    format!(
                        "GIF frame {i}: duration {duration:?} must be 1..=65535 whole centiseconds"
                    )
                    .into(),
                )
            })?;
        // Restore the transparent canvas even across an opaque intermediate
        // image which can use all 256 local palette entries.
        frame.dispose = if frame.transparent.is_some() || i == 0 {
            DisposalMethod::Background
        } else {
            DisposalMethod::Previous
        };
        encoder.write_frame(&frame).map_err(error)?;
    }
    encoder.into_inner().map_err(error)
}

fn has_transparency(pixels: &[PixelBuffer], options: &Gif) -> Result<bool> {
    for p in pixels {
        operation::checkpoint()?;
        if p.as_bytes().chunks_exact(4).any(|s| {
            options
                .threshold
                .map_or(s[3] == 0, |k| f64::from(s[3]) / 255. < k)
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

// A full first palette must leave room for the transparent canvas. Reuse the
// normal supplied-palette mapper (including dithering) after retraining Auto.
fn reserve_transparency(
    frame: &mut gif::Frame<'static>,
    first: &PixelBuffer,
    options: &Gif,
) -> Result<()> {
    use crate::{output::GifPalette, style::OpaqueColor};

    let mut used = [false; 256];
    for &index in frame.buffer.iter() {
        used[usize::from(index)] = true;
    }
    let index = if let Some(index) = (0..=u8::MAX).find(|&n| !used[usize::from(n)]) {
        index
    } else if options.palette == GifPalette::Auto {
        operation::checkpoint()?;
        let mut opaque = first.as_bytes().to_vec();
        for sample in opaque.chunks_exact_mut(4) {
            sample[3] = 255;
        }
        let colors = color_quant::NeuQuant::new(10, 255, &opaque)
            .color_map_rgb()
            .chunks_exact(3)
            .map(|s| OpaqueColor::rgb(s[0], s[1], s[2]))
            .collect();
        let mapped = Gif {
            palette: GifPalette::Supplied(colors),
            ..options.clone()
        };
        *frame = super::gif::indexed_frame(first, &mapped)?;
        255
    } else {
        return Err(Error::Data(
            "GIF frame 0 needs a free index for later transparency; use Auto or APNG".into(),
        ));
    };
    let palette = frame.palette.as_mut().expect("local GIF palette");
    if usize::from(index) * 3 == palette.len() {
        palette.extend([0; 3]);
    }
    frame.transparent = Some(index);
    Ok(())
}

pub(in crate::output) fn webp(
    pixels: &[PixelBuffer],
    durations: &[Duration],
    loop_count: u32,
    options: Webp,
) -> Result<Vec<u8>> {
    let first = canvas(pixels, durations)?;
    super::webp::dimensions(first.width(), first.height())?;
    let count = u16::try_from(loop_count)
        .map_err(|_| Error::Data("WebP loop_count must be in 0..=65535".into()))?;
    let mut mux = mux::Animation::new(first, count);
    for (i, (p, &duration)) in pixels.iter().zip(durations).enumerate() {
        operation::checkpoint()?;
        let ms = u32::try_from(duration.as_millis())
            .ok()
            .filter(|v| {
                (1..=0xff_ffff).contains(v) && duration.subsec_nanos().is_multiple_of(1_000_000)
            })
            .ok_or_else(|| {
                Error::Data(
                    format!(
                "WebP frame {i}: duration {duration:?} must be 1..=16777215 whole milliseconds"
            )
                    .into(),
                )
            })?;
        mux.push(&super::webp::encode(p, options)?, ms)?;
    }
    mux.finish()
}
