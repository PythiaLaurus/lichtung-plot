//! Silent video from prepared, straight-alpha sRGB samples.
use super::{PixelBuffer, PixelFormat, RowOrder};
use crate::animation::FrameDuration;
use crate::{operation, Error, Result};

mod color;
mod ffv1;
mod h264;
mod matroska;
mod options;
mod prores;
mod recipe;
mod timing;
mod vp9;

pub use options::{MkvOptions, MovOptions, MovProfile, Mp4Options, VideoOptions, WebmOptions};
use timing::Sample;
pub use timing::{FrameRate, VideoTiming};

fn codec(error: impl std::fmt::Display) -> Error {
    Error::Render(format!("video encoding failed: {error}").into())
}

pub(crate) fn encode(
    frames: &[(&PixelBuffer, FrameDuration)],
    options: &VideoOptions,
) -> Result<Vec<u8>> {
    operation::checkpoint()?;
    let alpha = options.supports_alpha()?;
    let timing = options.timing(frames.iter().map(|&(_, dt)| dt))?;
    let first = frames[0].0;
    let (w, h) = (first.width(), first.height());
    let name = options.name();
    if w == 0 || h == 0 || w.max(h) > u32::from(u16::MAX) {
        return Err(Error::Data(
            format!("unsupported {name} dimensions {w}x{h}").into(),
        ));
    }
    if matches!(options, VideoOptions::Mp4(_)) {
        if !w.is_multiple_of(2) || !h.is_multiple_of(2) {
            return Err(Error::Data(
                format!("MP4 H.264 requires even dimensions, got {w}x{h}").into(),
            ));
        }
        if w.min(h) < 16 || w.min(h) > 2160 || w.max(h) > 3840 {
            return Err(Error::Data(
                format!("unsupported OpenH264 dimensions {w}x{h}").into(),
            ));
        }
    }
    for (i, &(pixels, _)) in frames.iter().enumerate() {
        operation::checkpoint()?;
        if pixels.width() != w
            || pixels.height() != h
            || pixels.pixel_format() != PixelFormat::Rgba8
            || pixels.row_order() != RowOrder::TopDown
            || pixels.as_bytes().len() as u64 != u64::from(w) * u64::from(h) * 4
        {
            return Err(Error::Data(
                format!("{name} frame {i} must be top-down straight RGBA8 at {w}x{h}").into(),
            ));
        }
        if !alpha && pixels.as_bytes().chunks_exact(4).any(|px| px[3] != 255) {
            return Err(Error::Data(format!("{name} frame {i} has residual alpha; supply an opaque matte or select an alpha-capable mode").into()));
        }
    }
    let samples = timing.samples(frames, options.fps());
    match options {
        VideoOptions::Mp4(_) => h264::encode(samples, w, h, timing.timescale),
        VideoOptions::Mov(o) => prores::encode(samples, w, h, timing.timescale, o),
        VideoOptions::Webm(o) => vp9::encode(samples, w, h, o),
        VideoOptions::Mkv(o) => ffv1::encode(samples, w, h, o.fps),
    }
}

#[cfg(test)]
mod tests;
