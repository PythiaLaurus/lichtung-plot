//! The receiver selects a timed image, a video, or a complete frame collection.
//! Only the image devices have a repetition count in their bitstream.
use super::{
    format::Encoding, ArchiveOptions, AvifOptions, ExportRegion, Format, FrameHtmlOptions,
    GifOptions, MkvOptions, MovOptions, Mp4Options, PngCompression, PngOptions, PngSizing,
    VideoOptions, WebmOptions, WebpOptions,
};
use crate::{style::OpaqueColor, Error, Result};
use std::path::Path;
mod recipe;

/// A complete delivery of a finite set of frames. Unlike a single-image
/// [`Format`], the device receives the duration of every occurrence.
///
/// Timed images and videos sample a common region at source size by default.
/// A ZIP stores independent images and exact durations in `manifest.json`.
/// Its default PNGs use 300 DPI; for source resolution pass
/// `ArchiveOptions::images(Format::png().sizing(PngSizing::Source))`.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct FrameFormat(pub(super) Device);

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Device {
    Image { format: Format, loop_count: u32 },
    Video(VideoOptions),
    Archive(ArchiveOptions),
    Html(FrameHtmlOptions),
}

macro_rules! timed {
    ($(#[doc = $doc:expr])* $options:ident, $image:ident, $ctor:ident) => {
        $(#[doc = $doc])*
        #[derive(Clone, Debug, PartialEq)]
        #[must_use]
        pub struct $options {
            format: Format,
            loop_count: u32,
        }

        impl Default for $options {
            fn default() -> Self {
                Self { format: Format::$ctor(), loop_count: 1 }
            }
        }

        impl From<$image> for $options {
            fn from(options: $image) -> Self {
                Self { format: options.into(), loop_count: 1 }
            }
        }

        impl $options {
            /// Total plays, including the first. One by default; zero repeats indefinitely.
            pub const fn loop_count(mut self, count: u32) -> Self {
                self.loop_count = count;
                self
            }

            /// Select a common output size for all frames.
            pub fn sizing(mut self, sizing: PngSizing) -> Self {
                self.format = self.format.sizing(sizing);
                self
            }

            /// Select one stable crop for the whole sequence.
            pub fn region(mut self, region: ExportRegion) -> Self {
                self.format = self.format.region(region);
                self
            }

            /// Composite each frame over the same opaque sRGB background.
            pub fn matte(mut self, matte: OpaqueColor) -> Self {
                self.format = self.format.matte(matte);
                self
            }

            /// Omit the figure paper where possible.
            pub fn transparent(mut self, transparent: bool) -> Self {
                self.format = self.format.transparent(transparent);
                self
            }
        }

        impl From<$options> for FrameFormat {
            fn from(options: $options) -> Self {
                Self(Device::Image { format: options.format, loop_count: options.loop_count })
            }
        }
    };
}

timed!(
    /// Animated PNG. Accepts both `.apng` and `.png`. Each delay in
    /// seconds must reduce to a fraction with two positive 16-bit terms.
    ApngOptions, PngOptions, png
);
timed!(
    /// Animated GIF. Each delay must be 1–65535 whole centiseconds.
    /// At most 65536 total plays. Construct from [`GifOptions`] to set palette, dithering and threshold.
    GifAnimationOptions, GifOptions, gif
);
timed!(
    /// Animated WebP. Each delay must be 1–16777215 whole milliseconds.
    /// At most 65535 total plays. Construct from [`WebpOptions`] to select quality or lossless coding.
    WebpAnimationOptions, WebpOptions, webp
);
timed!(
    /// A timed AVIF sequence (`.avif` or `.avifs`), up to 2147483648 plays.
    /// Construct from [`AvifOptions`] to select the encoder settings.
    AvifAnimationOptions, AvifOptions, avif
);

impl ApngOptions {
    /// Deflate compression for the independent full-canvas frames.
    pub fn compression(mut self, compression: PngCompression) -> Self {
        self.format = self.format.compression(compression);
        self
    }
}

macro_rules! video {
    ($($ty:ty),+) => {$(
        impl From<$ty> for FrameFormat {
            fn from(options:$ty)->Self {
                Self(Device::Video(options.into()))
            }
        }
    )+};
}
video!(Mp4Options, WebmOptions, MkvOptions, MovOptions);

impl From<VideoOptions> for FrameFormat {
    fn from(options: VideoOptions) -> Self {
        Self(Device::Video(options))
    }
}

impl From<ArchiveOptions> for FrameFormat {
    fn from(options: ArchiveOptions) -> Self {
        Self(Device::Archive(options))
    }
}

impl From<FrameHtmlOptions> for FrameFormat {
    fn from(options: FrameHtmlOptions) -> Self {
        Self(Device::Html(options))
    }
}

impl FrameFormat {
    /// Use the encoder settings of a still PNG, GIF, WebP or AVIF for an
    /// animation. The duration of each occurrence comes from the sequence.
    ///
    /// `format` accepts [`Format`] or any still-image options type convertible
    /// into [`Format`] (such as [`PngOptions`], [`GifOptions`], [`WebpOptions`],
    /// or [`AvifOptions`]).
    pub fn animated(format: impl Into<Format>, loop_count: u32) -> Result<Self> {
        let format = format.into();
        Self::validate_image(&format, loop_count)?;
        Ok(Self(Device::Image { format, loop_count }))
    }

    pub(super) fn validate_image(format: &Format, loop_count: u32) -> Result<()> {
        format.validate_single()?;
        match format.encoding {
            Encoding::Avif(_) if loop_count > i32::MAX as u32 + 1 => {
                return Err(Error::Data(
                    "AVIF loop_count exceeds 2147483648 plays".into(),
                ))
            }
            Encoding::Webp(_) if loop_count > u32::from(u16::MAX) => {
                return Err(Error::Data("WebP loop_count exceeds 65535 plays".into()));
            }
            Encoding::Gif if loop_count > u32::from(u16::MAX) + 1 => {
                return Err(Error::Data("GIF loop_count exceeds 65536 plays".into()));
            }
            Encoding::Png | Encoding::Avif(_) | Encoding::Webp(_) | Encoding::Gif => (),
            _ => {
                return Err(Error::Data(
                    "animated images require PNG, GIF, WebP or AVIF".into(),
                ))
            }
        }
        Ok(())
    }

    /// Infer a device from the final suffix, ignoring ASCII case:
    /// `.apng` or `.png` (APNG), `.gif`, `.webp`, `.avif` or `.avifs`,
    /// `.mp4`, `.webm`, `.mkv`, `.mov`, `.zip` (PNG archive), or
    /// `.html` or `.htm` (offline player with embedded PNGs).
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        [
            Self::from(ApngOptions::default()),
            GifAnimationOptions::default().into(),
            WebpAnimationOptions::default().into(),
            AvifAnimationOptions::default().into(),
            Mp4Options::default().into(),
            WebmOptions::default().into(),
            MkvOptions::default().into(),
            MovOptions::default().into(),
            ArchiveOptions::images(Format::png()).into(),
            FrameHtmlOptions::frames().into(),
        ]
        .into_iter()
        .find(|f| super::value::has_suffix(path, f.suffixes()))
        .ok_or_else(|| {
            Error::Data("frame output requires a supported extension or an explicit device".into())
        })
    }

    /// Default suffix, including the dot.
    pub fn suffix(&self) -> &'static str {
        self.suffixes()[0]
    }

    pub(super) fn suffixes(&self) -> &'static [&'static str] {
        match &self.0 {
            Device::Image { format, .. } => match format.encoding {
                Encoding::Png => &[".apng", ".png"],
                Encoding::Avif(_) => &[".avif", ".avifs"],
                _ => format.suffixes(),
            },
            Device::Video(video) => match video {
                VideoOptions::Mp4(_) => &[".mp4"],
                VideoOptions::Webm(_) => &[".webm"],
                VideoOptions::Mkv(_) => &[".mkv"],
                VideoOptions::Mov(_) => &[".mov"],
            },
            Device::Archive(_) => &[".zip"],
            Device::Html(_) => &[".html", ".htm"],
        }
    }
}
