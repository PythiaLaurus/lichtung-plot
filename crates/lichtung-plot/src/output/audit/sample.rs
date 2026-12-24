//! Whole-page contrast bounds from a single rasterization of the frozen scene.

use crate::errors::OperationPhase;
use crate::layout::{RootSize, SizeUnit};
use crate::output::{PixelOptions, PngSizing};
use crate::theme::contrast::{contrast, linear_channel, luminance};
use crate::{operation, Output, Result};

use super::{local, PublicationCoverage, PublicationFinding, PublicationSpec};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Summary {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) non_opaque: usize,
    pub(super) max_contrast: Option<f64>,
}

pub(super) fn dimensions(size: RootSize, spec: PublicationSpec) -> Result<Option<(u32, u32)>> {
    if let Some(dpi) = spec.get_dpi() {
        let (width, unit) = match spec.authored_inches() {
            Some(inches) => (inches, SizeUnit::Inch),
            None => (spec.width_mm(), SizeUnit::Millimeter),
        };
        size.raster_dimensions_at_width(width, unit, dpi).map(Some)
    } else if let Some(width) = spec.get_raster_width_px() {
        size.raster_dimensions(PngSizing::Width(width)).map(Some)
    } else {
        Ok(None)
    }
}

pub(super) fn inspect(
    output: &Output,
    spec: PublicationSpec,
    local_scene: &local::Scene,
    findings: &mut Vec<PublicationFinding>,
) -> Result<(Option<Summary>, [PublicationCoverage; 3])> {
    let scene = output.scene();
    let mut options = PixelOptions::default().transparent(spec.get_transparent());
    if let Some(matte) = spec.get_matte() {
        options = options.matte(matte);
    }
    // Supply exact dimensions to the existing target validator. Calling the
    // public pixel API here would install a separate operation scope.
    let Some(dimensions) = dimensions(scene.size(), spec)? else {
        return Ok((None, local::review(local_scene, None, spec, findings)?));
    };
    operation::phase(OperationPhase::Write)?;
    let pixels = scene.pixels(&options, Some(dimensions))?;
    operation::phase(OperationPhase::Check)?;
    let mut stats = PixelStats::default();
    for block in pixels.as_bytes().as_chunks::<4>().0.chunks(4096) {
        operation::checkpoint()?;
        stats.observe(block);
    }
    let local = local::review(local_scene, Some(&pixels), spec, findings)?;
    Ok((Some(stats.summary(pixels.width(), pixels.height())), local))
}

#[derive(Default)]
pub(super) struct PixelStats {
    non_opaque: usize,
    range: Option<(f64, f64)>,
}

impl PixelStats {
    pub(super) fn observe(&mut self, pixels: &[[u8; 4]]) {
        for &[r, g, b, a] in pixels {
            if a < 255 {
                self.non_opaque += 1;
            } else if self.non_opaque == 0 {
                let y = luminance([linear_channel(r), linear_channel(g), linear_channel(b)]);
                let (min, max) = self.range.get_or_insert((y, y));
                *min = min.min(y);
                *max = max.max(y);
            }
        }
    }

    pub(super) fn summary(&self, width: u32, height: u32) -> Summary {
        Summary {
            width,
            height,
            non_opaque: self.non_opaque,
            max_contrast: self
                .range
                .filter(|_| self.non_opaque == 0)
                .map(|(min, max)| contrast(min, max)),
        }
    }
}
