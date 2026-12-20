use super::super::{ExportRegion, PixelFormat, PixelOptions, PngSizing};
use super::FrameRate;
use crate::{style::OpaqueColor, Error, Result};

/// Silent video publication, with one codec per container.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum VideoOptions {
    /// H.264 in MP4.
    Mp4(Mp4Options),
    /// VP9 in WebM.
    Webm(WebmOptions),
    /// RGB FFV1 with alpha in Matroska.
    Mkv(MkvOptions),
    /// ProRes in QuickTime.
    Mov(MovOptions),
}

macro_rules! video_options {
    ($(#[$attr:meta])* $name:ident, $variant:ident, $constructor:ident
     $(, $field:ident: $ty:ty = $default:expr)* $(,)?) => {
        $(#[$attr])*
        #[derive(Debug, Clone, PartialEq)]
        #[must_use]
        pub struct $name {
            pub(crate) pixels: PixelOptions,
            pub(crate) fps: Option<FrameRate>,
            $(pub(crate) $field: $ty,)*
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    pixels: PixelOptions::default(),
                    fps: None,
                    $($field: $default,)*
                }
            }
        }

        impl $name {
            /// Use the default codec settings and preserve the source timing.
            pub fn $constructor() -> Self {
                Self::default()
            }

            /// Sample the source at k/fps, starting at zero, while k/fps is
            /// less than the total duration. Short holds may be skipped and the
            /// last sample may extend past the source end. See [`VideoOptions::timing`].
            pub fn fps(mut self, fps: impl Into<FrameRate>) -> Self {
                self.fps = Some(fps.into());
                self
            }

            /// Sample all frames at this size.
            pub fn sizing(mut self, sizing: PngSizing) -> Self {
                self.pixels = self.pixels.sizing(sizing);
                self
            }

            /// Select the common publication frame.
            pub fn region(mut self, region: ExportRegion) -> Self {
                self.pixels = self.pixels.region(region);
                self
            }

            /// Remove structural paper before sampling.
            pub fn transparent(mut self, transparent: bool) -> Self {
                self.pixels = self.pixels.transparent(transparent);
                self
            }

            /// Composite each frame over this opaque sRGB background.
            pub fn matte(mut self, matte: OpaqueColor) -> Self {
                self.pixels = self.pixels.matte(matte);
                self
            }
        }

        impl From<$name> for VideoOptions {
            fn from(options: $name) -> Self {
                Self::$variant(options)
            }
        }
    };
}

video_options!(
    /// MP4 with H.264, limited-range 4:2:0. Requires opaque, even-sized frames.
    /// Both sides must be at least 16 pixels; the shorter side may be at most
    /// 2160 pixels and the longer at most 3840.
    Mp4Options, Mp4, h264,
);

video_options!(
    /// WebM with VP9. Defaults to opaque video at CRF 20.
    WebmOptions, Webm, vp9,
    crf: u32 = 20,
    preserve_alpha: bool = false,
);

impl WebmOptions {
    pub(super) const MAX_CRF: u32 = 63;

    /// Set the color quality factor (0..=63, lower means finer quantization).
    pub const fn crf(mut self, crf: u32) -> Self {
        self.crf = crf;
        self
    }

    /// Encode a separate VP9 alpha stream in each BlockGroup.
    pub const fn preserve_alpha(mut self) -> Self {
        self.preserve_alpha = true;
        self
    }
}

video_options!(
    /// Matroska with lossless FFV1, straight BGRA8 including hidden color.
    MkvOptions, Mkv, ffv1,
    pixel_format: PixelFormat = PixelFormat::Bgra8,
);

impl MkvOptions {
    /// Select the decoded sample layout. FFV1 archives require [`PixelFormat::Bgra8`].
    pub const fn pixel_format(mut self, format: PixelFormat) -> Self {
        self.pixel_format = format;
        self
    }
}

/// Apple ProRes sample description in a MOV track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovProfile {
    /// Opaque 4:2:2 HQ (apch).
    ProRes422Hq,
    /// 4:4:4:4 (ap4h), including a straight alpha plane.
    ProRes4444,
}

video_options!(
    /// QuickTime ProRes. Defaults to opaque 422 HQ.
    MovOptions, Mov, prores_422_hq,
    profile: MovProfile = MovProfile::ProRes422Hq,
    preserve_alpha: bool = false,
);

impl MovOptions {
    /// Use ProRes 4444 with an alpha plane.
    pub fn prores_4444() -> Self {
        Self {
            profile: MovProfile::ProRes4444,
            ..Self::default()
        }
    }

    /// Require uncomposited alpha. Incompatible with 422 HQ or a matte.
    pub const fn preserve_alpha(mut self) -> Self {
        self.preserve_alpha = true;
        self
    }
}

impl VideoOptions {
    pub(crate) fn pixels(&self) -> &PixelOptions {
        match self {
            Self::Mp4(o) => &o.pixels,
            Self::Webm(o) => &o.pixels,
            Self::Mkv(o) => &o.pixels,
            Self::Mov(o) => &o.pixels,
        }
    }

    /// Exact requested sample rate, or `None` to preserve original holds.
    pub fn fps(&self) -> Option<FrameRate> {
        match self {
            Self::Mp4(o) => o.fps,
            Self::Webm(o) => o.fps,
            Self::Mkv(o) => o.fps,
            Self::Mov(o) => o.fps,
        }
    }

    /// Canonical container name and filename extension.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Mp4(_) => "mp4",
            Self::Webm(_) => "webm",
            Self::Mkv(_) => "mkv",
            Self::Mov(_) => "mov",
        }
    }

    pub(in crate::output) fn supports_alpha(&self) -> Result<bool> {
        let (supported, required) = match self {
            Self::Mp4(_) => (false, false),
            Self::Webm(o) => {
                if o.crf > WebmOptions::MAX_CRF {
                    return Err(Error::Data("WebM VP9 crf must be in 0..=63".into()));
                }
                (o.preserve_alpha, o.preserve_alpha)
            }
            Self::Mkv(o) => {
                if o.pixel_format != PixelFormat::Bgra8 {
                    return Err(Error::Data("MKV FFV1 requires bgra8".into()));
                }
                (true, false)
            }
            Self::Mov(o) => (o.profile == MovProfile::ProRes4444, o.preserve_alpha),
        };
        if required && !supported {
            return Err(Error::Data(
                "MOV ProRes 422 HQ cannot preserve alpha; use 4444".into(),
            ));
        }
        if required && self.pixels().matte.is_some() {
            return Err(Error::Data(
                "cannot preserve video alpha with a matte".into(),
            ));
        }
        Ok(supported)
    }
}
