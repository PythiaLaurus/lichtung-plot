//! Whole-page contrast bounds from a single rasterization of the frozen scene.

use crate::errors::OperationPhase;
use crate::layout::SizeUnit;
use crate::output::{PixelOptions, PngSizing};
use crate::theme::contrast::{contrast, linear_channel, luminance};
use crate::{operation, Output, Result};

use super::PublicationSpec;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Summary {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) non_opaque: usize,
    pub(super) max_contrast: Option<f64>,
}

pub(super) fn inspect(output: &Output, spec: PublicationSpec) -> Result<Option<Summary>> {
    let scene = output.scene();
    let mut options = PixelOptions::default().transparent(spec.get_transparent());
    if let Some(matte) = spec.get_matte() {
        options = options.matte(matte);
    }
    // Supply exact dimensions to the existing target validator. Calling the
    // public pixel API here would install a separate operation scope.
    let dimensions = if let Some(dpi) = spec.get_dpi() {
        let (width, unit) = match spec.authored_inches() {
            Some(inches) => (inches, SizeUnit::Inch),
            None => (spec.width_mm(), SizeUnit::Millimeter),
        };
        Some(scene.size().raster_dimensions_at_width(width, unit, dpi)?)
    } else if let Some(width) = spec.get_raster_width_px() {
        options = options.sizing(PngSizing::Width(width));
        None
    } else {
        return Ok(None);
    };
    operation::phase(OperationPhase::Write)?;
    let pixels = scene.pixels(&options, dimensions)?;
    operation::phase(OperationPhase::Check)?;
    let mut non_opaque = 0;
    let mut min = 1.0_f64;
    let mut max = 0.0_f64;
    for block in pixels.as_bytes().chunks(4096 * 4) {
        operation::checkpoint()?;
        for &[r, g, b, a] in block.as_chunks::<4>().0 {
            if a < 255 {
                non_opaque += 1;
            } else if non_opaque == 0 {
                let y = luminance([linear_channel(r), linear_channel(g), linear_channel(b)]);
                min = min.min(y);
                max = max.max(y);
            }
        }
    }
    Ok(Some(Summary {
        width: pixels.width(),
        height: pixels.height(),
        non_opaque,
        max_contrast: (non_opaque == 0).then(|| contrast(min, max)),
    }))
}
