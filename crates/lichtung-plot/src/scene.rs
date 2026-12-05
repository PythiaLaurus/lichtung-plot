//! Immutable canonical SVG scenes and optional format conversion.

use std::fmt;
use std::sync::{Arc, OnceLock};

use crate::layout::RootSize;
use crate::render::svg_backend::{FinalizedSvgOutput, SvgOutlinePlan};
use crate::{
    output::{PixelBuffer, PixelOptions, PngOptions, PngSizing},
    Error,
};

const MAX_EXPORT_DIMENSION: u32 = 32_768;
const MAX_EXPORT_PIXELS: u32 = 100_000_000;
const MAX_CONVERSION_SCENE_BYTES: usize = 64 * 1024 * 1024;

#[cfg(test)]
thread_local! {
    pub(crate) static SCENE_CONSTRUCTION_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static PNG_TARGET_VALIDATION_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// One internal fully rendered SVG scene shared by terminal outputs.
pub(crate) struct RenderedScene {
    size: RootSize,
    svg: Arc<[u8]>,
    outline_plan: SvgOutlinePlan,
    outlined_svg: OnceLock<Arc<[u8]>>,
    layout_report: Option<crate::layout::LayoutReport>,
}

impl fmt::Debug for RenderedScene {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RenderedScene")
            .field("size", &self.size)
            .field("svg_bytes", &self.svg.len())
            .field(
                "outline_replacements",
                &self.outline_plan.replacement_count(),
            )
            .field("outlined_svg_cached", &self.outlined_svg.get().is_some())
            .field("has_layout_report", &self.layout_report.is_some())
            .finish()
    }
}

impl RenderedScene {
    pub(crate) fn new(size: RootSize, output: Option<FinalizedSvgOutput>) -> Result<Self, Error> {
        #[cfg(test)]
        SCENE_CONSTRUCTION_CALLS.with(|calls| calls.set(calls.get() + 1));
        size.dimensions()?;
        let output = output.ok_or_else(|| {
            Error::Render("in-memory SVG backend did not finish rendering".into())
        })?;
        let (output_size, svg, outline_plan) = output.into_parts();
        if output_size != size {
            return Err(Error::Render(
                "finalized SVG geometry does not match the frozen root".into(),
            ));
        }
        Ok(Self {
            size,
            svg: svg.into(),
            outline_plan,
            outlined_svg: OnceLock::new(),
            layout_report: None,
        })
    }

    pub(crate) fn with_layout_report(mut self, report: crate::layout::LayoutReport) -> Self {
        self.layout_report = Some(report);
        self
    }

    pub(crate) fn layout_report(&self) -> Result<&crate::layout::LayoutReport, Error> {
        self.layout_report
            .as_ref()
            .ok_or_else(|| Error::Data("output has no native layout report".into()))
    }

    pub(crate) fn composition(&self) -> Option<&crate::composition::FrozenComposition> {
        match &self.outline_plan {
            SvgOutlinePlan::Composed(plan) => Some(plan),
            SvgOutlinePlan::Ready(_) => None,
        }
    }

    pub(crate) fn native_outline_source(
        &self,
    ) -> Result<&crate::render::svg_backend::SvgOutlineSource, Error> {
        match &self.outline_plan {
            SvgOutlinePlan::Ready(source) => Ok(source),
            SvgOutlinePlan::Composed(_) => Err(Error::Render(
                "native closed paint source is unavailable".into(),
            )),
        }
    }

    pub(crate) fn exact_ink(
        &self,
        clip: crate::layout::Rect,
    ) -> Result<crate::layout::InkExtent, Error> {
        use crate::layout::{InkExtent, PaintRole, Rect};
        let (w, h) = self.size.dimensions()?;
        let Some(clip) = clip.intersection(Rect::new(0., 0., w, h)?) else {
            return Ok(InkExtent::Empty);
        };
        if let Some(plan) = self.composition() {
            return plan.exact_ink(clip);
        }
        let Some(report) = &self.layout_report else {
            return Ok(InkExtent::Unknown);
        };
        if report.paint_order().iter().any(|batch| {
            batch.role() == PaintRole::RootSurface
                && batch.ink() == InkExtent::Bounds(report.viewport())
        }) {
            return Ok(InkExtent::Bounds(clip));
        }
        if report.nodes()[0].ink().clipped(clip) == InkExtent::Empty {
            return Ok(InkExtent::Empty);
        }
        Ok(InkExtent::Unknown)
    }

    pub(crate) const fn size(&self) -> RootSize {
        self.size
    }

    /// Borrow the exact canonical SVG bytes.
    #[must_use]
    pub(crate) fn svg_bytes(&self) -> &[u8] {
        &self.svg
    }

    pub(crate) fn svg_owned(&self, preserve_text: bool) -> Result<Arc<[u8]>, Error> {
        if preserve_text {
            self.validate_preserve_text()?;
            Ok(Arc::clone(&self.svg))
        } else {
            self.outlined_svg_bytes()?;
            Ok(Arc::clone(
                self.outlined_svg.get().expect("successful outline"),
            ))
        }
    }

    pub(crate) fn validate_preserve_text(&self) -> Result<(), Error> {
        self.outline_plan.validate_preserve_text()
    }

    pub(crate) fn collect_image_font_substitutions(
        &self,
        output: &mut Vec<crate::composition::ImageFontSubstitution>,
    ) {
        self.outline_plan.collect_image_font_substitutions(output);
    }

    /// Return SVG bytes with every text element converted to vector paths.
    ///
    /// The returned bytes are derived from immutable planned glyphs and the
    /// scene's retained font faces and contain no selectable text.
    ///
    /// # Errors
    ///
    /// Returns a render failure if immutable planned glyph outlining cannot be
    /// completed from the retained scene state.
    #[cfg(test)]
    pub(crate) fn svg_with_text_as_paths(&self) -> Result<Vec<u8>, Error> {
        let outlined = self.outlined_svg_bytes()?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(outlined.len()).map_err(|error| {
            Error::Render(format!("outlined SVG copy reservation: {error}").into())
        })?;
        bytes.extend_from_slice(outlined);
        Ok(bytes)
    }

    /// Rasterize the scene to deterministic PNG bytes with explicit options.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid or excessive sizing, planned-glyph failures,
    /// SVG parsing failures, allocation failure, or PNG encoding failure.
    pub(crate) fn png_bytes(&self, options: &PngOptions) -> Result<Vec<u8>, Error> {
        let target = crate::render::svg_backend::PngTargetPlan::new(self.size, options.sizing)?;
        let dpi = match options.sizing {
            PngSizing::Dpi(dpi) => Some(crate::layout::dpi_to_pixels_per_meter(dpi)?),
            _ => None,
        };
        let pixels = self.sample_pixels(target, &PixelOptions::default().sizing(options.sizing))?;
        let size = resvg::tiny_skia::IntSize::from_wh(pixels.width(), pixels.height())
            .expect("admitted raster size");
        crate::render::svg_backend::encode_png(pixels.as_bytes(), size, options.compression, dpi)
    }

    pub(crate) fn pixels(
        &self,
        options: &PixelOptions,
        expected: Option<(u32, u32)>,
    ) -> Result<PixelBuffer, Error> {
        use crate::render::svg_backend::PngTargetPlan;
        let target = match (options.sizing, expected) {
            (None, Some(dimensions)) => PngTargetPlan::for_target(self.size, dimensions)?,
            (sizing, _) => PngTargetPlan::new(self.size, sizing.unwrap_or(PngSizing::Source))?,
        };
        if expected.is_some_and(|size| size != target.dimensions()) {
            return Err(Error::Data(
                "pixel target dimensions do not match the requested aspect ratio or sizing".into(),
            ));
        }
        self.sample_pixels(target, options)
    }

    fn sample_pixels(
        &self,
        target: crate::render::svg_backend::PngTargetPlan,
        options: &PixelOptions,
    ) -> Result<PixelBuffer, Error> {
        let outlined = self.outlined_for_raster(MAX_CONVERSION_SCENE_BYTES)?;
        crate::render::svg_backend::rasterize_svg_bytes(outlined, target, options)
    }

    fn outlined_for_raster(&self, parser_limit: usize) -> Result<&[u8], Error> {
        let outlined = if let Some(bytes) = self.outlined_svg.get() {
            validate_parser_bytes(bytes.len(), parser_limit)?;
            bytes
        } else {
            let count = self
                .outline_plan
                .count_parser_bytes(self.size, parser_limit)?;
            validate_parser_bytes(count, parser_limit)?;
            self.retain_outline(count)?
        };
        Ok(outlined)
    }

    pub(crate) fn outlined_svg_bytes(&self) -> Result<&[u8], Error> {
        if let Some(bytes) = self.outlined_svg.get() {
            return Ok(bytes);
        }
        let count = self.outline_plan.count_bytes(self.size)?;
        self.retain_outline(count).map(AsRef::as_ref)
    }

    fn retain_outline(&self, count: usize) -> Result<&Arc<[u8]>, Error> {
        // No initializer locks around outlining or interruptible callbacks.
        // Racing publications may derive privately, but keep only one successful
        // immutable outline. A refused operation can never cache its failure.
        if let Some(bytes) = self.outlined_svg.get() {
            return Ok(bytes);
        }
        let bytes = self.outline_plan.derive_counted(self.size, count)?;
        crate::operation::checkpoint()?;
        let _ = self.outlined_svg.set(bytes.into());
        Ok(self
            .outlined_svg
            .get()
            .expect("successful outline initialization"))
    }
}

pub(crate) fn validate_png_parser_bytes(bytes: usize) -> Result<(), Error> {
    validate_parser_bytes(bytes, MAX_CONVERSION_SCENE_BYTES)
}

fn validate_parser_bytes(bytes: usize, limit: usize) -> Result<(), Error> {
    if bytes > limit {
        use crate::errors::{
            BudgetResource, Diagnostic, DiagnosticKind, ErrorContext, OperationPhase,
        };
        return Err(Error::Render(
            Diagnostic::new(
                DiagnosticKind::BudgetExceeded {
                    resource: BudgetResource::Bytes,
                    required: bytes as u128,
                    limit: limit as u128,
                },
                format!("PNG SVG parser input size exceeds the {limit}-byte conversion limit"),
            )
            .with_context(ErrorContext::new().with_operation(OperationPhase::Write)),
        ));
    }
    Ok(())
}

pub(crate) fn validate_png_target_dimensions(width: u32, height: u32) -> Result<(), Error> {
    use crate::errors::{BudgetResource, Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
    #[cfg(test)]
    PNG_TARGET_VALIDATION_CALLS.with(|calls| calls.set(calls.get() + 1));
    if width == 0 || height == 0 {
        return Err(Error::Render(
            format!("computed PNG dimensions must be positive and finite; got {width}x{height}")
                .into(),
        ));
    }
    let budget = |resource, required, limit, message| {
        Error::Render(
            Diagnostic::new(
                DiagnosticKind::BudgetExceeded {
                    resource,
                    required,
                    limit,
                },
                message,
            )
            .with_context(ErrorContext::new().with_operation(OperationPhase::Write)),
        )
    };
    if width.max(height) > MAX_EXPORT_DIMENSION {
        return Err(budget(BudgetResource::RasterDimension, u128::from(width.max(height)), u128::from(MAX_EXPORT_DIMENSION),
            format!("computed PNG dimensions {width}x{height} exceed the {MAX_EXPORT_DIMENSION}-pixel conversion limit")));
    }
    let pixels = u128::from(width) * u128::from(height);
    if pixels > u128::from(MAX_EXPORT_PIXELS) {
        return Err(budget(
            BudgetResource::Pixels,
            pixels,
            u128::from(MAX_EXPORT_PIXELS),
            format!("computed PNG work exceeds the {MAX_EXPORT_PIXELS}-pixel conversion limit"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raster_limits_apply_to_actual_target_and_parser_inputs() {
        use crate::render::svg_backend::PngTargetPlan;
        let large = RootSize::new(12000, 9000);
        let target = PngTargetPlan::new(large, PngSizing::Width(800)).unwrap();
        assert_eq!(target.dimensions(), (800, 600));
        assert!(PngTargetPlan::new(large, PngSizing::Source).is_err());
        assert!(
            PngTargetPlan::new(RootSize::new(MAX_EXPORT_DIMENSION, 1), PngSizing::Source).is_ok()
        );
        assert!(PngTargetPlan::new(
            RootSize::new(MAX_EXPORT_DIMENSION + 1, 1),
            PngSizing::Source
        )
        .is_err());
        assert!(PngTargetPlan::new(RootSize::new(10_000, 10_000), PngSizing::Source).is_ok());
        assert!(PngTargetPlan::new(RootSize::new(10_000, 10_001), PngSizing::Source).is_err());
        assert!(PngTargetPlan::new(large, PngSizing::Scale(0.)).is_err());
        assert!(validate_png_parser_bytes(MAX_CONVERSION_SCENE_BYTES).is_ok());
        assert!(validate_png_parser_bytes(MAX_CONVERSION_SCENE_BYTES + 1).is_err());
    }
}
