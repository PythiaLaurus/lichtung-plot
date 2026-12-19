//! Colour image options. Omitted sampling is resolved by the receiver.
use super::{Encoding, ExportRegion, Format, OpaqueColor, PngSizing};
use crate::{Error, Result};

/// Lossless TIFF strip compression, applied independently to each page.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TiffCompression {
    /// Store the original bytes.
    None,
    /// Balanced Deflate.
    #[default]
    Deflate,
    /// Lempel–Ziv–Welch compression.
    Lzw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Webp {
    pub lossless: bool,
    pub quality: Option<u8>,
}

pub(super) fn quality(value: u32) -> Result<u8> {
    u8::try_from(value)
        .ok()
        .filter(|q| *q <= 100)
        .ok_or_else(|| Error::Data("quality must be an integer in 0..=100".into()))
}

macro_rules! options {
    ($ty:ident,$factory:ident,$encoding:expr,$doc:literal) => {
        #[doc=$doc]
        #[derive(Debug, Clone, PartialEq)]
        #[must_use]
        pub struct $ty(Format);

        impl Format {
            #[doc=$doc]
            pub const fn $factory() -> Self {
                let mut device = Self::svg();
                device.encoding = $encoding;
                device
            }
        }
        impl Default for $ty {
            fn default() -> Self {
                Self(Format::$factory())
            }
        }
        impl $ty {
            /// Select physical DPI or a pixel size without physical density.
            pub fn sizing(mut self, sizing: PngSizing) -> Self {
                self.0 = self.0.sizing(sizing);
                self
            }
            /// Select the publication frame.
            pub fn region(mut self, region: ExportRegion) -> Self {
                self.0 = self.0.region(region);
                self
            }
            /// Composite the rendered image over an opaque sRGB background.
            /// Required for JPEG if transparency would otherwise remain.
            pub fn matte(mut self, color: OpaqueColor) -> Self {
                self.0 = self.0.matte(color);
                self
            }
            /// Remove identifiable structural paper before rendering.
            pub fn transparent(mut self, transparent: bool) -> Self {
                self.0 = self.0.transparent(transparent);
                self
            }
        }
        impl From<$ty> for Format {
            fn from(value: $ty) -> Self {
                value.0
            }
        }
        impl From<$ty> for crate::output::Publication<'_> {
            fn from(value: $ty) -> Self {
                Self::Format(value.0)
            }
        }
    };
}
options!(
    JpegOptions,
    jpeg,
    Encoding::Jpeg(75),
    "RGB JPEG, quality 75 by default."
);
options!(
    WebpOptions,
    webp,
    Encoding::Webp(Webp {
        lossless: false,
        quality: None
    }),
    "Static WebP, lossy quality 80 by default."
);
options!(
    TiffOptions,
    tiff,
    Encoding::Tiff(TiffCompression::Deflate),
    "Single or multi-page TIFF with straight alpha and Deflate by default."
);

impl JpegOptions {
    /// Set quality in 0..=100. The encoder uses the lowest quantization quality for both 0 and 1.
    pub fn quality(mut self, value: u32) -> Result<Self> {
        self.0.encoding = Encoding::Jpeg(quality(value)?);
        Ok(self)
    }
}
impl WebpOptions {
    /// Preserve all four channels exactly. Incompatible with explicit lossy quality.
    pub fn lossless(mut self, lossless: bool) -> Self {
        if let Encoding::Webp(ref mut webp) = self.0.encoding {
            webp.lossless = lossless;
        }
        self
    }
    /// Select lossy quality in 0..=100.
    pub fn quality(mut self, value: u32) -> Result<Self> {
        if let Encoding::Webp(ref mut webp) = self.0.encoding {
            webp.quality = Some(quality(value)?);
        }
        Ok(self)
    }
}
impl TiffOptions {
    /// Apply one lossless compression scheme to all occurrences.
    pub fn compression(mut self, value: TiffCompression) -> Self {
        self.0.encoding = Encoding::Tiff(value);
        self
    }
}
