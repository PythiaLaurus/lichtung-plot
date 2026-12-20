//! Native AVIF and JPEG 2000 publication from the final straight sRGB samples.
use crate::animation::FrameDuration;
use std::sync::Arc;

use super::{operation, Error, PixelBuffer, Result};
use crate::{
    output::{format::Encoding, Format, PixelFormat, PngSizing},
    Output,
};

#[allow(unsafe_code)]
mod ffi;
pub(in crate::output) mod jp2;

#[cfg(test)]
mod tests;

pub(in crate::output) fn jp2(output: &Output, format: &Format) -> Result<Arc<[u8]>> {
    let Encoding::Jp2(settings) = format.encoding else {
        unreachable!("JP2 dispatch")
    };
    let mut sampling = format.pixel_options(PngSizing::Source);
    if !settings.alpha {
        sampling = sampling.pixel_format(PixelFormat::Rgb8);
    }
    let pixels = output.scene().pixels(&sampling, None)?;
    let icc = format
        .image_metadata
        .as_ref()
        .and_then(|m| m.icc.as_deref())
        .unwrap_or_default();
    ffi::jp2(&pixels, settings, icc)
}

pub(in crate::output) fn collection(pages: &[Output], format: &Format) -> Result<Arc<[u8]>> {
    let options = format.pixel_options(PngSizing::Source);
    let pixels = pages
        .iter()
        .enumerate()
        .map(|(i, page)| {
            operation::checkpoint()?;
            page.scene()
                .pixels(&options, None)
                .map_err(|e| e.with_prefix(&format!("AVIF page {}", i + 1)))
        })
        .collect::<Result<Vec<_>>>()?;
    avif(&pixels, format, Mode::Collection)
}

#[derive(Clone, Copy)]
pub(in crate::output) enum Mode<'a> {
    Still,
    Collection,
    Timed {
        durations: &'a [FrameDuration],
        loop_count: u32,
    },
}

pub(in crate::output) fn avif(
    pixels: &[PixelBuffer],
    format: &Format,
    mode: Mode<'_>,
) -> Result<Arc<[u8]>> {
    let Encoding::Avif(mut settings) = format.encoding else {
        unreachable!("AVIF dispatch")
    };
    let timing = match mode {
        Mode::Collection => {
            settings.primary = Some(settings.primary(pixels.len())?);
            None
        }
        Mode::Still if pixels.len() == 1 && settings.primary.is_none() => None,
        Mode::Timed {
            durations,
            loop_count,
        } if settings.primary.is_none() && pixels.len() == durations.len() => {
            format.validate_single()?;
            Some(Timing::new(durations, loop_count)?)
        }
        _ => return Err(Error::Data("invalid AVIF mode or frame count".into())),
    };
    ffi::avif(
        pixels,
        settings,
        format.image_metadata.as_deref(),
        &format.exif_bytes()?,
        timing.as_ref(),
    )
}

pub(in crate::output) struct Timing {
    timescale: u64,
    ticks: Vec<u32>,
    repetitions: i32,
}

impl Timing {
    // Prefer milliseconds, but reduce to the smallest exact time base if a
    // duration needs finer precision or would overflow a 32-bit sample_delta.
    pub(in crate::output) fn new(durations: &[FrameDuration], loop_count: u32) -> Result<Self> {
        if durations.is_empty() || u32::try_from(durations.len()).is_err() {
            return Err(Error::Data("invalid AVIF sequence length".into()));
        }
        let repetitions = if loop_count == 0 {
            -1
        } else {
            i32::try_from(loop_count - 1)
                .map_err(|_| Error::Data("AVIF loop_count exceeds repetitionCount".into()))?
        };
        let mut scale = 1;
        let mut total_ms = Some(0_u128);
        for (index, &duration) in durations.iter().enumerate() {
            operation::check()?;
            if duration.is_zero() {
                return Err(Error::Data(
                    format!("AVIF frame {} needs positive duration", index + 1).into(),
                ));
            }
            scale = duration.common_scale(scale).ok_or_else(|| {
                Error::Data(format!("AVIF frame {index} exceeds 32-bit track timescale").into())
            })?;
            total_ms = total_ms.and_then(|total| {
                let ms = u32::try_from(duration.ticks(1000)?).ok()?;
                Some(total + u128::from(ms))
            });
        }
        let limit = u128::from(u64::MAX - 1) / u128::from(loop_count.max(1));
        if total_ms.is_some_and(|total| total <= limit) {
            scale = 1000;
        }
        let ticks = durations
            .iter()
            .enumerate()
            .map(|(index, d)| {
                u32::try_from(d.ticks(scale).expect("common timescale")).map_err(|_| {
                    Error::Data(
                        format!(
                            "AVIF frame {} exceeds 32-bit sample_delta at exact precision",
                            index + 1
                        )
                        .into(),
                    )
                })
            })
            .collect::<Result<Vec<_>>>()?;
        if ticks.iter().copied().map(u128::from).sum::<u128>() > limit {
            return Err(Error::Data(
                "AVIF repeated duration exceeds movie duration field".into(),
            ));
        }
        Ok(Self {
            timescale: u64::from(scale),
            ticks,
            repetitions,
        })
    }
}
