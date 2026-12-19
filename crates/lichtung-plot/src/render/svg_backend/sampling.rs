//! A device-local rendition of each deferred image. Counting and writing
//! share the same PNG, even through recursive native SVG fragment replay.
use std::{cell::RefCell, collections::HashMap, sync::Arc};

use crate::{
    coordinates::Affine2D, layout::RootSize, render::pixel_field::FrozenPixelImage,
    spec::PngSizing, Error, Result,
};

pub(super) struct Field {
    pub id: usize,
    pub source: Arc<FrozenPixelImage>,
    pub size: (f64, f64),
    pub transform: Option<Affine2D>,
    pub view: (f64, f64),
}

// Frozen replacement records outlive the entire publication. A record can
// occur at multiple physical sizes in the same composition.
type Key = (*const Field, u32, u32);

pub(crate) struct SvgSampling {
    dpi: f64,
    images: RefCell<HashMap<Key, Arc<str>>>,
}

impl SvgSampling {
    pub(crate) fn new(dpi: f64) -> Self {
        Self {
            dpi,
            images: RefCell::default(),
        }
    }

    pub(super) fn sample(&self, field: &Field, scale: (f64, f64)) -> Result<Arc<str>> {
        crate::operation::checkpoint()?;
        let sx = scale.0 * field.view.0;
        let sy = scale.1 * field.view.1;
        let [a, b, c, d, _, _] = field.transform.unwrap_or_else(Affine2D::identity).coeffs();
        // Measure each local basis vector on the final page, not the
        // axis-aligned envelope of a rotated image.
        let (local_width, local_height) = field.size;
        let size = RootSize::css(
            local_width * (a * sx).hypot(b * sy),
            local_height * (c * sx).hypot(d * sy),
        );
        let (width, height) = size.raster_dimensions(PngSizing::Dpi(self.dpi))?;
        let (width, height) = (width.max(1), height.max(1));
        let key = (std::ptr::from_ref(field), width, height);
        if let Some(uri) = self.images.borrow().get(&key) {
            return Ok(uri.clone());
        }
        let uri: Arc<str> = field
            .source
            .bake_png_data_uri(width as usize, height as usize, local_width, local_height)?
            .into();
        let mut images = self.images.borrow_mut();
        images
            .try_reserve(1)
            .map_err(|e| Error::Render(format!("SVG raster_dpi image cache: {e}").into()))?;
        images.insert(key, uri.clone());
        Ok(uri)
    }
}
