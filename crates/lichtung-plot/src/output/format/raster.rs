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
        raster_options!(@common $(#[$attr])* $options, $settings);
        impl From<$options> for Format {
            fn from(options: $options) -> Self {
                Self::from_pixels(options.pixels, Encoding::$device(options.settings))
            }
        }
    };
    (@common $(#[$attr:meta])* $options:ident, $settings:ty) => {
        $(#[$attr])*
        #[derive(Debug, Clone, PartialEq, Default)]
        #[must_use]
        pub struct $options {
            settings: $settings,
            pixels: PixelOptions,
        }

        impl $options {
            /// Sample at the requested size. Defaults to source dimensions except for GIF.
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

        impl From<$options> for crate::output::Publication<'_> {
            fn from(options: $options) -> Self { Self::Format(options.into()) }
        }
    }
}

impl Format {
    fn from_pixels(pixels: PixelOptions, encoding: Encoding) -> Self {
        Self {
            encoding,
            sizing: pixels.sizing,
            region: pixels.region,
            transparent: pixels.transparent,
            matte: pixels.matte,
            ..Self::svg()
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

/// Visible color selection for GIF images.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GifPalette {
    /// Preserve exact colors when possible, otherwise use deterministic NeuQuant.
    #[default]
    Auto,
    /// Fail if visible colors and any transparent index exceed 256 entries.
    Exact,
    /// Map to the closest supplied RGB color. Transparency needs an extra entry.
    Supplied(Vec<OpaqueColor>),
}

/// Error diffusion when mapping colors to a GIF palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GifDither {
    /// Map samples independently.
    #[default]
    None,
    /// Diffuse RGB errors to neighboring samples in scanline order.
    FloydSteinberg,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::output) struct Gif {
    pub palette: GifPalette,
    pub dither: GifDither,
    pub threshold: Option<f64>,
    pub comment: Option<String>,
}

impl Gif {
    pub(super) fn validate(&self, matte: Option<OpaqueColor>) -> Result<()> {
        if let Some(k) = self.threshold {
            if !(0.0..=1.0).contains(&k) {
                return Err(Error::Data("GIF threshold must be finite in 0..=1".into()));
            }
            if matte.is_some() {
                return Err(Error::Data("GIF threshold conflicts with matte".into()));
            }
        }
        if let GifPalette::Supplied(colors) = &self.palette {
            if !(1..=256).contains(&colors.len()) {
                return Err(Error::Data(
                    "GIF palette requires 1..=256 visible colors".into(),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn stored(self) -> Option<std::sync::Arc<Self>> {
        (self != Self::default()).then(|| self.into())
    }
}

raster_options!(@common
    /// Static GIF89a. Native plots default to 300 DPI sampling without density metadata.
    GifOptions, Gif
);

impl GifOptions {
    /// Select automatic, exact, or supplied visible colors.
    pub fn palette(mut self, palette: GifPalette) -> Self {
        self.settings.palette = palette;
        self
    }

    /// Choose error diffusion for colors outside the table.
    pub fn dither(mut self, dither: GifDither) -> Self {
        self.settings.dither = dither;
        self
    }

    /// Treat opacity strictly below this fraction as transparent and the rest
    /// as opaque. Mutually exclusive with matte.
    pub fn threshold(mut self, threshold: f64) -> Self {
        self.settings.threshold = Some(threshold);
        self
    }

    /// Include one UTF-8 GIF comment extension.
    pub fn comment(mut self, comment: impl Into<String>) -> Self {
        self.settings.comment = Some(comment.into());
        self
    }
}

impl From<GifOptions> for Format {
    fn from(options: GifOptions) -> Self {
        Self {
            gif: options.settings.stored(),
            ..Self::from_pixels(options.pixels, Encoding::Gif)
        }
    }
}

/// Lossless storage of PSD pixel and alpha planes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PsdCompression {
    /// Uncompressed planes.
    None,
    /// PackBits, independently for each scanline.
    #[default]
    Rle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PsdLayers {
    Merged,
    Native,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Psd {
    pub compression: PsdCompression,
    pub layers: PsdLayers,
}

impl Psd {
    pub const DEFAULT: Self = Self {
        compression: PsdCompression::Rle,
        layers: PsdLayers::Merged,
    };
}

impl Default for Psd {
    fn default() -> Self {
        Self::DEFAULT
    }
}

raster_options!(
    /// Photoshop v1, sRGB with transparency. Defaults to one merged layer and RLE.
    PsdOptions, Psd, Psd
);

impl PsdOptions {
    /// Store the completed image in one straight RGBA pixel layer.
    pub fn merged() -> Self {
        Self::default()
    }

    /// Retain native paint layers and normal compositing groups as switchable
    /// pixel layers and folders. Requires a native scene; text is rasterized.
    pub fn native_layers() -> Self {
        let mut options = Self::default();
        options.settings.layers = PsdLayers::Native;
        options
    }

    /// Select uncompressed planes or PackBits scanlines.
    pub fn compression(mut self, compression: PsdCompression) -> Self {
        self.settings.compression = compression;
        self
    }
}
