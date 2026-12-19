//! Explicit selection of a currently implemented publication device.

use super::{ExportRegion, PdfText, PixelOptions, PngCompression, PngOptions, PngSizing};
use crate::style::OpaqueColor;
use crate::{Error, Result};
mod document;
pub use document::{DocumentMetadata, PdfOptions};
mod raster;
pub(crate) use raster::{BmpDepth, Ppm, PpmEncoding};
pub use raster::{BmpOptions, PpmOptions, PpmTransfer, SgiCompression, SgiOptions};
mod recipe;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    Svg,
    Pdf,
    Png,
    Bmp(BmpDepth),
    Ppm(Ppm),
    Sgi(SgiCompression),
}

/// Representation of graphics in a vector publication.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Graphics {
    /// Retain vector marks and supplied images. Sample deferred fields locally.
    #[default]
    Mixed,
    /// Refuse effective bitmap paint before writing to the destination.
    VectorOnly,
}

/// One single-image device and its call-local options. An omitted raster size
/// is resolved by the actual receiver at publication time.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct Format {
    pub(crate) encoding: Encoding,
    preserve_text: Option<bool>,
    pub(super) text: Option<PdfText>,
    pub(super) metadata: Option<std::sync::Arc<DocumentMetadata>>,
    pub(super) graphics: Option<Graphics>,
    raster_dpi: Option<f64>,
    sizing: Option<PngSizing>,
    compression: Option<PngCompression>,
    pub(crate) region: ExportRegion,
    pub(crate) transparent: bool,
    pub(crate) matte: Option<OpaqueColor>,
}

impl Format {
    /// Infer a currently supported single-image encoder from a filename's
    /// conventional suffix, independently of the actual output destination.
    pub fn from_path(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let extension = path.as_ref().extension().and_then(std::ffi::OsStr::to_str);
        extension
            .and_then(|suffix| {
                Self::devices()
                    .into_iter()
                    .find(|f| f.name().eq_ignore_ascii_case(suffix))
            })
            .ok_or_else(|| {
                Error::Data(
                    "image output requires an explicit device or a supported filename extension"
                        .into(),
                )
            })
    }

    fn devices() -> [Self; 6] {
        [
            Self::svg(),
            Self::png(),
            Self::pdf(),
            Self::bmp(),
            Self::ppm(),
            Self::sgi(),
        ]
    }

    fn name(&self) -> &'static str {
        &self.suffix()[1..]
    }

    /// Source-sized BMP with automatic RGB24 or straight RGBA32 selection.
    pub const fn bmp() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Bmp(BmpDepth::Auto);
        format
    }

    /// Source-sized P6 pixmap, Maxval 255, BT.709.
    pub const fn ppm() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Ppm(Ppm::DEFAULT);
        format
    }

    /// Source-sized uncompressed SGI Iris RGBA.
    pub const fn sgi() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Sgi(SgiCompression::None);
        format
    }

    /// Outlined SVG by default.
    pub const fn svg() -> Self {
        Self {
            encoding: Encoding::Svg,
            preserve_text: None,
            text: None,
            metadata: None,
            graphics: None,
            raster_dpi: None,
            sizing: None,
            compression: None,
            region: ExportRegion::full(),
            transparent: false,
            matte: None,
        }
    }

    /// PDF with outlined glyphs and native paper dimensions.
    pub const fn pdf() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Pdf;
        format
    }

    /// PNG with balanced compression and receiver-dependent default sizing.
    pub const fn png() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Png;
        format
    }

    /// Select outlines (default) or searchable PDF text with embedded fonts.
    pub const fn text(mut self, text: PdfText) -> Self {
        self.text = Some(text);
        self
    }

    /// Supply author metadata for PDF publication.
    pub fn metadata(mut self, metadata: DocumentMetadata) -> Self {
        self.metadata = Some(std::sync::Arc::new(metadata));
        self
    }

    /// Select actual retained text instead of frozen glyph outlines in SVG.
    pub const fn preserve_text(mut self, preserve: bool) -> Self {
        self.preserve_text = Some(preserve);
        self
    }

    /// Select the graphics policy. Mixed publication is the default and samples
    /// deferred fields at 300 DPI unless overridden.
    pub const fn graphics(mut self, graphics: Graphics) -> Self {
        self.graphics = Some(graphics);
        self
    }

    /// Set positive finite DPI for local rasterization. This neither
    /// resizes the page nor resamples supplied photographs. Implies mixed
    /// graphics and conflicts with [`Graphics::VectorOnly`].
    pub const fn raster_dpi(mut self, dpi: f64) -> Self {
        self.raster_dpi = Some(dpi);
        self
    }

    pub(super) fn local_dpi(&self) -> Option<f64> {
        (self.graphics != Some(Graphics::VectorOnly)).then_some(self.raster_dpi.unwrap_or(300.))
    }

    /// Explicit raster sampling, independent of the receiver's default.
    pub const fn sizing(mut self, sizing: PngSizing) -> Self {
        self.sizing = Some(sizing);
        self
    }

    /// Set PNG compression independently of sampling.
    pub const fn compression(mut self, compression: PngCompression) -> Self {
        self.compression = Some(compression);
        self
    }

    /// Select the publication-only output frame.
    pub fn region(mut self, region: ExportRegion) -> Self {
        self.region = region;
        self
    }

    /// Remove semantically identifiable native structural paper.
    pub const fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    /// Place the completed picture over an opaque sRGB background.
    pub const fn matte(mut self, matte: OpaqueColor) -> Self {
        self.matte = Some(matte);
        self
    }

    pub(crate) fn pixel_options(&self, default: PngSizing) -> PixelOptions {
        let mut options = PixelOptions::default()
            .sizing(self.sizing.unwrap_or(default))
            .region(self.region.clone())
            .transparent(self.transparent);
        if let Some(matte) = self.matte {
            options = options.matte(matte);
        }
        options
    }

    /// Conventional extension of the selected encoder, including its dot.
    pub const fn suffix(&self) -> &'static str {
        match self.encoding {
            Encoding::Svg => ".svg",
            Encoding::Pdf => ".pdf",
            Encoding::Png => ".png",
            Encoding::Bmp(_) => ".bmp",
            Encoding::Ppm(_) => ".ppm",
            Encoding::Sgi(_) => ".sgi",
        }
    }

    /// Internet media type of the resulting complete byte stream.
    pub const fn mime_type(&self) -> &'static str {
        match self.encoding {
            Encoding::Svg => "image/svg+xml",
            Encoding::Pdf => "application/pdf",
            Encoding::Png => "image/png",
            Encoding::Bmp(_) => "image/bmp",
            Encoding::Ppm(_) => "image/x-portable-pixmap",
            Encoding::Sgi(_) => "image/sgi",
        }
    }

    /// Validate compatibility of the options with the chosen native device.
    pub fn validate(&self) -> Result<()> {
        if self.text.is_some() && self.encoding != Encoding::Pdf {
            return Err(Error::Data("text requires PDF".into()));
        }
        if let Some(metadata) = &self.metadata {
            if self.encoding != Encoding::Pdf {
                return Err(Error::Data("metadata requires PDF".into()));
            }
            metadata.validate()?;
        }
        let vector = matches!(self.encoding, Encoding::Svg | Encoding::Pdf);
        if self.compression.is_some() && self.encoding != Encoding::Png {
            return Err(Error::Data("PNG compression requires Format::png()".into()));
        }
        if !vector && (self.graphics.is_some() || self.raster_dpi.is_some()) {
            return Err(Error::Data(
                "graphics and raster_dpi require SVG or PDF".into(),
            ));
        }
        if self.preserve_text.is_some() && self.encoding != Encoding::Svg {
            return Err(Error::Data("preserve_text requires Format::svg()".into()));
        }
        if let Some(sizing) = self.sizing {
            if vector {
                return Err(Error::Data("sizing requires a raster device".into()));
            }
            if let PngSizing::Dpi(dpi) = sizing {
                match self.encoding {
                    Encoding::Sgi(_) | Encoding::Ppm(_) => {
                        return Err(Error::Data(
                            "PPM and SGI cannot store physical DPI; use scale or dimensions".into(),
                        ))
                    }
                    Encoding::Bmp(_) => {
                        super::raster::bmp::density(dpi)?;
                    }
                    _ => {}
                }
            }
            crate::render::svg_backend::validate_png_sizing(sizing)?;
        }
        match self.encoding {
            Encoding::Svg | Encoding::Pdf
                if self.graphics == Some(Graphics::VectorOnly) && self.raster_dpi.is_some() =>
            {
                Err(Error::Data(
                    "graphics=vector_only conflicts with raster_dpi".into(),
                ))
            }
            Encoding::Svg | Encoding::Pdf
                if self
                    .raster_dpi
                    .is_some_and(|dpi| !dpi.is_finite() || dpi <= 0.) =>
            {
                Err(Error::Data("raster_dpi must be positive and finite".into()))
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn retains_text(&self) -> bool {
        self.preserve_text.unwrap_or(false)
    }

    pub(crate) fn png_options(&self, default: PngSizing) -> PngOptions {
        PngOptions {
            sizing: self.sizing.unwrap_or(default),
            compression: self.compression.unwrap_or_default(),
        }
    }
}

impl From<PngOptions> for Format {
    fn from(options: PngOptions) -> Self {
        Self::png()
            .sizing(options.sizing)
            .compression(options.compression)
    }
}
