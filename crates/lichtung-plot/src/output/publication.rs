//! The common single-image publication lifecycle.

use std::{io::Write, path::Path, sync::Arc};

use crate::{
    composition::Composite,
    errors::OperationPhase,
    operation::{self, OperationOptions},
    render::svg_backend::{ids::Anchors, ReplayPolicy},
    Canvas, Output, Plot, Result,
};

use super::{
    device::{self, Job},
    format::Encoding,
    value::complete_suffix,
    Format, Pages, PixelBuffer, PixelOptions, PixelTarget, PngOptions, PngSizing, Publication,
    PublicationDevice,
};

pub(crate) trait Source {
    fn frozen(&self) -> Result<Output>;
    fn png_default(&self) -> PngSizing {
        PngOptions::default().sizing
    }
}

impl<K: crate::kind::Marker> Source for Plot<K> {
    fn frozen(&self) -> Result<Output> {
        self.freeze()
    }
}
impl Source for crate::Faceted {
    fn frozen(&self) -> Result<Output> {
        self.canvas.freeze()
    }
}
impl Source for Canvas {
    fn frozen(&self) -> Result<Output> {
        self.freeze()
    }
}
impl Source for crate::recipe::RecipeFigure {
    fn frozen(&self) -> Result<Output> {
        self.freeze()
    }
}
impl Source for Output {
    fn frozen(&self) -> Result<Output> {
        Ok(self.clone())
    }
}
impl Source for Composite {
    fn frozen(&self) -> Result<Output> {
        Ok(self.output().clone())
    }
    fn png_default(&self) -> PngSizing {
        self.default_png_sizing()
    }
}

fn encode_svg(output: &Output, format: &Format) -> Result<Arc<[u8]>> {
    let scene = output.scene();
    let frame = format.region.resolve(scene)?;
    if format.graphics == Some(super::Graphics::VectorOnly) {
        super::page::validate_vector(output, frame, format.encoding)
            .map_err(|e| e.with_prefix("SVG page 1"))?;
    }
    let anchors = Anchors::default();
    let svg = ReplayPolicy {
        ids: format.emit_element_ids.unwrap_or(false).then_some(&anchors),
        ..ReplayPolicy::new(!format.retains_text())
    };
    let bytes = scene.publication_svg(
        frame,
        svg,
        format.transparent,
        format.matte,
        None,
        format.local_dpi(),
    )?;
    let bytes = crate::render::svg_backend::description::describe(bytes, output.accessibility())?;
    if format.encoding == Encoding::Html {
        super::html::document(&bytes, output)
    } else if format.encoding == Encoding::Svgz {
        svgz::encode(&bytes, format.compression_level)
    } else {
        Ok(bytes)
    }
}

pub(super) fn encode(output: &Output, format: &Format, default: PngSizing) -> Result<Arc<[u8]>> {
    operation::phase(OperationPhase::Write)?;
    let scene = output.scene();
    match format.encoding {
        Encoding::Emf(_) | Encoding::Wmf(..) => super::metafile::encode(output, format),
        Encoding::Pict => {
            super::pict::encode(output, format).map_err(|e| e.with_prefix("PICT page 1"))
        }
        Encoding::Ps | Encoding::Eps => {
            super::postscript::encode(std::slice::from_ref(output), format)
        }
        Encoding::Pictex(mode, _) => {
            super::pictex::encode(std::slice::from_ref(output), format, mode)
        }
        Encoding::Pgf | Encoding::PgfBundle => {
            super::pgf::encode(output, format).map_err(|error| error.with_prefix("PGF page 1"))
        }
        Encoding::Pdf => super::pdf::encode(std::slice::from_ref(output), format, &[]),
        Encoding::Html | Encoding::Svg | Encoding::Svgz => encode_svg(output, format),
        Encoding::Rgba => {
            let pixels = scene.pixels(&format.pixel_options(PngSizing::Source), None)?;
            operation::checkpoint()?;
            Ok(Arc::from(pixels.as_bytes()))
        }
        Encoding::Gif => Ok(super::raster::gif::encode(
            &scene.pixels_checked(
                &format.pixel_options(default),
                None,
                super::raster::gif::dimensions,
            )?,
            format
                .gif
                .as_deref()
                .unwrap_or(&super::format::Gif::default()),
        )?
        .into()),
        Encoding::Jpeg(quality) => {
            let options = format
                .pixel_options(default)
                .pixel_format(super::PixelFormat::Rgb8);
            Ok(super::raster::jpeg::encode(
                &scene.pixels_checked(&options, None, |w, h| {
                    super::raster::jpeg::dimensions(w, h).map(|_| ())
                })?,
                quality,
            )?
            .into())
        }
        Encoding::Webp(options) => Ok(super::raster::webp::encode(
            &scene.pixels_checked(
                &format.pixel_options(default),
                None,
                super::raster::webp::dimensions,
            )?,
            options,
        )?
        .into()),
        Encoding::Tiff(mode) => {
            Ok(super::raster::tiff::encode([(output, default)], format, mode)?.into())
        }
        Encoding::Avif(_) => {
            let pixels = scene.pixels(&format.pixel_options(PngSizing::Source), None)?;
            super::raster::images::avif(&[pixels], format, super::raster::images::Mode::Still)
        }
        Encoding::Jp2(_) => super::raster::images::jp2(output, format),
        Encoding::Psd(settings) => {
            super::psd::encode(output, format, settings).map_err(|e| e.with_prefix("PSD page 1"))
        }
        Encoding::Bmp(depth) => Ok(super::raster::bmp::encode(
            &scene.pixels(&format.pixel_options(PngSizing::Source), None)?,
            depth,
        )?
        .into()),
        Encoding::Ppm(ppm) => {
            let options = format
                .pixel_options(PngSizing::Source)
                .pixel_format(super::PixelFormat::Rgb8);
            Ok(super::raster::ppm::encode(&scene.pixels(&options, None)?, ppm)?.into())
        }
        Encoding::Sgi(compression) => Ok(super::raster::sgi::encode(
            &scene.pixels(&format.pixel_options(PngSizing::Source), None)?,
            compression,
        )?
        .into()),
        Encoding::Png => Ok(scene
            .encode_png(
                &format.pixel_options(default),
                format.png_options(default).compression,
            )?
            .into()),
    }
}

pub(crate) fn save_inner(
    source: &impl Source,
    path: impl AsRef<Path>,
    format: &Format,
) -> Result<Output> {
    format.validate_single()?;
    let output = source.frozen()?;
    let bytes = encode(&output, format, source.png_default())?;
    install(path, format.suffixes(), &bytes)?;
    Ok(output)
}

pub(super) fn install(path: impl AsRef<Path>, suffixes: &[&str], bytes: &[u8]) -> Result<()> {
    operation::checkpoint()?;
    let path = operation::external(|| complete_suffix(path.as_ref(), suffixes))?;
    crate::orchestrator::write_atomic(&path, bytes)
}

mod stream;
mod svgz;
pub use stream::unconfirmed_stream_write;
pub(super) use stream::with_stream;
pub(crate) use stream::write_stream;

macro_rules! image_terminal {
    ($name:ident,$with:ident,$options:ident,$out:ty) => {
        #[doc=concat!("Publish with the default `",stringify!($name),"` settings.")]
        pub fn $name(&self, path: impl AsRef<Path>) -> Result<$out> {
            self.save_with(path, Format::$name())
        }
        #[doc=concat!("Publish with explicit `",stringify!($options),"`.")]
        pub fn $with(&self, path: impl AsRef<Path>, options: super::$options) -> Result<$out> {
            self.save_with(path, options)
        }
    };
}

fn collection_required() -> crate::Error {
    crate::Error::Data("an archive requires a page or frame collection".into())
}

macro_rules! terminals {
    () => {
        /// Write a gzip-compressed outlined SVG and return the same frozen figure.
        pub fn svgz(&self, path: impl AsRef<Path>) -> Result<Output> {
            self.save_with(path, Format::svgz())
        }

        image_terminal!(gif, gif_with_options, GifOptions, Output);
        image_terminal!(jpeg, jpeg_with_options, JpegOptions, Output);
        image_terminal!(webp, webp_with_options, WebpOptions, Output);
        image_terminal!(tiff, tiff_with_options, TiffOptions, Output);
        /// Write a PostScript figure with outlined text.
        pub fn ps(&self, path: impl AsRef<Path>) -> Result<Output> {
            self.save_with(path, Format::ps())
        }

        /// Write a PostScript figure with explicit print options.
        pub fn ps_with_options(
            &self,
            path: impl AsRef<Path>,
            options: crate::output::PrintOptions,
        ) -> Result<Output> {
            self.save_with(path, options.ps())
        }

        /// Write a single-page EPS figure with outlined text.
        pub fn eps(&self, path: impl AsRef<Path>) -> Result<Output> {
            self.save_with(path, Format::eps())
        }

        /// Write a single-page EPS figure with explicit print options.
        pub fn eps_with_options(
            &self,
            path: impl AsRef<Path>,
            options: crate::output::PrintOptions,
        ) -> Result<Output> {
            self.save_with(path, options.eps())
        }

        /// Write a still AVIF and return the same frozen figure.
        pub fn avif(&self, path: impl AsRef<Path>) -> Result<Output> {
            self.save_with(path, Format::avif())
        }

        /// Write a still AVIF with explicit colour, sampling and metadata options.
        pub fn avif_with_options(
            &self,
            path: impl AsRef<Path>,
            options: super::AvifOptions,
        ) -> Result<Output> {
            self.save_with(path, options)
        }

        /// Publish a PGF picture with frozen glyph outlines.
        pub fn pgf(&self, path: impl AsRef<Path>) -> Result<Output> {
            self.save_with(path, Format::pgf())
        }

        /// Publish a PGF picture with explicit text and graphics options.
        pub fn pgf_with_options(
            &self,
            path: impl AsRef<Path>,
            options: super::PgfOptions,
        ) -> Result<Output> {
            self.save_with(path, options)
        }

        /// Publish a ZIP with the PGF picture and its relative resources.
        pub fn pgf_bundle(&self, path: impl AsRef<Path>) -> Result<Output> {
            self.save_with(path, Format::pgf_bundle())
        }

        /// Publish a PGF resource bundle with explicit text and graphics options.
        pub fn pgf_bundle_with_options(
            &self,
            path: impl AsRef<Path>,
            options: super::PgfOptions,
        ) -> Result<Output> {
            self.save_with(path, options.bundle())
        }

        /// Write an outlined PDF and return the same frozen figure.
        pub fn pdf(&self, path: impl AsRef<Path>) -> Result<Output> {
            self.save_with(path, Format::pdf())
        }

        /// Publish a PDF with explicit document and graphics options.
        pub fn pdf_with_options(
            &self,
            path: impl AsRef<Path>,
            options: super::PdfOptions,
        ) -> Result<Output> {
            self.save_with(path, options)
        }

        /// Publish one complete image atomically, according to the selected
        /// device. The returned Output is the complete immutable scene.
        pub fn save_with<'device>(
            &self,
            path: impl AsRef<Path>,
            format: impl Into<Publication<'device>>,
        ) -> Result<Output> {
            self.save_with_operation(path, format, &OperationOptions::default())
        }

        /// Publish a file under one operation, from preparation through install.
        pub fn save_with_operation<'device>(
            &self,
            path: impl AsRef<Path>,
            format: impl Into<Publication<'device>>,
            options: &OperationOptions,
        ) -> Result<Output> {
            let publication = format.into();
            operation::run(options, || match publication {
                Publication::Format(format) => save_inner(self, path, &format),
                Publication::Archive(_) => Err(collection_required()),
                Publication::Device(device) => {
                    let output = self.frozen()?;
                    let (bytes, suffix) = device::encoded(device, Job::Single(&output))?;
                    install(path, &[&suffix], &bytes)?;
                    Ok(output)
                }
            })
        }

        /// Encode a complete device artifact in immutable owned memory.
        pub fn encode<'device>(
            &self,
            format: impl Into<Publication<'device>>,
        ) -> Result<Arc<[u8]>> {
            self.encode_with_operation(format, &OperationOptions::default())
        }

        /// Encode in memory under this call's operation options.
        pub fn encode_with_operation<'device>(
            &self,
            format: impl Into<Publication<'device>>,
            options: &OperationOptions,
        ) -> Result<Arc<[u8]>> {
            let format = format.into();
            operation::run(options, || match format {
                Publication::Format(format) => {
                    format.validate_single()?;
                    encode(&self.frozen()?, &format, self.png_default())
                }
                Publication::Archive(_) => Err(collection_required()),
                Publication::Device(device) => {
                    device::encoded(device, Job::Single(&self.frozen()?)).map(|(bytes, _)| bytes)
                }
            })
        }

        /// Write one complete artifact at the writer's current position.
        /// A failed external write may report a confirmed prefix.
        pub fn write_to<'device>(
            &self,
            writer: &mut dyn Write,
            format: impl Into<Publication<'device>>,
        ) -> Result<Output> {
            self.write_to_with_operation(writer, format, &OperationOptions::default())
        }

        /// Write to a borrowed stream under one operation.
        pub fn write_to_with_operation<'device>(
            &self,
            writer: &mut dyn Write,
            format: impl Into<Publication<'device>>,
            options: &OperationOptions,
        ) -> Result<Output> {
            let format = format.into();
            operation::run(options, || match format {
                Publication::Format(format) => {
                    format.validate_single()?;
                    let output = self.frozen()?;
                    let bytes = encode(&output, &format, self.png_default())?;
                    write_stream(writer, &bytes)?;
                    Ok(output)
                }
                Publication::Archive(_) => Err(collection_required()),
                Publication::Device(device) => {
                    let output = self.frozen()?;
                    device::write(device, Job::Single(&output), writer)?;
                    Ok(output)
                }
            })
        }

        /// Draw on a device bound to a host-owned surface.
        pub fn draw_to(&self, device: &mut dyn PublicationDevice) -> crate::Result<Output> {
            self.draw_to_with_operation(device, &crate::operation::OperationOptions::default())
        }

        /// Draw under one cancellation scope.
        pub fn draw_to_with_operation(
            &self,
            device: &mut dyn PublicationDevice,
            options: &crate::operation::OperationOptions,
        ) -> crate::Result<Output> {
            operation::run(options, || {
                let output = self.frozen()?;
                device::draw(device, Job::Single(&output))?;
                Ok(output)
            })
        }

        /// Read source-sized, straight RGBA8 samples of the complete scene.
        pub fn pixels(&self) -> Result<PixelBuffer> {
            self.pixels_with_options(PixelOptions::default())
        }

        /// Read immutable samples with explicit sampling and representation.
        pub fn pixels_with_options(&self, options: PixelOptions) -> Result<PixelBuffer> {
            self.pixels_with_options_with_operation(options, &OperationOptions::default())
        }

        /// Read immutable samples using this call's operation options.
        pub fn pixels_with_options_with_operation(
            &self,
            options: PixelOptions,
            operation_options: &OperationOptions,
        ) -> Result<PixelBuffer> {
            operation::run(operation_options, || {
                let output = self.frozen()?;
                operation::phase(OperationPhase::Write)?;
                output.scene().pixels(&options, None)
            })
        }

        /// Fill the actual logical pixels of a caller-owned buffer.
        pub fn pixels_into(&self, target: PixelTarget<'_>) -> Result<()> {
            self.pixels_into_with_options(target, PixelOptions::default())
        }

        /// Fill a caller-owned target using the requested pixel options.
        pub fn pixels_into_with_options(
            &self,
            target: PixelTarget<'_>,
            options: PixelOptions,
        ) -> Result<()> {
            self.pixels_into_with_options_with_operation(
                target,
                options,
                &OperationOptions::default(),
            )
        }

        /// Fill a caller-owned target in one cancellable operation.
        pub fn pixels_into_with_options_with_operation(
            &self,
            target: PixelTarget<'_>,
            options: PixelOptions,
            operation_options: &OperationOptions,
        ) -> Result<()> {
            let options = options.for_target(&target)?;
            operation::run(operation_options, || {
                let output = self.frozen()?;
                operation::phase(OperationPhase::Write)?;
                let pixels = output.scene().pixels(&options, Some(target.dimensions()))?;
                target.copy(&pixels)
            })
        }
    };
}

impl<K: crate::kind::Marker> Plot<K> {
    terminals!();
}
impl crate::Faceted {
    terminals!();
}
impl Canvas {
    terminals!();
}
impl crate::recipe::RecipeFigure {
    terminals!();
}
impl Output {
    terminals!();
}
impl Composite {
    terminals!();
}

impl Pages {
    image_terminal!(tiff, tiff_with_options, TiffOptions, ());
    /// Write all occurrences as one PostScript document with outlined text.
    pub fn ps(&self, path: impl AsRef<Path>) -> Result<()> {
        self.save_with(path, Format::ps())
    }

    /// Write all occurrences as one PostScript document with explicit print options.
    pub fn ps_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::PrintOptions,
    ) -> Result<()> {
        self.save_with(path, options.ps())
    }

    /// Write an untimed AVIF collection in publication order.
    pub fn avif(&self, path: impl AsRef<Path>) -> Result<()> {
        self.save_with(path, Format::avif())
    }

    /// Write an untimed AVIF collection with a selected primary occurrence.
    pub fn avif_with_options(
        &self,
        path: impl AsRef<Path>,
        options: super::AvifCollectionOptions,
    ) -> Result<()> {
        self.save_with(path, options)
    }

    /// Write all occurrences as one outlined PDF document.
    pub fn pdf(&self, path: impl AsRef<Path>) -> Result<()> {
        self.save_with(path, Format::pdf())
    }

    /// Publish a PDF with explicit document and graphics options.
    pub fn pdf_with_options(
        &self,
        path: impl AsRef<Path>,
        options: super::PdfOptions,
    ) -> Result<()> {
        self.save_with(path, options)
    }

    fn document(&self, publication: Publication<'_>) -> Result<(Arc<[u8]>, String)> {
        match publication {
            Publication::Format(format) => {
                if format.encoding != Encoding::Pdf && !self.bookmarks().is_empty() {
                    return Err(crate::Error::Data(
                        format!("{} device does not support bookmarks", format.suffix()).into(),
                    ));
                }
                format.validate_pages()?;
                if let Encoding::Avif(settings) = format.encoding {
                    settings.primary(self.snapshots().len())?;
                }
                let pages = self.freeze()?;
                operation::phase(OperationPhase::Write)?;
                let bytes = if matches!(format.encoding, Encoding::Avif(_)) {
                    super::raster::images::collection(&pages, &format)?
                } else if format.encoding == Encoding::Ps {
                    super::postscript::encode(&pages, &format)?
                } else if let Encoding::Pictex(mode, _) = format.encoding {
                    super::pictex::encode(&pages, &format, mode)?
                } else if let Encoding::Tiff(mode) = format.encoding {
                    super::raster::tiff::encode(
                        pages.iter().zip(self.raster_defaults()),
                        &format,
                        mode,
                    )?
                    .into()
                } else {
                    super::pdf::encode(&pages, &format, self.bookmarks())?
                };
                Ok((bytes, format.suffix().into()))
            }
            Publication::Archive(options) => {
                self.check_images()?;
                options.format.validate_single()?;
                let outputs = self.freeze()?;
                let defaults = self.raster_defaults().collect::<Vec<_>>();
                let bytes = super::delivery::archive(&outputs, None, &options, Some(&defaults))?;
                Ok((bytes, ".zip".into()))
            }
            Publication::Device(device) => {
                device::encoded(device, Job::Document(&self.freeze()?, self.bookmarks()))
            }
        }
    }

    /// Encode all occurrences in a single session.
    pub fn encode<'device>(&self, device: impl Into<Publication<'device>>) -> Result<Arc<[u8]>> {
        self.encode_with_operation(device, &OperationOptions::default())
    }

    /// Encode all occurrences in a single session. Uses one cancellation scope for all pages.
    pub fn encode_with_operation<'device>(
        &self,
        device: impl Into<Publication<'device>>,
        options: &OperationOptions,
    ) -> Result<Arc<[u8]>> {
        operation::run(options, || {
            self.document(device.into()).map(|(bytes, _)| bytes)
        })
    }

    /// Write the entire document to a stream at its current position.
    pub fn write_to<'device>(
        &self,
        writer: &mut dyn Write,
        device: impl Into<Publication<'device>>,
    ) -> Result<()> {
        self.write_to_with_operation(writer, device, &OperationOptions::default())
    }

    /// Write the entire document to a stream at its current position. Uses one cancellation scope for all pages.
    pub fn write_to_with_operation<'device>(
        &self,
        writer: &mut dyn Write,
        device: impl Into<Publication<'device>>,
        options: &OperationOptions,
    ) -> Result<()> {
        operation::run(options, || match device.into() {
            Publication::Device(device) => device::write(
                device,
                Job::Document(&self.freeze()?, self.bookmarks()),
                writer,
            ),
            publication => write_stream(writer, &self.document(publication)?.0),
        })
    }

    /// Atomically install the complete document.
    pub fn save_with<'device>(
        &self,
        path: impl AsRef<Path>,
        device: impl Into<Publication<'device>>,
    ) -> Result<()> {
        self.save_with_operation(path, device, &OperationOptions::default())
    }

    /// Atomically install the complete document. Uses one cancellation scope for all pages.
    pub fn save_with_operation<'device>(
        &self,
        path: impl AsRef<Path>,
        device: impl Into<Publication<'device>>,
        options: &OperationOptions,
    ) -> Result<()> {
        operation::run(options, || self.save_document(path.as_ref(), device.into()))
    }

    pub(crate) fn save_document(&self, path: &Path, device: Publication<'_>) -> Result<()> {
        let aliases = match &device {
            Publication::Format(format) => Some(format.suffixes()),
            Publication::Archive(_) | Publication::Device(_) => None,
        };
        let (bytes, suffix) = self.document(device)?;
        install(path, aliases.unwrap_or(&[&suffix]), &bytes)
    }

    /// Draw on a host device that can advance pages.
    pub fn draw_to(&self, device: &mut dyn PublicationDevice) -> Result<()> {
        self.draw_to_with_operation(device, &OperationOptions::default())
    }

    /// Draw on a host device that can advance pages. Uses one cancellation scope for all pages.
    pub fn draw_to_with_operation(
        &self,
        device: &mut dyn PublicationDevice,
        options: &OperationOptions,
    ) -> Result<()> {
        operation::run(options, || {
            device::draw(device, Job::Document(&self.freeze()?, self.bookmarks()))
        })
    }
}
