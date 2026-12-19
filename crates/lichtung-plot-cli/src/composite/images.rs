//! Codec and metadata arguments that belong to AVIF and JPEG 2000.
use std::{fs, path::PathBuf};

use lichtung_plot::output::{AvifChroma, AvifOptions, Format, Jp2Options};

use super::{flag, once, usage, Arguments, Result};

#[derive(Default)]
pub(super) struct ImageSettings {
    speed: Option<u8>,
    chroma: Option<AvifChroma>,
    limited_range: bool,
    pasp: Option<(u32, u32)>,
    exif: Option<PathBuf>,
    xmp: Option<PathBuf>,
    icc: Option<PathBuf>,
    opaque: bool,
    ratio: Option<f32>,
}

impl ImageSettings {
    pub(super) fn option(&mut self, option: &str, args: &mut Arguments) -> Result<bool> {
        match option {
            "--avif-speed" => once(&mut self.speed, args.value(option)?, option)?,
            "--avif-chroma" => once(&mut self.chroma, args.value(option)?, option)?,
            "--avif-limited-range" => flag(&mut self.limited_range, option)?,
            "--avif-pasp" => once(
                &mut self.pasp,
                (args.value(option)?, args.value(option)?),
                option,
            )?,
            "--avif-exif" => once(&mut self.exif, args.path(option)?, option)?,
            "--avif-xmp" => once(&mut self.xmp, args.path(option)?, option)?,
            "--icc" => once(&mut self.icc, args.path(option)?, option)?,
            "--no-alpha" => flag(&mut self.opaque, option)?,
            "--jp2-ratio" => once(&mut self.ratio, args.value(option)?, option)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(super) fn format(
        &self,
        suffix: &str,
        quality: Option<u32>,
        lossless: bool,
    ) -> Result<Option<Format>> {
        if suffix != ".avif"
            && (self.speed.is_some()
                || self.chroma.is_some()
                || self.limited_range
                || self.pasp.is_some()
                || self.exif.is_some()
                || self.xmp.is_some())
        {
            return Err(usage("--avif options require AVIF output"));
        }
        if suffix != ".jp2" && self.ratio.is_some() {
            return Err(usage("--jp2-ratio requires JP2 output"));
        }
        match suffix {
            ".jp2" => {
                if quality.is_some() || (lossless && self.ratio.is_some()) {
                    return Err(usage(
                        "JP2 accepts either --lossless or --jp2-ratio, without --quality",
                    ));
                }
                let mut options = match self.ratio {
                    Some(value) => Jp2Options::lossy_ratio(value)?,
                    None => Jp2Options::lossless(),
                }
                .alpha(!self.opaque);
                if let Some(path) = &self.icc {
                    options = options.icc(fs::read(path)?);
                }
                Ok(Some(options.into()))
            }
            ".avif" => {
                let mut options = AvifOptions::default()
                    .lossless(lossless)
                    .alpha(!self.opaque)
                    .full_range(!self.limited_range);
                if let Some(value) = quality {
                    options = options.quality(
                        u8::try_from(value).map_err(|_| usage("--quality must be in 0..=100"))?,
                    );
                }
                if let Some(value) = self.speed {
                    options = options.speed(value);
                }
                if let Some(value) = self.chroma {
                    options = options.chroma(value);
                }
                if let Some((h, v)) = self.pasp {
                    options = options.pasp(h, v);
                }
                if let Some(path) = &self.icc {
                    options = options.icc(fs::read(path)?);
                }
                if let Some(path) = &self.exif {
                    options = options.exif(fs::read(path)?);
                }
                if let Some(path) = &self.xmp {
                    options = options.xmp(fs::read_to_string(path)?);
                }
                Ok(Some(options.into()))
            }
            _ if self.icc.is_some() || self.opaque => {
                Err(usage("--icc and --no-alpha require AVIF or JP2 output"))
            }
            _ => Ok(None),
        }
    }
}
