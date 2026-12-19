//! Indexed GIF frames share the final straight RGBA samples used by pixel reads.
use std::collections::BTreeMap;

use color_quant::NeuQuant;
use gif::{Encoder, Extension, Frame};

use super::{buffer, operation, Error, PixelBuffer, Result};
use crate::output::{format::Gif, GifDither, GifPalette};

pub(in crate::output) fn encode(pixels: &PixelBuffer, options: &Gif) -> Result<Vec<u8>> {
    let mut frame = indexed_frame(pixels, options)?;
    let palette = frame.palette.take().expect("indexed frame has a palette");
    let error = |e| Error::Render(format!("GIF encoding: {e}").into());
    let mut encoder =
        Encoder::new(Vec::new(), frame.width, frame.height, &palette).map_err(error)?;
    if let Some(comment) = &options.comment {
        encoder
            .write_raw_extension(Extension::Comment.into(), &[comment.as_bytes()])
            .map_err(error)?;
    }
    operation::checkpoint()?;
    encoder.write_frame(&frame).map_err(error)?;
    encoder.into_inner().map_err(error)
}

type Rgb = [u8; 3];

pub(in crate::output) fn dimensions(w: u32, h: u32) -> Result<()> {
    dimension(w)?;
    dimension(h)?;
    Ok(())
}

fn dimension(value: u32) -> Result<u16> {
    u16::try_from(value)
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| Error::Data("GIF dimensions must be in 1..=65535".into()))
}

// Timing, disposal, and the logical screen belong to the caller. Each frame
// has its own color table, including a dedicated index for transparent pixels.
pub(in crate::output) fn indexed_frame(
    pixels: &PixelBuffer,
    options: &Gif,
) -> Result<Frame<'static>> {
    let width = dimension(pixels.width())?;
    let height = dimension(pixels.height())?;
    let rgba = pixels.as_bytes().as_chunks::<4>().0;
    let hidden = |alpha: u8| {
        options
            .threshold
            .map_or(alpha == 0, |k| f64::from(alpha) / 255. < k)
    };
    let mut transparent = false;
    let mut opaque = true;
    let mut exact = BTreeMap::new();
    let supplied = matches!(options.palette, GifPalette::Supplied(_));
    for row in rgba.chunks_exact(usize::from(width)) {
        operation::checkpoint()?;
        for &[r, g, b, a] in row {
            opaque &= a == 255;
            if options.threshold.is_none() && !matches!(a, 0 | 255) {
                return Err(Error::Data(
                    "GIF cannot preserve partial alpha; supply a matte or threshold, or use PNG"
                        .into(),
                ));
            }
            if hidden(a) {
                transparent = true;
            } else if !supplied && exact.len() <= 256 {
                exact.insert([r, g, b], 0u8);
            }
        }
    }
    let limit = 256 - usize::from(transparent);
    let mut quantizer = None;
    let mut palette: Vec<Rgb> = match &options.palette {
        GifPalette::Supplied(colors) => {
            if !(1..=limit).contains(&colors.len()) {
                let message =
                    format!("GIF palette requires 1..={limit} visible colors for this image");
                return Err(Error::Data(message.into()));
            }
            colors
                .iter()
                .map(|c| [c.red(), c.green(), c.blue()])
                .collect()
        }
        _ if exact.len() <= limit => {
            for (index, value) in (0u8..=255).zip(exact.values_mut()) {
                *value = index;
            }
            exact.keys().copied().collect()
        }
        GifPalette::Exact => {
            let message = format!("exact GIF palette exceeds {limit} visible colors; use automatic quantization or PNG");
            return Err(Error::Data(message.into()));
        }
        GifPalette::Auto => {
            let network = train(rgba, usize::from(width), opaque, hidden, limit)?;
            let colors = network.color_map_rgb().as_chunks::<3>().0.to_vec();
            quantizer = Some(network);
            colors
        }
    };
    let transparent =
        transparent.then(|| u8::try_from(palette.len()).expect("reserved transparent index"));
    let lookup = |rgb: Rgb| {
        if let Some(network) = &quantizer {
            u8::try_from(network.index_of(&[rgb[0], rgb[1], rgb[2], 255]))
                .expect("NeuQuant table fits GIF")
        } else if supplied {
            nearest(&palette, rgb)
        } else {
            exact[&rgb]
        }
    };
    let dither = options.dither == GifDither::FloydSteinberg && (supplied || quantizer.is_some());
    let indices = map_samples(
        rgba,
        usize::from(width),
        &palette,
        transparent,
        hidden,
        lookup,
        dither,
    )?;
    if transparent.is_some() {
        palette.push([0; 3]);
    }
    Ok(Frame::from_palette_pixels(
        width,
        height,
        indices,
        palette.into_flattened(),
        transparent,
    ))
}

fn map_samples(
    rgba: &[[u8; 4]],
    width: usize,
    palette: &[Rgb],
    transparent: Option<u8>,
    hidden: impl Fn(u8) -> bool,
    lookup: impl Fn(Rgb) -> u8,
    dither: bool,
) -> Result<Vec<u8>> {
    let mut indices = buffer(rgba.len())?;
    let mut diffusion = dither.then(|| Diffusion::new(width));
    for row in rgba.chunks_exact(width) {
        operation::checkpoint()?;
        for (x, &[r, g, b, a]) in row.iter().enumerate() {
            let rgb = [r, g, b];
            indices.push(if hidden(a) {
                transparent.expect("transparent index reserved")
            } else if let Some(errors) = &mut diffusion {
                let adjusted = errors.adjust(x, rgb);
                let index = lookup(adjusted);
                errors.spread(x, adjusted, palette[usize::from(index)]);
                index
            } else {
                lookup(rgb)
            });
        }
        if let Some(errors) = &mut diffusion {
            errors.advance();
        }
    }
    Ok(indices)
}

fn train(
    rgba: &[[u8; 4]],
    width: usize,
    opaque: bool,
    hidden: impl Fn(u8) -> bool,
    limit: usize,
) -> Result<NeuQuant> {
    // Transparent RGB never trains the network. Thresholded visible
    // samples are fully opaque, including at the threshold itself.
    let mut visible;
    let samples = if opaque {
        rgba.as_flattened()
    } else {
        visible = buffer(rgba.as_flattened().len())?;
        for row in rgba.chunks_exact(width) {
            operation::checkpoint()?;
            for &[r, g, b, a] in row {
                if !hidden(a) {
                    visible.extend_from_slice(&[r, g, b, 255]);
                }
            }
        }
        &visible
    };
    operation::checkpoint()?;
    Ok(NeuQuant::new(10, limit, samples))
}

fn nearest(palette: &[Rgb], rgb: Rgb) -> u8 {
    (0u8..=255)
        .zip(palette)
        .min_by_key(|(_, color)| {
            color
                .iter()
                .zip(rgb)
                .map(|(&a, b)| i32::from(a.abs_diff(b)).pow(2))
                .sum::<i32>()
        })
        .expect("validated nonempty palette")
        .0
}

// Floyd–Steinberg errors in sixteenths, with a discarded column at either
// edge. A transparent sample consumes its slot without forwarding error.
struct Diffusion {
    current: Vec<[i32; 3]>,
    next: Vec<[i32; 3]>,
}

impl Diffusion {
    fn new(width: usize) -> Self {
        Self {
            current: vec![[0; 3]; width + 2],
            next: vec![[0; 3]; width + 2],
        }
    }

    fn adjust(&self, x: usize, rgb: Rgb) -> Rgb {
        std::array::from_fn(|c| {
            u8::try_from((i32::from(rgb[c]) + self.current[x + 1][c] / 16).clamp(0, 255))
                .expect("clamped sample")
        })
    }

    fn spread(&mut self, x: usize, adjusted: Rgb, mapped: Rgb) {
        for c in 0..3 {
            let error = i32::from(adjusted[c]) - i32::from(mapped[c]);
            self.current[x + 2][c] += 7 * error;
            self.next[x][c] += 3 * error;
            self.next[x + 1][c] += 5 * error;
            self.next[x + 2][c] += error;
        }
    }

    fn advance(&mut self) {
        std::mem::swap(&mut self.current, &mut self.next);
        self.next.fill([0; 3]);
    }
}

#[cfg(test)]
mod tests;
