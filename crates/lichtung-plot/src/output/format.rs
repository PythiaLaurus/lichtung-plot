//! Explicit selection of a currently implemented publication device.

use super::{ExportRegion, PdfText, PixelOptions, PngCompression, PngOptions, PngSizing};
use crate::style::OpaqueColor;
use crate::{Error, Result};
mod images;
pub(super) use images::ImageMetadata;
pub(crate) use images::{Avif, Jp2};
pub use images::{AvifChroma, AvifCollectionOptions, AvifOptions, Jp2Options};
mod metafile;
pub use metafile::{EmfOptions, MetafileText, WmfOptions};
mod document;
pub use document::{
    DocumentMetadata, PdfOptions, PgfOptions, PgfText, PictOptions, PictexMode, PictexOptions,
    PictexText, PrintOptions, PrintText,
};
mod continuous;
pub(crate) use continuous::Webp;
pub use continuous::{JpegOptions, TiffCompression, TiffOptions, WebpOptions};
mod raster;
pub(super) use raster::Gif;
pub(crate) use raster::{BmpDepth, Ppm, PpmEncoding, Psd, PsdLayers};
pub use raster::{
    BmpOptions, GifDither, GifOptions, GifPalette, PpmOptions, PpmTransfer, PsdCompression,
    PsdOptions, SgiCompression, SgiOptions,
};
mod recipe;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Encoding {
    Avif(Avif),
    Jp2(Jp2),
    Svg,
    Svgz,
    Html,
    Gif,
    Rgba,
    Pgf,
    PgfBundle,
    Pdf,
    Pictex(PictexMode, PictexText),
    Emf(MetafileText),
    Wmf(MetafileText, u16),
    Pict,
    Ps,
    Eps,
    Png,
    Jpeg(u8),
    Webp(Webp),
    Tiff(TiffCompression),
    Bmp(BmpDepth),
    Ppm(Ppm),
    Sgi(SgiCompression),
    Psd(Psd),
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

/// A built-in encoder and its call-local options. The receiver supplies any
/// omitted raster size. [`crate::output::Pages`] accepts PDF, PS, TIFF, untimed AVIF
/// and PiCTeX. For a page ZIP pass [`crate::output::ArchiveOptions`] directly;
/// [`Format::from_path`] interprets a `.zip` as a PGF bundle.
/// For timed output use [`crate::output::FrameFormat`].
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct Format {
    pub(crate) encoding: Encoding,
    preserve_text: Option<bool>,
    pub(super) tagged: Option<bool>,
    pub(super) gif: Option<std::sync::Arc<Gif>>,
    pub(super) text: Option<PdfText>,
    pub(super) pgf_text: Option<PgfText>,
    pub(super) print_text: Option<PrintText>,
    pub(super) image_metadata: Option<std::sync::Arc<ImageMetadata>>,
    pub(super) metadata: Option<std::sync::Arc<DocumentMetadata>>,
    pub(super) compression_level: Option<u32>,
    pub(super) emit_element_ids: Option<bool>,
    pub(super) graphics: Option<Graphics>,
    raster_dpi: Option<f64>,
    sizing: Option<PngSizing>,
    pub(super) compression: Option<PngCompression>,
    pub(crate) region: ExportRegion,
    pub(crate) transparent: bool,
    pub(crate) matte: Option<OpaqueColor>,
}

impl Encoding {
    fn is_vector(self) -> bool {
        matches!(
            self,
            Self::Svg
                | Self::Svgz
                | Self::Html
                | Self::Pgf
                | Self::PgfBundle
                | Self::Pdf
                | Self::Pict
                | Self::Ps
                | Self::Eps
                | Self::Emf(_)
                | Self::Wmf(..)
        )
    }
}

impl Format {
    /// Infer a currently supported single-image encoder from a filename's
    /// conventional suffix, independently of the actual output destination.
    pub fn from_path(path: impl AsRef<std::path::Path>) -> Result<Self> {
        Self::devices()
            .into_iter()
            .find(|format| super::value::has_suffix(path.as_ref(), format.suffixes()))
            .ok_or_else(|| {
                Error::Data(
                    "image output requires an explicit device or a supported filename extension"
                        .into(),
                )
            })
    }

    fn devices() -> [Self; 24] {
        [
            Self::svg(),
            Self::svgz(),
            Self::html(),
            Self::rgba(),
            Self::png(),
            Self::pgf(),
            Self::pgf_bundle(),
            Self::pdf(),
            Self::pictex(),
            Self::emf(),
            Self::wmf(),
            Self::pict(),
            Self::ps(),
            Self::eps(),
            Self::gif(),
            Self::avif(),
            Self::jp2(),
            Self::jpeg(),
            Self::webp(),
            Self::tiff(),
            Self::bmp(),
            Self::ppm(),
            Self::sgi(),
            Self::psd(),
        ]
    }

    /// Canonical identifier used by image recipes, independent of suffix aliases.
    pub fn name(&self) -> &'static str {
        match self.encoding {
            Encoding::Pictex(..) => "pictex",
            Encoding::PgfBundle => "pgf_bundle",
            _ => &self.suffix()[1..],
        }
    }

    /// QuickDraw PICT v2 with local images and native vector marks.
    pub const fn pict() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Pict;
        format
    }

    /// One GIF89a image with automatic palette selection and no dithering.
    pub const fn gif() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Gif;
        format
    }

    /// PostScript with outlined glyphs. Also supports page collections.
    pub const fn ps() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Ps;
        format
    }

    /// Encapsulated PostScript for a single figure.
    pub const fn eps() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Eps;
        format
    }

    /// Select the glyph representation for PostScript and EPS.
    pub const fn print_text(mut self, text: PrintText) -> Self {
        self.print_text = Some(text);
        self
    }

    /// A single offline HTML page containing an outlined SVG with no script.
    pub const fn html() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Html;
        format
    }

    /// Source-sized AVIF with lossy 4:2:0 colour and exact alpha.
    pub const fn avif() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Avif(Avif::DEFAULT);
        format
    }

    /// Source-sized JPEG 2000 in a JP2 container with reversible RGB(A) samples.
    pub const fn jp2() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Jp2(Jp2::DEFAULT);
        format
    }

    /// Gzip-compressed SVG with the same drawing policy as [`Self::svg`].
    pub const fn svgz() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Svgz;
        format
    }

    /// Headerless, top-down, straight sRGB RGBA8. Defaults to source size.
    pub const fn rgba() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Rgba;
        format
    }

    /// Select an SVGZ gzip level from 0 through 9. Omission uses balanced compression.
    pub const fn compression_level(mut self, level: u32) -> Self {
        self.compression_level = Some(level);
        self
    }

    /// Source-sized sRGB Photoshop document with a merged layer and PackBits.
    pub const fn psd() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Psd(Psd::DEFAULT);
        format
    }

    /// Enhanced Metafile on a 0.01 mm virtual device.
    pub const fn emf() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Emf(MetafileText::Outline);
        format
    }

    /// Placeable Windows Metafile with 1440 logical units per inch.
    pub const fn wmf() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Wmf(MetafileText::Outline, 1440);
        format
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
            tagged: None,
            text: None,
            pgf_text: None,
            print_text: None,
            gif: None,
            metadata: None,
            image_metadata: None,
            compression_level: None,
            emit_element_ids: None,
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

    /// Pure PiCTeX with black ink on white paper and document text.
    pub const fn pictex() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Pictex(PictexMode::Pure, PictexText::Document);
        format
    }

    /// UTF-8 PGF picture with frozen outlines. Images require a bundle.
    pub const fn pgf() -> Self {
        let mut format = Self::svg();
        format.encoding = Encoding::Pgf;
        format
    }

    /// A ZIP containing figure.pgf and its relative image resources.
    pub const fn pgf_bundle() -> Self {
        let mut format = Self::pgf();
        format.encoding = Encoding::PgfBundle;
        format
    }

    /// Select the text policy for PGF source or a PGF bundle.
    pub const fn pgf_text(mut self, text: PgfText) -> Self {
        self.pgf_text = Some(text);
        self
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

    /// Associate the painted page with its logical document structure.
    pub const fn tagged(mut self, tagged: bool) -> Self {
        self.tagged = Some(tagged);
        self
    }

    /// Supply author metadata for PDF publication.
    pub fn metadata(mut self, metadata: DocumentMetadata) -> Self {
        self.metadata = Some(std::sync::Arc::new(metadata));
        self
    }

    /// Give named SVG declarations stable external anchors and preserve their
    /// original names in the data-lichtung-name attribute.
    pub const fn emit_element_ids(mut self, emit: bool) -> Self {
        self.emit_element_ids = Some(emit);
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
        self.suffixes()[0]
    }

    pub(super) const fn suffixes(&self) -> &'static [&'static str] {
        match self.encoding {
            Encoding::Jpeg(_) => &[".jpeg", ".jpg"],
            Encoding::Webp(_) => &[".webp"],
            Encoding::Tiff(_) => &[".tiff", ".tif"],
            Encoding::Svg => &[".svg"],
            Encoding::Html => &[".html", ".htm"],
            Encoding::Svgz => &[".svgz", ".svg.gz"],
            Encoding::Rgba => &[".rgba", ".raw"],
            Encoding::Pgf => &[".pgf"],
            Encoding::PgfBundle => &[".zip"],
            Encoding::Pdf => &[".pdf"],
            Encoding::Pictex(..) => &[".tex"],
            Encoding::Avif(_) => &[".avif"],
            Encoding::Jp2(_) => &[".jp2"],
            Encoding::Ps => &[".ps"],
            Encoding::Eps => &[".eps"],
            Encoding::Gif => &[".gif"],
            Encoding::Emf(_) => &[".emf"],
            Encoding::Wmf(..) => &[".wmf"],
            Encoding::Pict => &[".pict"],
            Encoding::Png => &[".png"],
            Encoding::Bmp(_) => &[".bmp"],
            Encoding::Ppm(_) => &[".ppm"],
            Encoding::Psd(_) => &[".psd"],
            Encoding::Sgi(_) => &[".sgi"],
        }
    }

    /// HTTP Content-Encoding for the complete bytes, if applicable.
    pub const fn content_encoding(&self) -> Option<&'static str> {
        match self.encoding {
            Encoding::Svgz => Some("gzip"),
            _ => None,
        }
    }

    /// Internet media type of the resulting complete byte stream.
    pub const fn mime_type(&self) -> &'static str {
        match self.encoding {
            Encoding::Html => "text/html",
            Encoding::Svg | Encoding::Svgz => "image/svg+xml",
            Encoding::Rgba => "application/octet-stream",
            Encoding::Pgf | Encoding::Pictex(..) => "application/x-tex",
            Encoding::PgfBundle => "application/zip",
            Encoding::Pdf => "application/pdf",
            Encoding::Avif(_) => "image/avif",
            Encoding::Jp2(_) => "image/jp2",
            Encoding::Ps | Encoding::Eps => "application/postscript",
            Encoding::Gif => "image/gif",
            Encoding::Emf(_) => "image/emf",
            Encoding::Wmf(..) => "image/wmf",
            Encoding::Pict => "image/x-pict",
            Encoding::Png => "image/png",
            Encoding::Jpeg(_) => "image/jpeg",
            Encoding::Tiff(_) => "image/tiff",
            Encoding::Webp(_) => "image/webp",
            Encoding::Bmp(_) => "image/bmp",
            Encoding::Ppm(_) => "image/x-portable-pixmap",
            Encoding::Psd(_) => "image/vnd.adobe.photoshop",
            Encoding::Sgi(_) => "image/sgi",
        }
    }

    fn validate_vector_options(&self, vector: bool) -> Result<()> {
        if self.pgf_text.is_some() && !matches!(self.encoding, Encoding::Pgf | Encoding::PgfBundle)
        {
            return Err(Error::Data("pgf_text requires PGF or a PGF bundle".into()));
        }
        if self.print_text.is_some() && !matches!(self.encoding, Encoding::Ps | Encoding::Eps) {
            return Err(Error::Data("print_text requires PS or EPS".into()));
        }
        if self.text.is_some() && self.encoding != Encoding::Pdf {
            return Err(Error::Data("text requires PDF".into()));
        }
        if self.tagged.is_some() && self.encoding != Encoding::Pdf {
            return Err(Error::Data("tagged requires PDF".into()));
        }
        if let Some(metadata) = &self.metadata {
            if self.encoding != Encoding::Pdf {
                return Err(Error::Data("metadata requires PDF".into()));
            }
            metadata.validate()?;
        }
        let svg = matches!(self.encoding, Encoding::Svg | Encoding::Svgz);
        if matches!(self.encoding, Encoding::Wmf(_, 0)) {
            return Err(Error::Data(
                "WMF units_per_inch must be in 1..=65535".into(),
            ));
        }
        if !vector && (self.graphics.is_some() || self.raster_dpi.is_some()) {
            return Err(Error::Data(
                "graphics and raster_dpi require a vector device".into(),
            ));
        }
        if self.emit_element_ids.is_some() && !svg {
            return Err(Error::Data("emit_element_ids requires SVG or SVGZ".into()));
        }
        if self.preserve_text.is_some() && !svg {
            return Err(Error::Data("preserve_text requires SVG or SVGZ".into()));
        }
        Ok(())
    }

    /// Validate compatibility of the options with the chosen native device.
    pub fn validate(&self) -> Result<()> {
        self.validate_images()?;
        if let Some(gif) = &self.gif {
            gif.validate(self.matte)?;
        }
        let vector = self.encoding.is_vector();
        self.validate_vector_options(vector)?;
        if let Some(level) = self.compression_level {
            if self.encoding != Encoding::Svgz || level > 9 {
                return Err(Error::Data(
                    "compression_level requires SVGZ and an integer in 0..=9".into(),
                ));
            }
        }
        if matches!(
            self.encoding,
            Encoding::Webp(Webp {
                lossless: true,
                quality: Some(_)
            })
        ) {
            return Err(Error::Data("lossless WebP conflicts with quality".into()));
        }
        if self.matte.is_some() && matches!(self.encoding, Encoding::Tiff(_) | Encoding::Webp(_)) {
            return Err(Error::Data(
                "TIFF and WebP preserve alpha and do not accept matte".into(),
            ));
        }
        if self.compression.is_some() && self.encoding != Encoding::Png {
            return Err(Error::Data("PNG compression requires Format::png()".into()));
        }
        if let Some(sizing) = self.sizing {
            if vector || matches!(self.encoding, Encoding::Pictex(..)) {
                return Err(Error::Data("sizing requires a raster device".into()));
            }
            if let PngSizing::Dpi(dpi) = sizing {
                match self.encoding {
                    Encoding::Gif | Encoding::Rgba | Encoding::Sgi(_) | Encoding::Ppm(_) => {
                        return Err(Error::Data(
                            "RGBA, PPM and SGI cannot store physical DPI; use scale or dimensions"
                                .into(),
                        ))
                    }
                    Encoding::Jp2(_) => {
                        return Err(Error::Data(
                            "JP2 cannot store physical DPI; use scale or dimensions".into(),
                        ))
                    }
                    Encoding::Avif(_) => {
                        self.avif_exif(dpi)?;
                    }
                    Encoding::Jpeg(_) | Encoding::Webp(_) | Encoding::Tiff(_) => {
                        super::raster::density::rational(dpi)?;
                    }
                    Encoding::Psd(_) => {
                        super::psd::density(dpi)?;
                    }
                    Encoding::Bmp(_) => {
                        super::raster::bmp::density(dpi)?;
                    }
                    _ => {}
                }
            }
            crate::render::svg_backend::validate_png_sizing(sizing)?;
        }
        if let Some(dpi) = self.raster_dpi {
            if self.graphics == Some(Graphics::VectorOnly) {
                return Err(Error::Data(
                    "graphics=vector_only conflicts with raster_dpi".into(),
                ));
            }
            if !dpi.is_finite() || dpi <= 0. {
                return Err(Error::Data("raster_dpi must be positive and finite".into()));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_single(&self) -> Result<()> {
        self.validate()?;
        if matches!(
            self.encoding,
            Encoding::Avif(Avif {
                primary: Some(_),
                ..
            })
        ) {
            return Err(Error::Data("AVIF collection options require Pages".into()));
        }
        Ok(())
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
