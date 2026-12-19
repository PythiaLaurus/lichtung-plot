//! Flat-file composition with one independently addressed group per overlay.

use std::{io::Write, path::PathBuf};

use lichtung_plot::{
    composition::{
        ComposeOptions, Composite, ImageAsset, ImageRendering, ObjectFit, ObjectPosition, Placement,
    },
    layout::{Anchor, PlacePoint, Rect},
    output::{
        BmpOptions, Format, GifDither, GifOptions, GifPalette, Graphics, JpegOptions,
        PngCompression, PngSizing, PpmOptions, PpmTransfer, PsdCompression, PsdOptions,
        SgiCompression, SgiOptions, TiffCompression, TiffOptions, WebpOptions,
    },
    style::OpaqueColor,
};

use super::{
    args::{flag, once, Arguments},
    context, usage, Result,
};

mod images;

const HELP: &str = "\
Usage: lichtung-plot composite BASE --overlay FILE [PLACEMENT OPTIONS] ... -o OUT

BASE and each overlay must be local PNG or static SVG files. This command
writes one still image or a PGF bundle. For timed output use run with a frames recipe.
Every --overlay starts a separate ordered item. Supply exactly one of:
  --at X Y                  Point placement in original-base CSS pixels
  --box LEFT TOP WIDTH HEIGHT
                            Box placement in original-base CSS pixels
Point placement options:
  --anchor ANCHOR          top_left (default), center, bottom_right, etc.
  --overlay-width WIDTH    Requested CSS width
  --overlay-height HEIGHT  Requested CSS height
Box placement options:
  --fit FIT                contain (default), cover, fill, none, scale-down
  --position POSITION      center (default), keywords or CSS position
Image sampling:
  --image-rendering MODE   auto (default), crisp-edges

Whole-image options:
  -o, --output PATH         Required .svg, .svgz/.svg.gz, .html/.htm, .pdf, .pgf, .zip (PGF bundle), .tex, .ps, .eps, .pict, .png, .jpg/.jpeg,
                            .webp, .gif, .avif, .jp2, .tif/.tiff, .bmp, .emf, .wmf, .ppm, .psd, .sgi or .rgba/.raw
  --expand-canvas          Expand for actual visible overlay ink
  --preserve-text          SVG/SVGZ text instead of outlines
  --emit-element-ids       Identify named drawing groups in SVG/SVGZ
  --compression-level N    SVGZ gzip compression, 0 through 9
  --matte COLOR            Composite over opaque #RRGGBB; unavailable for TIFF and WebP
  --tagged                 Request PDF document structure
  --pictex-mode MODE       .tex: pure (default) or color_package; requires xcolor for RGB
  --text MODE              PDF, PS or EPS glyphs: outline (default) or embedded
                            PGF source or bundle: outline (default) or document
                            EMF and WMF: outline only
                            PiCTeX: document (default); visible image assets are unsupported
  --graphics MODE          mixed or vector_only for SVG, SVGZ, HTML, PGF, PGF bundles, PDF, PS, EPS, EMF, WMF and PICT
  --raster-dpi DPI         Positive local sampling density; conflicts with vector_only
  --dpi DPI | --scale FACTOR | --output-width PX | --output-height PX
                            Choose one raster size (default 1x); DPI for PNG, BMP, JPEG, TIFF, WebP, AVIF, PSD
  --gif-palette COLORS     auto, exact or a comma-separated list of #RRGGBB
  --gif-dither MODE        none or floyd_steinberg
  --gif-threshold N        Alpha below N becomes transparent (0 to 1)
  --gif-comment TEXT       One UTF-8 comment
  --quality N              JPEG/AVIF (75), WebP (80); 0 to 100
  --lossless               Lossless WebP, AVIF or JP2; excludes --quality
  --avif-speed N           Encoding speed: 0 to 10 (default 6)
  --avif-chroma MODE       444, 422, 420 or 400 (monochrome)
  --avif-limited-range     Use limited YUV range
  --avif-pasp H V          Horizontal and vertical pixel spacing
  --avif-exif FILE         Exif TIFF payload; excludes --dpi
  --avif-xmp FILE          UTF-8 XMP packet
  --jp2-ratio N            Lossy compression ratio greater than one
  --no-alpha               Require opaque AVIF or JP2
  --icc FILE               RGB profile for AVIF or JP2
  --tiff-compression MODE   none, deflate (default) or lzw
  --bmp-bit-depth BITS     24 or 32 (default based on transparency)
  --ppm-encoding MODE      p3 (plain) or p6 (binary, default)
  --ppm-maxval VALUE       Maximum sample value, 1 to 65535 (default 255)
  --ppm-transfer MODE      bt709 (default) or srgb
  --psd-layers MODE        merged (default) or native
  --psd-compression MODE   none or rle (default)
  --units-per-inch N       WMF logical units per inch (default 1440)
  --sgi-compression MODE   none (default) or rle
  --png-compression LEVEL  none, fast, balanced (default), high
";

enum Target {
    Point(PlacePoint),
    Box(Rect),
}

struct Overlay {
    path: PathBuf,
    target: Option<Target>,
    anchor: Option<Anchor>,
    width: Option<f64>,
    height: Option<f64>,
    fit: Option<ObjectFit>,
    position: Option<ObjectPosition>,
    rendering: Option<ImageRendering>,
}

impl Overlay {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            target: None,
            anchor: None,
            width: None,
            height: None,
            fit: None,
            position: None,
            rendering: None,
        }
    }

    fn option(&mut self, option: &str, args: &mut Arguments) -> Result<()> {
        match option {
            "--at" => {
                let point = PlacePoint::xy(args.value(option)?, args.value(option)?)?;
                once(&mut self.target, Target::Point(point), option)
            }
            "--box" => {
                let rect = Rect::new(
                    args.value(option)?,
                    args.value(option)?,
                    args.value(option)?,
                    args.value(option)?,
                )?;
                once(&mut self.target, Target::Box(rect), option)
            }
            "--anchor" => once(&mut self.anchor, args.value(option)?, option),
            "--overlay-width" => once(&mut self.width, args.value(option)?, option),
            "--overlay-height" => once(&mut self.height, args.value(option)?, option),
            "--fit" => once(&mut self.fit, args.value(option)?, option),
            "--position" => once(&mut self.position, args.value(option)?, option),
            "--image-rendering" => once(&mut self.rendering, args.value(option)?, option),
            _ => Err(usage(format!("unknown composite option {option:?}"))),
        }
    }

    fn validate(&self) -> Result<()> {
        match &self.target {
            None => {
                return Err(usage(format!(
                    "overlay {} requires --at or --box",
                    self.path.display()
                )))
            }
            Some(Target::Point(_)) if self.fit.is_some() || self.position.is_some() => {
                return Err(usage("--fit and --position require --box"));
            }
            Some(Target::Box(rect)) => {
                if self.anchor.is_some() || self.width.is_some() || self.height.is_some() {
                    return Err(usage("--anchor and overlay dimensions require --at"));
                }
                if rect.width() <= 0. || rect.height() <= 0. {
                    return Err(usage("--box requires positive width and height"));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn build(self) -> Result<Placement> {
        let asset = context(
            ImageAsset::from_path(&self.path),
            format!("reading overlay {}", self.path.display()),
        )?;
        let mut placement = match self.target.expect("validated target") {
            Target::Point(point) => Placement::at(asset, point)?,
            Target::Box(rect) => Placement::boxed(asset, rect)?,
        };
        if let Some(value) = self.anchor {
            placement = placement.anchor(value);
        }
        if let Some(value) = self.width {
            placement = placement.width(value);
        }
        if let Some(value) = self.height {
            placement = placement.height(value);
        }
        if let Some(value) = self.fit {
            placement = placement.fit(value);
        }
        if let Some(value) = self.position {
            placement = placement.position(value);
        }
        if let Some(value) = self.rendering {
            placement = placement.image_rendering(value);
        }
        placement.validate()?;
        Ok(placement)
    }
}

#[derive(Default)]
struct SvgSettings {
    preserve_text: bool,
    emit_element_ids: bool,
    compression_level: Option<u32>,
}

#[derive(Default)]
struct Publication {
    destination: Option<PathBuf>,
    sizing: Option<PngSizing>,
    quality: Option<u32>,
    images: images::ImageSettings,
    gif_palette: Option<GifPalette>,
    gif_dither: Option<GifDither>,
    gif_threshold: Option<f64>,
    gif_comment: Option<String>,
    lossless: bool,
    tiff_compression: Option<TiffCompression>,
    compression: Option<PngCompression>,
    bmp_bit_depth: Option<u32>,
    ppm_encoding: Option<String>,
    ppm_maxval: Option<u32>,
    ppm_transfer: Option<PpmTransfer>,
    sgi_compression: Option<SgiCompression>,
    units_per_inch: Option<u16>,
    psd_layers: Option<String>,
    psd_compression: Option<PsdCompression>,
    svg: SvgSettings,
    matte: Option<OpaqueColor>,
    tagged: bool,
    text: Option<String>,
    pictex_mode: Option<lichtung_plot::output::PictexMode>,
    graphics: Option<Graphics>,
    raster_dpi: Option<f64>,
    expand_canvas: bool,
}

impl Publication {
    fn option(&mut self, option: &str, args: &mut Arguments) -> Result<bool> {
        match option {
            "-o" | "--output" => once(&mut self.destination, args.path(option)?, option)?,
            "--expand-canvas" => flag(&mut self.expand_canvas, option)?,
            "--emit-element-ids" => flag(&mut self.svg.emit_element_ids, option)?,
            "--compression-level" => {
                once(&mut self.svg.compression_level, args.value(option)?, option)?;
            }
            "--preserve-text" => flag(&mut self.svg.preserve_text, option)?,
            "--matte" => once(
                &mut self.matte,
                OpaqueColor::hex(&args.text(option)?)?,
                option,
            )?,
            "--tagged" => flag(&mut self.tagged, option)?,
            "--pictex-mode" => once(&mut self.pictex_mode, args.value(option)?, option)?,
            "--text" => once(&mut self.text, args.value(option)?, option)?,
            "--graphics" => once(&mut self.graphics, args.value(option)?, option)?,
            "--raster-dpi" => once(&mut self.raster_dpi, args.value(option)?, option)?,
            "--dpi" => once(
                &mut self.sizing,
                PngSizing::Dpi(args.value(option)?),
                option,
            )?,
            "--scale" => once(
                &mut self.sizing,
                PngSizing::Scale(args.value(option)?),
                option,
            )?,
            "--output-width" => once(
                &mut self.sizing,
                PngSizing::Width(args.value(option)?),
                option,
            )?,
            "--output-height" => once(
                &mut self.sizing,
                PngSizing::Height(args.value(option)?),
                option,
            )?,
            "--bmp-bit-depth" => once(&mut self.bmp_bit_depth, args.value(option)?, option)?,
            "--ppm-encoding" => once(&mut self.ppm_encoding, args.value(option)?, option)?,
            "--ppm-maxval" => once(&mut self.ppm_maxval, args.value(option)?, option)?,
            "--ppm-transfer" => once(&mut self.ppm_transfer, args.value(option)?, option)?,
            "--quality" => once(&mut self.quality, args.value(option)?, option)?,
            "--gif-palette" => {
                let text = args.text(option)?;
                let palette = if text.starts_with('#') {
                    GifPalette::Supplied(
                        text.split(',')
                            .map(OpaqueColor::hex)
                            .collect::<lichtung_plot::Result<_>>()?,
                    )
                } else {
                    text.parse()?
                };
                once(&mut self.gif_palette, palette, option)?;
            }
            "--gif-dither" => once(&mut self.gif_dither, args.value(option)?, option)?,
            "--gif-threshold" => once(&mut self.gif_threshold, args.value(option)?, option)?,
            "--gif-comment" => once(&mut self.gif_comment, args.text(option)?, option)?,
            "--lossless" => flag(&mut self.lossless, option)?,
            "--tiff-compression" => once(&mut self.tiff_compression, args.value(option)?, option)?,
            "--psd-compression" => once(&mut self.psd_compression, args.value(option)?, option)?,
            "--psd-layers" => once(&mut self.psd_layers, args.text(option)?, option)?,
            "--units-per-inch" => once(&mut self.units_per_inch, args.value(option)?, option)?,
            "--sgi-compression" => once(&mut self.sgi_compression, args.value(option)?, option)?,
            "--png-compression" => once(&mut self.compression, args.value(option)?, option)?,
            _ => return self.images.option(option, args),
        }
        Ok(true)
    }

    fn gif(&self) -> Format {
        let mut options = GifOptions::default();
        if let Some(palette) = &self.gif_palette {
            options = options.palette(palette.clone());
        }
        if let Some(mode) = self.gif_dither {
            options = options.dither(mode);
        }
        if let Some(k) = self.gif_threshold {
            options = options.threshold(k);
        }
        if let Some(comment) = &self.gif_comment {
            options = options.comment(comment);
        }
        options.into()
    }

    fn validate_device_options(&self, format: &Format, ppm: bool) -> Result<()> {
        if self.pictex_mode.is_some() && format.suffix() != ".tex" {
            return Err(usage("--pictex-mode requires .tex output"));
        }
        for (present, suffix) in [
            (
                self.gif_palette.is_some()
                    || self.gif_dither.is_some()
                    || self.gif_threshold.is_some()
                    || self.gif_comment.is_some(),
                ".gif",
            ),
            (self.tiff_compression.is_some(), ".tiff"),
            (self.bmp_bit_depth.is_some(), ".bmp"),
            (ppm, ".ppm"),
            (self.sgi_compression.is_some(), ".sgi"),
            (self.units_per_inch.is_some(), ".wmf"),
            (
                self.psd_layers.is_some() || self.psd_compression.is_some(),
                ".psd",
            ),
        ] {
            if present && format.suffix() != suffix {
                return Err(usage(format!(
                    "--{} options require {suffix} output",
                    &suffix[1..]
                )));
            }
        }
        Ok(())
    }

    fn device(&self, destination: &std::path::Path) -> Result<Format> {
        let format = Format::from_path(destination)?;
        let ppm =
            self.ppm_encoding.is_some() || self.ppm_maxval.is_some() || self.ppm_transfer.is_some();
        self.validate_device_options(&format, ppm)?;
        if let Some(device) = self
            .images
            .format(format.suffix(), self.quality, self.lossless)?
        {
            return Ok(device);
        }
        if self.lossless && format.suffix() != ".webp" {
            return Err(usage("--lossless requires AVIF, WebP or JP2 output"));
        }
        if let Some(q) = self.quality {
            return match format.suffix() {
                ".jpeg" => Ok(JpegOptions::default().quality(q)?.into()),
                ".webp" => Ok(WebpOptions::default()
                    .lossless(self.lossless)
                    .quality(q)?
                    .into()),
                _ => Err(usage("--quality requires JPEG, WebP or AVIF output")),
            };
        }
        if self.lossless {
            return Ok(WebpOptions::default().lossless(true).into());
        }
        if format.suffix() == ".gif" {
            return Ok(self.gif());
        }
        if let Some(mode) = self.tiff_compression {
            return Ok(TiffOptions::default().compression(mode).into());
        }
        if let Some(bits) = self.bmp_bit_depth {
            return match bits {
                24 => Ok(BmpOptions::rgb24().into()),
                32 => Ok(BmpOptions::rgba32().into()),
                _ => Err(usage("--bmp-bit-depth requires 24 or 32")),
            };
        }
        if format.suffix() == ".psd" {
            let options = match self.psd_layers.as_deref() {
                None | Some("merged") => PsdOptions::merged(),
                Some("native") => PsdOptions::native_layers(),
                _ => return Err(usage("--psd-layers requires merged or native")),
            };
            return Ok(options
                .compression(self.psd_compression.unwrap_or_default())
                .into());
        }
        if let Some(mode) = self.pictex_mode {
            return Ok(lichtung_plot::output::PictexOptions::default()
                .mode(mode)
                .into());
        }
        if let Some(units) = self.units_per_inch {
            return Ok(lichtung_plot::output::WmfOptions::default()
                .units_per_inch(units)
                .into());
        }
        if let Some(compression) = self.sgi_compression {
            return Ok(SgiOptions::default().compression(compression).into());
        }
        if ppm {
            let mut options = match self.ppm_encoding.as_deref() {
                Some("p3") => PpmOptions::p3(),
                Some("p6") | None => PpmOptions::p6(),
                _ => return Err(usage("--ppm-encoding requires p3 or p6")),
            };
            if let Some(maxval) = self.ppm_maxval {
                options = options.maxval(maxval)?;
            }
            return Ok(options
                .transfer(self.ppm_transfer.unwrap_or_default())
                .into());
        }
        Ok(format)
    }

    fn finish(self) -> Result<(PathBuf, Format, ComposeOptions)> {
        let destination = self
            .destination
            .as_ref()
            .ok_or_else(|| usage("composite requires -o OUT"))?;
        let mut format = self.device(destination)?;
        if let Some(matte) = self.matte {
            format = format.matte(matte);
        }
        if self.tagged {
            format = format.tagged(true);
        }
        if let Some(text) = &self.text {
            format = match format.suffix() {
                ".emf" | ".wmf" => {
                    text.parse::<lichtung_plot::output::MetafileText>()?;
                    format
                }
                ".tex" => {
                    text.parse::<lichtung_plot::output::PictexText>()?;
                    format
                }
                ".pgf" | ".zip" => format.pgf_text(text.parse()?),
                ".ps" | ".eps" => format.print_text(text.parse()?),
                _ => format.text(text.parse()?),
            };
        }
        if let Some(graphics) = self.graphics {
            format = format.graphics(graphics);
        }
        if let Some(dpi) = self.raster_dpi {
            format = format.raster_dpi(dpi);
        }
        if let Some(sizing) = self.sizing {
            format = format.sizing(sizing);
        }
        if let Some(compression) = self.compression {
            format = format.compression(compression);
        }
        if self.svg.emit_element_ids {
            format = format.emit_element_ids(true);
        }
        if let Some(level) = self.svg.compression_level {
            format = format.compression_level(level);
        }
        if self.svg.preserve_text {
            format = format.preserve_text(true);
        }
        format.validate()?;
        Ok((
            destination.clone(),
            format,
            ComposeOptions {
                expand_canvas: self.expand_canvas,
            },
        ))
    }
}

pub(super) fn command(args: &mut Arguments, stdout: &mut dyn Write) -> Result<()> {
    if args.help()? {
        return Ok(stdout.write_all(HELP.as_bytes())?);
    }
    let base = args.path("composite BASE")?;
    let mut overlays = Vec::<Overlay>::new();
    let mut publication = Publication::default();
    while let Some(option) = args.next_word()? {
        if option == "--overlay" {
            overlays.push(Overlay::new(args.path(&option)?));
        } else if !publication.option(&option, args)? {
            let overlay = overlays
                .last_mut()
                .ok_or_else(|| usage(format!("{option} requires a preceding --overlay FILE")))?;
            overlay.option(&option, args)?;
        }
    }
    if overlays.is_empty() {
        return Err(usage("composite requires at least one --overlay FILE"));
    }
    for overlay in &overlays {
        overlay.validate()?;
    }
    let (destination, format, options) = publication.finish()?;
    let base = context(
        ImageAsset::from_path(&base),
        format!("reading base {}", base.display()),
    )?;
    let placements = overlays
        .into_iter()
        .map(Overlay::build)
        .collect::<Result<Vec<_>>>()?;
    let composed = Composite::with_options(base, placements, options)?;
    context(
        composed.save_with(&destination, format),
        format!("publishing {}", destination.display()),
    )?;
    Ok(())
}
