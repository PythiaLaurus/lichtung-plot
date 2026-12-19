//! Flat-file composition with one independently addressed group per overlay.

use std::{io::Write, path::PathBuf};

use lichtung_plot::{
    composition::{
        ComposeOptions, Composite, ImageAsset, ImageRendering, ObjectFit, ObjectPosition, Placement,
    },
    layout::{Anchor, PlacePoint, Rect},
    output::{Format, Graphics, PngCompression, PngSizing},
};

use super::{
    args::{flag, once, Arguments},
    context, usage, Result,
};

const HELP: &str = "\
Usage: lichtung-plot composite BASE --overlay FILE [PLACEMENT OPTIONS] ... -o OUT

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
  -o, --output PATH         Required .svg, .pdf or .png destination
  --expand-canvas          Expand for actual visible overlay ink
  --preserve-text          SVG text instead of outlines
  --graphics MODE          mixed or vector_only for SVG and PDF
  --raster-dpi DPI         Local sampling density for mixed graphics
  --dpi DPI | --scale FACTOR | --output-width PX | --output-height PX
                            Exclusive PNG size options; default is 1x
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
struct Publication {
    destination: Option<PathBuf>,
    sizing: Option<PngSizing>,
    compression: Option<PngCompression>,
    preserve_text: bool,
    graphics: Option<Graphics>,
    raster_dpi: Option<f64>,
    expand_canvas: bool,
}

impl Publication {
    fn option(&mut self, option: &str, args: &mut Arguments) -> Result<bool> {
        match option {
            "-o" | "--output" => once(&mut self.destination, args.path(option)?, option)?,
            "--expand-canvas" => flag(&mut self.expand_canvas, option)?,
            "--preserve-text" => flag(&mut self.preserve_text, option)?,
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
            "--png-compression" => once(&mut self.compression, args.value(option)?, option)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn finish(self) -> Result<(PathBuf, Format, ComposeOptions)> {
        let destination = self
            .destination
            .ok_or_else(|| usage("composite requires -o OUT"))?;
        let mut format = Format::from_path(&destination)?;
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
        if self.preserve_text {
            format = format.preserve_text(true);
        }
        format.validate()?;
        Ok((
            destination,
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
