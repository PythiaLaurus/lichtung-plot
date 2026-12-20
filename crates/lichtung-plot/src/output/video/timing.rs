use super::{PixelBuffer, VideoOptions};
use crate::animation::{gcd, FrameDuration};
use crate::{Error, Result};

/// Exact frames per second. For example, pass
/// `FrameRate::from_ratio(30_000, 1_001)?` to [`super::Mp4Options::fps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRate {
    numerator: u32,
    denominator: u32,
}

impl FrameRate {
    /// Reduce a positive frame rate to lowest terms.
    pub fn from_ratio(numerator: u32, denominator: u32) -> Result<Self> {
        if numerator == 0 || denominator == 0 {
            return Err(Error::Data(
                "fps needs a positive numerator and denominator".into(),
            ));
        }
        let factor = u32::try_from(gcd(numerator.into(), denominator.into()))
            .expect("gcd divides both u32 components");
        Ok(Self {
            numerator: numerator / factor,
            denominator: denominator / factor,
        })
    }
    /// Frames in the reduced ratio.
    pub const fn numerator(self) -> u32 {
        self.numerator
    }
    /// Seconds in the reduced ratio.
    pub const fn denominator(self) -> u32 {
        self.denominator
    }
}

impl From<u32> for FrameRate {
    fn from(numerator: u32) -> Self {
        Self {
            numerator,
            denominator: 1,
        }
    }
}

const SECOND: u32 = 1_000_000_000;

/// The actual file timeline. The last frame ends at
/// `duration_ticks / timescale` seconds, including any fps quantization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoTiming {
    /// Exact sum of input frame durations.
    pub source_duration: FrameDuration,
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
        if self.fps().is_some_and(|fps| {
            fps.numerator == 0
                || u64::from(fps.numerator) > u64::from(limit) * u64::from(fps.denominator)
        }) {
            return Err(Error::Data(
                format!("{} fps must be positive and at most {limit}", self.name()).into(),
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
    pub fn timing(
        &self,
        durations: impl IntoIterator<Item = impl Into<FrameDuration>>,
    ) -> Result<VideoTiming> {
        self.validate_fps()?;
        let matroska = matches!(self, Self::Webm(_) | Self::Mkv(_));
        let name = self.name();
        let overflow =
            || Error::Data(format!("{name} video timing exceeds the supported range").into());
        let mut total = FrameDuration::ZERO;
        let mut count = 0_u32;
        let mut scale = if matroska { 1000 } else { 1 };
        for (i, dt) in durations.into_iter().enumerate() {
            crate::operation::check()?;
            let dt = dt.into();
            if dt.is_zero() {
                return Err(Error::Data(
                    format!("{name} frame {i} duration must be positive").into(),
                ));
            }
            total = total.checked_add(dt).ok_or_else(overflow)?;
            count = count.checked_add(1).ok_or_else(overflow)?;
            if self.fps().is_none() {
                if matroska && dt.ticks(1000).is_none() {
                    return Err(Error::Data(format!("{name} frame {i} duration must be exact in milliseconds; adjust duration or set fps").into()));
                }
                scale = dt.common_scale(scale).ok_or_else(overflow)?;
            }
        }
        if count == 0 {
            return Err(Error::Data(
                format!("{name} requires at least one frame").into(),
            ));
        }
        let (timescale, duration_ticks) = if let Some(fps) = self.fps() {
            count = samples_before(total, fps).ok_or_else(overflow)?;
            let scale = if matroska { 1000 } else { fps.numerator };
            (scale, boundary(count, scale, fps).ok_or_else(overflow)?)
        } else {
            let ticks = total.ticks(scale).ok_or_else(overflow)?;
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
fn samples_before(end: FrameDuration, fps: FrameRate) -> Option<u32> {
    // Split off whole seconds before multiplying. Each product is < 2^96.
    // For integer d > 0, ceil(ceil(x)/d) = ceil(x/d).
    let n = end.numerator();
    let d = u128::from(end.denominator());
    let rate = u128::from(fps.numerator);
    let scaled = (n / d) * rate + ((n % d) * rate).div_ceil(d);
    u32::try_from(scaled.div_ceil(fps.denominator.into())).ok()
}

fn boundary(k: u32, scale: u32, fps: FrameRate) -> Option<u32> {
    let numerator = u128::from(k) * u128::from(scale) * u128::from(fps.denominator);
    let divisor = u128::from(fps.numerator);
    u32::try_from((numerator + divisor / 2) / divisor).ok()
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
        frames: &'a [(&'a PixelBuffer, FrameDuration)],
        fps: Option<FrameRate>,
    ) -> impl Iterator<Item = Sample<'a>> {
        let mut end = FrameDuration::ZERO;
        let mut next = 0;
        let mut pts = 0;
        frames.iter().flat_map(move |&(pixels, dt)| {
            end = end.checked_add(dt).expect("validated boundaries");
            let first = next;
            next = fps.map_or_else(
                || first + 1,
                |rate| samples_before(end, rate).expect("validated count"),
            );
            let start = pts;
            if fps.is_none() {
                pts = u32::try_from(end.ticks(self.timescale).expect("exact timescale"))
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
