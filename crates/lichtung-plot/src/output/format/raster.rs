//! Typed device options share the same sampling and paper policy.

use super::{Encoding, ExportRegion, Format, OpaqueColor, PixelOptions, PngSizing};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum BmpDepth {
    #[default]
    Auto,
    Rgb24,
    Rgba32,
}

/// Transfer function applied before quantizing PPM samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PpmTransfer {
    /// Convert sRGB through linear light to BT.709.
    #[default]
    Bt709,
    /// Retain the source sRGB transfer function.
    Srgb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum PpmEncoding {
    P3,
    #[default]
    P6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ppm {
    pub encoding: PpmEncoding,
    pub maxval: u16,
    pub transfer: PpmTransfer,
}

impl Ppm {
    pub const DEFAULT: Self = Self {
        encoding: PpmEncoding::P6,
        maxval: 255,
        transfer: PpmTransfer::Bt709,
    };

    pub fn checked_maxval(value: u32) -> Result<u16> {
        u16::try_from(value)
            .ok()
            .filter(|&n| n != 0)
            .ok_or_else(|| Error::Data("PPM maxval must be in 1..=65535".into()))
    }
}

impl Default for Ppm {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// SGI storage for the four bottom-up RGBA planes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SgiCompression {
    /// Verbatim scanlines.
    #[default]
    None,
    /// Run-length encoded scanlines with random-access row tables.
    Rle,
}

macro_rules! raster_options {
    ($(#[$attr:meta])* $options:ident, $device:ident, $settings:ty) => {
        $(#[$attr])*
        #[derive(Debug, Clone, PartialEq, Default)]
        #[must_use]
        pub struct $options {
            settings: $settings,
            pixels: PixelOptions,
        }

        impl $options {
            /// Sample at the requested size. Defaults to source dimensions.
            pub fn sizing(mut self, sizing: PngSizing) -> Self {
                self.pixels = self.pixels.sizing(sizing);
                self
            }
            /// Select the publication-only output frame.
            pub fn region(mut self, region: ExportRegion) -> Self {
                self.pixels = self.pixels.region(region);
                self
            }
            /// Remove structural paper before sampling.
            pub fn transparent(mut self, transparent: bool) -> Self {
                self.pixels = self.pixels.transparent(transparent);
                self
            }
            /// Composite over an opaque sRGB background.
            pub fn matte(mut self, matte: OpaqueColor) -> Self {
                self.pixels = self.pixels.matte(matte);
                self
            }
        }

        impl From<$options> for Format {
            fn from(options: $options) -> Self {
                let pixels = options.pixels;
                Self {
                    encoding: Encoding::$device(options.settings),
                    sizing: pixels.sizing,
                    region: pixels.region,
                    transparent: pixels.transparent,
                    matte: pixels.matte,
                    ..Self::svg()
                }
            }
        }
        impl From<$options> for crate::output::Publication<'_> {
            fn from(options: $options) -> Self { Self::Format(options.into()) }
        }
    }
}

raster_options!(
    /// Windows BMP. The default selects RGB24 for opaque samples and RGBA32 otherwise.
    BmpOptions, Bmp, BmpDepth
);
impl BmpOptions {
    /// Require opaque output. Supply a matte if the scene has residual transparency.
    pub fn rgb24() -> Self {
        Self {
            settings: BmpDepth::Rgb24,
            ..Self::default()
        }
    }
    /// Write V5 sRGB bitfields with straight alpha even for opaque scenes.
    pub fn rgba32() -> Self {
        Self {
            settings: BmpDepth::Rgba32,
            ..Self::default()
        }
    }
}

raster_options!(
    /// Portable pixmap. Defaults to binary P6, Maxval 255 and BT.709.
    PpmOptions, Ppm, Ppm
);
impl PpmOptions {
    /// Plain decimal samples with lines of at most 70 characters.
    pub fn p3() -> Self {
        Self {
            settings: Ppm {
                encoding: PpmEncoding::P3,
                ..Ppm::DEFAULT
            },
            ..Self::default()
        }
    }
    /// Binary samples, big-endian when Maxval exceeds 255.
    pub fn p6() -> Self {
        Self::default()
    }
    /// Set the quantization maximum, from 1 through 65535 inclusive.
    pub fn maxval(mut self, value: u32) -> Result<Self> {
        self.settings.maxval = Ppm::checked_maxval(value)?;
        Ok(self)
    }
    /// Choose the transfer function applied to the final RGB samples.
    pub fn transfer(mut self, transfer: PpmTransfer) -> Self {
        self.settings.transfer = transfer;
        self
    }
}

raster_options!(
    /// SGI Iris with four straight RGBA8 planes, uncompressed by default.
    SgiOptions, Sgi, SgiCompression
);
impl SgiOptions {
    /// Select verbatim or run-length encoded scanlines.
    pub fn compression(mut self, compression: SgiCompression) -> Self {
        self.settings = compression;
        self
    }
}
