//! An immutable, already typeset graphic. Only the producer knows its baseline.

use super::ImageAsset;
use crate::layout::{kernel::nearest_spatial_quanta, Rect};
use crate::{Error, Result};

/// A fixed-size inline image with independent producer-supplied pen metrics.
/// All dimensions are CSS pixels. The asset is captured, never a path to reopen.
#[derive(Debug, Clone)]
pub struct FormulaBox {
    pub(crate) sizing: FormulaSizing,
    pub(crate) origin: Option<crate::data::DataSourceInfo>,
    asset: ImageAsset,
    advance: f64,
    ascent: f64,
    descent: f64,
    viewport: Rect,
}

/// Keep the producer's sizing request independently of the resulting rectangle.
#[derive(Debug, Clone, Copy)]
pub(crate) enum FormulaSizing {
    Intrinsic,
    Width,
    Height,
    Metrics,
}

impl PartialEq for FormulaBox {
    fn eq(&self, other: &Self) -> bool {
        self.advance == other.advance
            && self.ascent == other.ascent
            && self.descent == other.descent
            && self.viewport == other.viewport
            && self.asset.same_asset(&other.asset)
    }
}

// Construction excludes nonfinite values.
impl Eq for FormulaBox {}

impl FormulaBox {
    /// Use reliable intrinsic dimensions. `baseline` is measured down from
    /// the top of the image. A viewBox alone supplies only an aspect ratio.
    pub fn from_asset(asset: ImageAsset, baseline: f64) -> Result<Self> {
        let size = asset.intrinsics().complete().ok_or_else(|| {
            Error::Data(
                "FormulaBox requires intrinsic dimensions; supply a width or height for a viewBox"
                    .into(),
            )
        })?;
        Self::sized(asset, baseline, size, FormulaSizing::Intrinsic)
    }

    /// Set the width and infer the height from the asset's aspect ratio.
    pub fn from_asset_with_width(asset: ImageAsset, baseline: f64, width: f64) -> Result<Self> {
        let ratio = asset.aspect_ratio().ok_or_else(missing_ratio)?;
        Self::sized(
            asset,
            baseline,
            (width, width / ratio),
            FormulaSizing::Width,
        )
    }

    /// Set the height and infer the width from the asset's aspect ratio.
    pub fn from_asset_with_height(asset: ImageAsset, baseline: f64, height: f64) -> Result<Self> {
        let ratio = asset.aspect_ratio().ok_or_else(missing_ratio)?;
        Self::sized(
            asset,
            baseline,
            (height * ratio, height),
            FormulaSizing::Height,
        )
    }

    fn sized(
        asset: ImageAsset,
        baseline: f64,
        (width, height): (f64, f64),
        sizing: FormulaSizing,
    ) -> Result<Self> {
        if !(0.0..=height).contains(&baseline) {
            return Err(Error::Data(
                "FormulaBox baseline must lie within the image height".into(),
            ));
        }
        let mut value = Self::with_metrics(
            asset,
            width,
            baseline,
            height - baseline,
            Rect::new(0., -baseline, width, height)?,
        )?;
        value.sizing = sizing;
        Ok(value)
    }

    /// Use explicit nonnegative pen metrics and a positive image viewport.
    /// Its origin is relative to the baseline pen, x right and y down.
    /// The image fills this rectangle, which may extend beyond the pen box.
    pub fn with_metrics(
        asset: ImageAsset,
        advance: f64,
        ascent: f64,
        descent: f64,
        viewport: Rect,
    ) -> Result<Self> {
        Self::validate_metrics(advance, ascent, descent, viewport)?;
        Ok(Self {
            sizing: FormulaSizing::Metrics,
            origin: None,
            asset,
            advance,
            ascent,
            descent,
            viewport,
        })
    }

    pub(crate) fn validate_metrics(
        advance: f64,
        ascent: f64,
        descent: f64,
        viewport: Rect,
    ) -> Result<()> {
        if [advance, ascent, descent]
            .iter()
            .any(|&v| !v.is_finite() || v < 0.)
        {
            return Err(Error::Data(
                "FormulaBox advance, ascent and descent must be finite and nonnegative".into(),
            ));
        }
        for value in [
            advance,
            ascent + descent,
            viewport.left(),
            viewport.top(),
            viewport.left() + viewport.width(),
            viewport.top() + viewport.height(),
        ] {
            nearest_spatial_quanta(value)?;
        }
        if nearest_spatial_quanta(viewport.width())? == 0
            || nearest_spatial_quanta(viewport.height())? == 0
        {
            return Err(Error::Data(
                "FormulaBox requires a positive representable image viewport".into(),
            ));
        }
        Ok(())
    }

    /// Captured static image.
    pub const fn asset(&self) -> &ImageAsset {
        &self.asset
    }
    /// Horizontal pen advance, including any tail space.
    pub const fn advance(&self) -> f64 {
        self.advance
    }
    /// Logical distance above the baseline.
    pub const fn ascent(&self) -> f64 {
        self.ascent
    }
    /// Logical distance below the baseline.
    pub const fn descent(&self) -> f64 {
        self.descent
    }
    /// Image rectangle relative to the baseline origin, before run offsets.
    pub const fn viewport(&self) -> Rect {
        self.viewport
    }
}

fn missing_ratio() -> Error {
    Error::Data("FormulaBox needs a reliable image aspect ratio to infer a dimension".into())
}

/// One source viewport and its device-specific representations. Keep this
/// image-only: a generic fixed source can itself contain a frozen Output.
#[derive(Debug)]
pub(crate) struct PreparedImage {
    asset: ImageAsset,
    frame: Rect,
    source_size: (f64, f64),
    view: super::asset::AssetView,
}

impl PreparedImage {
    pub(crate) fn new(asset: &ImageAsset, frame: Rect) -> Result<Self> {
        let source_size = asset
            .intrinsics()
            .complete()
            .unwrap_or((frame.width(), frame.height()));
        let view = asset.prepare(source_size)?;
        Ok(Self {
            asset: asset.clone(),
            frame,
            source_size,
            view,
        })
    }

    pub(crate) fn exact_ink(&self, clip: Rect) -> Result<crate::layout::InkExtent> {
        self.asset.exact_ink(
            self.source_size,
            self.frame,
            clip,
            super::ImageRendering::Auto,
            Some(&self.view),
        )
    }

    pub(crate) fn projected_ink(
        &self,
        transform: kurbo::Affine,
        clip: Rect,
        masks: &[crate::render::ink::geometry::ClipPath],
    ) -> Result<crate::layout::InkExtent> {
        let (w, h) = self.source_size;
        let placement = transform * self.frame_scale();
        self.asset
            .projected_ink(Rect::new(0., 0., w, h)?, placement, clip, &self.view, masks)
    }

    fn frame_scale(&self) -> kurbo::Affine {
        let (w, h) = self.source_size;
        kurbo::Affine::scale_non_uniform(self.frame.width() / w, self.frame.height() / h)
    }

    /// The frozen SVG has its own root viewBox. The outer image then fills
    /// the entire quantized formula frame with preserveAspectRatio="none".
    pub(crate) fn outline_tree(&self) -> Result<(resvg::usvg::Tree, kurbo::Affine, kurbo::Rect)> {
        if self.asset.is_raster() {
            return Err(Error::Render(
                "raster image has no vector geometry; replace with a vector source".into(),
            ));
        }
        // Keep the actual clip, not a round trip through the SVG device's f32 size.
        let clip = kurbo::Rect::new(0., 0., self.frame.width(), self.frame.height());
        Ok((self.view.outline_tree()?, self.frame_scale(), clip))
    }

    pub(crate) fn asset_view(&self) -> &super::AssetView {
        &self.view
    }

    pub(crate) fn href(&self, outline: bool) -> Result<&str> {
        self.view.href(outline)
    }

    pub(crate) fn validate_preserve_text(&self) -> Result<()> {
        if let Some(error) = &self.view.preserve_error {
            return Err(Error::Render(error.clone()));
        }
        Ok(())
    }

    pub(crate) fn font_substitutions(&self, output: &mut Vec<super::ImageFontSubstitution>) {
        output.extend_from_slice(&self.view.substitutions);
    }

    pub(crate) fn asset(&self) -> &ImageAsset {
        &self.asset
    }
}
