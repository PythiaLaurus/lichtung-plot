//! Adobe Photoshop file format v1. The merged preview uses a white matte;
//! pixel layers retain straight color and a separate transparency channel.
#[cfg(test)]
mod tests;
mod writer;

use super::{
    format::{Psd, PsdLayers},
    Format, PngSizing, PsdCompression,
};
use crate::{
    composition::FrozenBase,
    operation,
    render::{
        raster::{
            self,
            layers::{self, Content, Layer},
        },
        svg_backend::prepare_raster,
    },
    Error, Output, Result,
};
use resvg::tiny_skia::{IntRect, IntSize};
use std::sync::Arc;

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "checked positive 16.16 fixed point"
)]
pub(super) fn density(dpi: f64) -> Result<u32> {
    let fixed = (dpi * 65536.).round();
    if !(1.0..=f64::from(u32::MAX)).contains(&fixed) {
        return Err(Error::Data(
            "PSD resolution must fit positive 16.16 DPI".into(),
        ));
    }
    Ok(fixed as u32)
}

pub(super) fn encode(output: &Output, format: &Format, settings: Psd) -> Result<Arc<[u8]>> {
    let scene = output.scene();
    let frame = format.region.resolve(scene)?;
    let options = format.pixel_options(PngSizing::Source);
    let sizing = options.sizing.unwrap_or(PngSizing::Source);
    let (width, height) = frame.size.raster_dimensions(sizing)?;
    if !(1..=30_000).contains(&width) || !(1..=30_000).contains(&height) {
        return Err(Error::Render(
            "PSD v1 dimensions must be 1..=30000 pixels".into(),
        ));
    }
    let size = IntSize::from_wh(width, height).expect("positive PSD size");
    let viewport = IntRect::from_xywh(0, 0, width, height).expect("PSD viewport");
    let dpi = match sizing {
        PngSizing::Dpi(value) => Some(density(value)?),
        _ => None,
    };
    let native = settings.layers == PsdLayers::Native;
    if native
        && scene.composition().is_some_and(|plan| {
            matches!(plan.base, FrozenBase::Image(_)) && plan.placements.is_empty()
        })
    {
        return Err(Error::Data(
            "flat image has no native layers; use merged PSD".into(),
        ));
    }
    if settings.compression == PsdCompression::None {
        let planes = if native { 4 } else { 8 };
        writer::check_size((width as usize * height as usize).saturating_mul(planes))?;
    }
    operation::checkpoint()?;
    let anchors = crate::render::svg_backend::ids::Anchors::default();
    let policy = crate::render::svg_backend::ReplayPolicy {
        ids: native.then_some(&anchors),
        ..crate::render::svg_backend::ReplayPolicy::new(true)
    };
    let outlined = scene.publication_svg(frame, policy, format.transparent, None, None, None)?;
    let mut fields = std::collections::HashMap::new();
    scene.collect_inline_fields("", &mut fields);
    let (raster, transform, css) = prepare_raster(&outlined, frame.size, size, &fields)?;
    if !native {
        let merged = raster::render_with_css_transform(&raster, transform, css, size, &options)?;
        return writer::document(viewport, &merged, &[], settings.compression, dpi);
    }

    let mut layers = layers::sample(&raster, viewport, transform, css)?;
    if layers.is_empty() {
        return Err(Error::Data(
            "no native layers in this frame; use merged PSD".into(),
        ));
    }
    if let Some(color) = options.matte {
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(width as usize * height as usize * 4)
            .map_err(|error| Error::Render(format!("PSD matte: {error}").into()))?;
        let row = [color.red(), color.green(), color.blue(), 255].repeat(width as usize);
        for _ in 0..height {
            operation::checkpoint()?;
            rgba.extend_from_slice(&row);
        }
        layers.insert(
            0,
            Layer {
                name: "Matte".into(),
                rect: viewport,
                content: Content::Pixels(rgba),
            },
        );
    }
    let merged = layers::composite(&layers, viewport)?;
    writer::document(viewport, &merged, &layers, settings.compression, dpi)
}
