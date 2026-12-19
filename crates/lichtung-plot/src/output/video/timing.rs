use super::{PixelBuffer, VideoOptions};
use crate::{Error, Result};
use std::time::Duration;

const SECOND: u32 = 1_000_000_000;

/// The actual file timeline. The last frame ends at
/// `duration_ticks / timescale` seconds, including any fps quantization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoTiming {
    /// Exact sum of input frame durations.
    pub source_duration: Duration,
    /// Number of displayed frames after any resampling.
    pub sample_count: u32,
    /// Media ticks per second.
    pub timescale: u32,
    /// End of the final displayed frame in media ticks.
    pub duration_ticks: u32,
}

impl VideoOptions {
    pub(super) const fn max_fps(&self) -> u32 {
        match self {
            Self::Webm(_) | Self::Mkv(_) => 1000,
            Self::Mp4(_) | Self::Mov(_) => SECOND,
        }
    }

    pub(in crate::output) fn validate_fps(&self) -> Result<()> {
        let limit = self.max_fps();
        if self.fps().is_some_and(|fps| fps == 0 || fps > limit) {
            return Err(Error::Data(
                format!("{} fps must be in 1..={limit}", self.name()).into(),
            ));
        }
        Ok(())
    }

    /// Check the input durations and report the timeline used for encoding.
    ///
    /// Without fps, MOV and MP4 choose the coarsest exact integer timescale.
    /// WebM and MKV require integral milliseconds. With fps, the number of
    /// frames is rounded up; WebM and MKV round each absolute sample boundary
    /// to the nearest millisecond so rounding errors do not accumulate.
    pub fn timing(&self, durations: impl IntoIterator<Item = Duration>) -> Result<VideoTiming> {
        self.validate_fps()?;
        let matroska = matches!(self, Self::Webm(_) | Self::Mkv(_));
        let name = self.name();
        let overflow =
            || Error::Data(format!("{name} video timing exceeds the supported range").into());
        let mut total = Duration::ZERO;
        let mut count = 0_u32;
        let mut unit = SECOND;
        for (i, dt) in durations.into_iter().enumerate() {
            if dt.is_zero() {
                return Err(Error::Data(
                    format!("{name} frame {i} duration must be positive").into(),
                ));
            }
            total = total.checked_add(dt).ok_or_else(overflow)?;
            count = count.checked_add(1).ok_or_else(overflow)?;
            if self.fps().is_none() {
                if matroska && !dt.subsec_nanos().is_multiple_of(1_000_000) {
                    return Err(Error::Data(format!("{name} frame {i} duration must be exact in milliseconds; adjust duration or set fps").into()));
                }
                // gcd(1 s, all frame durations), in nanoseconds.
                let mut rem = dt.subsec_nanos();
                while rem != 0 {
                    (unit, rem) = (rem, unit % rem);
                }
            }
        }
        if count == 0 {
            return Err(Error::Data(
                format!("{name} requires at least one frame").into(),
            ));
        }
        let (timescale, duration_ticks) = if let Some(fps) = self.fps() {
            count = samples_before(total, fps).ok_or_else(overflow)?;
            let scale = if matroska { 1000 } else { fps };
            (scale, boundary(count, scale, fps).ok_or_else(overflow)?)
        } else {
            let scale = if matroska { 1000 } else { SECOND / unit };
            let ticks = total.as_nanos() / u128::from(SECOND / scale);
            (scale, u32::try_from(ticks).map_err(|_| overflow())?)
        };
        // oxideav-mov writes version 0 headers and mp4 accumulates a
        // chunk's duration in a u32. Never let either truncate the timeline.
        Ok(VideoTiming {
            source_duration: total,
            sample_count: count,
            timescale,
            duration_ticks,
        })
    }
}

// k/fps < end, so an exact boundary belongs to the next source interval.
fn samples_before(end: Duration, fps: u32) -> Option<u32> {
    let count = (end.as_nanos() * u128::from(fps)).div_ceil(u128::from(SECOND));
    u32::try_from(count).ok()
}

fn boundary(k: u32, scale: u32, fps: u32) -> Option<u32> {
    let ticks = (u64::from(k) * u64::from(scale) + u64::from(fps / 2)) / u64::from(fps);
    u32::try_from(ticks).ok()
}

pub(super) struct Sample<'a> {
    pub pixels: &'a PixelBuffer,
    pub pts: u32,
    pub duration: u32,
}

impl VideoTiming {
    // Expand only while encoding: even a long hold costs one source frame.
    pub(super) fn samples<'a>(
        self,
        frames: &'a [(&'a PixelBuffer, Duration)],
        fps: Option<u32>,
    ) -> impl Iterator<Item = Sample<'a>> {
        let mut end = Duration::ZERO;
        let mut next = 0;
        let mut pts = 0;
        frames.iter().flat_map(move |&(pixels, dt)| {
            end += dt;
            let first = next;
            next = fps.map_or_else(
                || first + 1,
                |rate| samples_before(end, rate).expect("validated count"),
            );
            let start = pts;
            if fps.is_none() {
                pts = u32::try_from(end.as_nanos() / u128::from(SECOND / self.timescale))
                    .expect("validated timeline");
            }
            let stop = pts;
            (first..next).map(move |k| {
                let (pts, until) = if let Some(rate) = fps {
                    let tick = |n| boundary(n, self.timescale, rate).expect("validated timeline");
                    (tick(k), tick(k + 1))
                } else {
                    (start, stop)
                };
                Sample {
                    pixels,
                    pts,
                    duration: until - pts,
                }
            })
        })
    }
}
