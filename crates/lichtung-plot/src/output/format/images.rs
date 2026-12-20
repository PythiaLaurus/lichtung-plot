//! Typed AVIF and JP2 options. Only the metadata payloads need shared ownership.
use std::sync::Arc;

use super::{Encoding, ExportRegion, Format, OpaqueColor, PngSizing};
use crate::{Error, Result};

mod metadata;
pub(in crate::output) use metadata::ImageMetadata;

/// AV1 chroma sampling. Monochrome explicitly discards colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvifChroma {
    /// Full resolution on all planes. Required for reversible RGB.
    Yuv444,
    /// Half horizontal chroma resolution.
    Yuv422,
    /// Half horizontal and vertical chroma resolution.
    Yuv420,
    /// Luma and optional alpha only.
    Yuv400,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Avif {
    pub quality: Option<u8>,
    pub speed: u8,
    pub lossless: bool,
    pub chroma: Option<AvifChroma>,
    pub full_range: bool,
    pub alpha: bool,
    pub pasp: Option<(u32, u32)>,
    pub primary: Option<usize>,
}

impl Avif {
    pub const DEFAULT: Self = Self {
        quality: None,
        speed: 6,
        lossless: false,
        chroma: None,
        full_range: true,
        alpha: true,
        pasp: None,
        primary: None,
    };

    pub fn validate(self) -> Result<()> {
        if self.quality.is_some_and(|q| q > 100) {
            return Err(Error::Data("AVIF quality must be in 0..=100".into()));
        }
        if self.speed > 10 {
            return Err(Error::Data("AVIF speed must be in 0..=10".into()));
        }
        if self.lossless
            && (self.quality.is_some()
                || !self.full_range
                || self.chroma.is_some_and(|c| c != AvifChroma::Yuv444))
        {
            return Err(Error::Data(
                "lossless AVIF requires full range, 4:4:4 and no explicit quality".into(),
            ));
        }
        if matches!(self.pasp, Some((0, _) | (_, 0))) {
            return Err(Error::Data("AVIF pasp spacings must be positive".into()));
        }
        Ok(())
    }

    pub fn primary(self, count: usize) -> Result<usize> {
        let primary = self.primary.unwrap_or(0);
        if count > usize::from(u16::MAX) {
            return Err(Error::Data("AVIF page count exceeds 65535".into()));
        }
        if primary >= count {
            return Err(Error::Data(
                format!("AVIF primary {primary} outside 0..{count}").into(),
            ));
        }
        Ok(primary)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Jp2 {
    pub ratio: Option<f32>,
    pub alpha: bool,
}

impl Jp2 {
    pub const DEFAULT: Self = Self {
        ratio: None,
        alpha: true,
    };

    pub fn validate(self) -> Result<()> {
        if self.ratio.is_some_and(|r| !r.is_finite() || r <= 1.) {
            return Err(Error::Data(
                "JP2 lossy ratio must be finite and greater than one".into(),
            ));
        }
        Ok(())
    }
}

macro_rules! image_options {
    ($(#[$doc:meta])* $name:ident, $device:ident, $default:expr) => {
        $(#[$doc])*
        #[must_use]
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name(Format);

        impl Default for $name {
            fn default() -> Self { Self($default) }
        }

        impl $name {
            fn settings(&mut self) -> &mut $device {
                let Encoding::$device(settings) = &mut self.0.encoding else {
                    unreachable!("typed image device")
                };
                settings
            }
            fn metadata(&mut self) -> &mut ImageMetadata {
                Arc::make_mut(self.0.image_metadata.get_or_insert_with(Arc::default))
            }
            /// Sample the requested dimensions. DPI sets AVIF Exif or JP2 capture and display resolution.
            pub fn sizing(mut self, sizing: PngSizing) -> Self {
                self.0 = self.0.sizing(sizing);
                self
            }
            /// Publish only the selected region.
            pub fn region(mut self, region: ExportRegion) -> Self {
                self.0 = self.0.region(region);
                self
            }
            /// Remove native structural paper before sampling.
            pub fn transparent(mut self, transparent: bool) -> Self {
                self.0 = self.0.transparent(transparent);
                self
            }
            /// Composite the completed picture on an opaque sRGB background.
            pub fn matte(mut self, matte: OpaqueColor) -> Self {
                self.0 = self.0.matte(matte);
                self
            }
            /// Preserve alpha by default. Disabling alpha requires opaque samples.
            pub fn alpha(mut self, preserve: bool) -> Self {
                self.settings().alpha = preserve;
                self
            }
            /// Attach an RGB ICC profile describing the sRGB samples, without converting them.
            pub fn icc(mut self, profile: impl Into<Arc<[u8]>>) -> Self {
                self.metadata().icc = Some(profile.into());
                self
            }
        }

        impl From<$name> for crate::output::Publication<'_> {
            fn from(options: $name) -> Self { Self::Format(options.0) }
        }
    }
}

image_options!(
    /// Static AVIF, using the same native samples as pixel reads.
    AvifOptions, Avif, Format::avif()
);
image_options!(
    /// Untimed AVIF page occurrences with a separately selectable cover.
    AvifCollectionOptions, Avif, Format {
        encoding: Encoding::Avif(Avif { primary: Some(0), ..Avif::DEFAULT }),
        ..Format::svg()
    }
);
image_options!(
    /// JP2 with reversible 5/3 compression and straight opacity by default.
    Jp2Options, Jp2, Format::jp2()
);

macro_rules! avif_options {
    ($name:ident) => {
        impl $name {
            /// Request reversible RGB and alpha. Conflicts with explicit quality,
            /// chroma subsampling, monochrome and limited range.
            pub fn lossless(mut self, lossless: bool) -> Self {
                self.settings().lossless = lossless;
                self
            }
            /// Lossy colour quality, 0–100 (default 75). Alpha stays lossless.
            pub fn quality(mut self, quality: u8) -> Self {
                self.settings().quality = Some(quality);
                self
            }
            /// libavif speed setting, 0–10 (default 6).
            pub fn speed(mut self, speed: u8) -> Self {
                self.settings().speed = speed;
                self
            }
            /// Chroma sampling. Defaults to 4:2:0 when lossy and 4:4:4 when lossless.
            pub fn chroma(mut self, chroma: AvifChroma) -> Self {
                self.settings().chroma = Some(chroma);
                self
            }
            /// Select full (default) or limited range colour samples.
            pub fn full_range(mut self, full: bool) -> Self {
                self.settings().full_range = full;
                self
            }
            /// Pixel aspect ratio as positive horizontal and vertical spacings, independent of DPI.
            pub fn pasp(mut self, horizontal: u32, vertical: u32) -> Self {
                self.settings().pasp = Some((horizontal, vertical));
                self
            }
            /// Supply a TIFF Exif block. Conflicts with explicit DPI.
            pub fn exif(mut self, bytes: impl Into<Arc<[u8]>>) -> Self {
                self.metadata().exif = Some(bytes.into());
                self
            }
            /// Attach a UTF-8 XML packet.
            pub fn xmp(mut self, xml: impl Into<Arc<str>>) -> Self {
                self.metadata().xmp = Some(xml.into());
                self
            }
        }
    };
}
avif_options!(AvifOptions);
avif_options!(AvifCollectionOptions);

impl AvifCollectionOptions {
    /// Select a zero-based page occurrence as primary, retaining display order.
    pub fn primary(mut self, index: usize) -> Self {
        self.settings().primary = Some(index);
        self
    }
}

impl Jp2Options {
    /// Preserve the supplied RGB(A)8 samples exactly.
    pub fn lossless() -> Self {
        Self::default()
    }

    /// Use the irreversible 9/7 transform and a target compression ratio greater than one.
    pub fn lossy_ratio(ratio: f32) -> Result<Self> {
        let mut options = Self::default();
        options.settings().ratio = Some(ratio);
        options.settings().validate()?;
        Ok(options)
    }
}

impl From<AvifOptions> for Format {
    fn from(options: AvifOptions) -> Self {
        options.0
    }
}

impl From<Jp2Options> for Format {
    fn from(options: Jp2Options) -> Self {
        options.0
    }
}

impl From<AvifCollectionOptions> for Format {
    fn from(options: AvifCollectionOptions) -> Self {
        options.0
    }
}

impl Format {
    pub(super) fn validate_images(&self) -> Result<()> {
        match self.encoding {
            Encoding::Avif(settings) => settings.validate()?,
            Encoding::Jp2(settings) => settings.validate()?,
            _ => return Ok(()),
        }
        self.region.validate()?;
        if let Some(metadata) = &self.image_metadata {
            metadata.validate()?;
        }
        Ok(())
    }
}

impl From<AvifOptions> for AvifCollectionOptions {
    fn from(options: AvifOptions) -> Self {
        Self(options.0).primary(0)
    }
}
