//! Immutable canonical SVG scenes and optional format conversion.

use std::fmt;
use std::sync::{Arc, OnceLock};

use crate::layout::RootSize;
use crate::render::svg_backend::{FinalizedSvgOutput, SvgOutlinePlan};
use crate::text::target::{LayoutTexts, TextOccurrence};
use crate::{
    output::{PixelBuffer, PixelOptions, PngSizing},
    Error,
};

#[cfg(test)]
use crate::output::PngOptions;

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
    pub(crate) accessibility: crate::output::AccessibilityReport,
    size: RootSize,
    svg: Arc<[u8]>,
    outline_plan: SvgOutlinePlan,
    samples_fields: bool,
    outlined_svg: OnceLock<Arc<[u8]>>,
    layout_texts: Arc<LayoutTexts>,
    layout_report: Option<crate::layout::LayoutReport>,
    fragment_ink: Option<Box<crate::elements::drawn::FragmentInk>>,
    drawn_registry: Option<Arc<crate::elements::drawn::DrawnRegistry>>,
    captured_legends: Option<Arc<crate::decorations::legend::CapturedLegends>>,
    pub(crate) color_scales: Option<Arc<[crate::output::audit::FrozenColorScale]>>,
}

impl fmt::Debug for RenderedScene {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RenderedScene")
            .field("size", &self.size)
            .field("svg_bytes", &self.svg.len())
            .field("samples_fields", &self.samples_fields)
            .field(
                "outline_replacements",
                &self.outline_plan.replacement_count(),
            )
            .field("outlined_svg_cached", &self.outlined_svg.get().is_some())
            .field("accessibility_nodes", &self.accessibility.nodes().len())
            .field("layout_text_count", &self.layout_texts.len())
            .field("has_layout_report", &self.layout_report.is_some())
            .field("has_fragment_ink", &self.fragment_ink.is_some())
            .field("has_drawn_registry", &self.drawn_registry.is_some())
            .field("has_captured_legends", &self.captured_legends.is_some())
            .field("has_color_scales", &self.color_scales.is_some())
            .finish()
    }
}

impl RenderedScene {
    pub(crate) fn new(size: RootSize, output: Option<FinalizedSvgOutput>) -> Result<Self, Error> {
        Self::planned(size, output, None)
    }

    pub(crate) fn planned(
        size: RootSize,
        output: Option<FinalizedSvgOutput>,
        plan: Option<&crate::orchestrator::TextReplayPlan>,
    ) -> Result<Self, Error> {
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
            accessibility: crate::output::AccessibilityReport::freeze(&outline_plan, plan)?,
            size,
            svg,
            samples_fields: outline_plan.samples_fields(),
            outline_plan,
            outlined_svg: OnceLock::new(),
            layout_texts: Arc::default(),
            layout_report: None,
            fragment_ink: None,
            drawn_registry: None,
            captured_legends: None,
            color_scales: plan.and_then(|plan| plan.color_scales.clone()),
        })
    }

    pub(crate) fn with_layout_texts(mut self, texts: Arc<LayoutTexts>) -> Self {
        self.layout_texts = texts;
        self
    }

    fn text_origin(&self) -> Result<(&Self, (f64, f64)), Error> {
        Ok(if let Some(composition) = self.composition() {
            let crate::composition::FrozenBase::Native(base) = &composition.base else {
                return Err(Error::Data("flat output has no native text roles".into()));
            };
            (base.scene(), composition.origin())
        } else {
            (self, (0., 0.))
        })
    }

    /// Only the native base owns queryable text. Its viewport still clips its
    /// paint after a placement expands the page around it.
    pub(crate) fn resolve_text(
        &self,
        target: &crate::TextTarget,
        panel: Option<&crate::layout::PanelPath>,
    ) -> Result<(&Self, TextOccurrence<'_>, (f64, f64)), Error> {
        use crate::{
            layout::LayoutRole,
            text::target::{
                AxisText, GuideText,
                LayoutTextSlot::{self, Decoration},
                ScaleGuide,
            },
            TextTarget,
        };
        let (scene, origin) = self.text_origin()?;
        let mut panel = panel
            .map(|path| scene.layout_report()?.canonical_panel(path))
            .transpose()?;
        let mut scale_slot = |scale: &crate::scales::ScaleRef, role| -> Result<_, Error> {
            let owner = scene.layout_report()?.canonical_panel(scale.panel())?;
            if panel.as_ref().is_some_and(|selected| selected != &owner) {
                return Err(Error::Data(
                    format!("scale guide at {owner:?} does not belong to {panel:?}").into(),
                ));
            }
            panel = Some(owner);
            Ok(LayoutTextSlot::Scale(
                ScaleGuide {
                    layer: scale.slot(),
                    channel: scale.channel(),
                    component: scale.component_index(),
                },
                role,
            ))
        };
        let slot = match target {
            TextTarget::Element(reference) => {
                let registry = scene.drawn_registry().ok_or_else(|| {
                    Error::Data("output has no native element declarations".into())
                })?;
                return Ok((
                    scene,
                    registry.resolve_text(reference, panel.as_ref())?,
                    origin,
                ));
            }
            TextTarget::MatrixVariableTitle(axis) => {
                LayoutTextSlot::MatrixVariable(axis.clone(), AxisText::Title)
            }
            TextTarget::MatrixVariableTick(axis, index) => {
                LayoutTextSlot::MatrixVariable(axis.clone(), AxisText::Tick(*index))
            }
            TextTarget::MatrixVariableExplanation(axis) => {
                LayoutTextSlot::MatrixVariable(axis.clone(), AxisText::Explanation)
            }
            TextTarget::AxisTitle(axis) => LayoutTextSlot::Axis(axis.clone(), AxisText::Title),
            TextTarget::TickLabel(axis, index) => {
                LayoutTextSlot::Axis(axis.clone(), AxisText::Tick(*index))
            }
            TextTarget::MinorTickLabel(axis, index) => {
                LayoutTextSlot::Axis(axis.clone(), AxisText::MinorTick(*index))
            }
            TextTarget::AxisExplanation(axis) => {
                LayoutTextSlot::Axis(axis.clone(), AxisText::Explanation)
            }
            TextTarget::MinorTickExplanation(axis) => {
                LayoutTextSlot::Axis(axis.clone(), AxisText::MinorExplanation)
            }
            TextTarget::TimeContext(axis) => {
                LayoutTextSlot::Axis(axis.clone(), AxisText::TimeContext)
            }
            TextTarget::Guide(section, role, index) => {
                LayoutTextSlot::Guide(*section, GuideText::Label(*role, *index))
            }
            TextTarget::GuideExplanation(section) => {
                LayoutTextSlot::Guide(*section, GuideText::Explanation)
            }
            TextTarget::GuideMissing(section) => {
                LayoutTextSlot::Guide(*section, GuideText::Missing)
            }
            TextTarget::Scale(scale, role, index) => {
                scale_slot(scale, GuideText::Label(*role, *index))?
            }
            TextTarget::ScaleExplanation(scale) => scale_slot(scale, GuideText::Explanation)?,
            TextTarget::ScaleCombination(scale) => scale_slot(scale, GuideText::Combination)?,
            TextTarget::FacetStrip(index) => Decoration(LayoutRole::FacetStrip, *index),
            TextTarget::PanelAnnotation(index) => LayoutTextSlot::PanelAnnotation(*index),
            TextTarget::ValueExplanation => LayoutTextSlot::ValueExplanation,
            TextTarget::Title => Decoration(LayoutRole::Title, 0),
            TextTarget::Subtitle => Decoration(LayoutRole::Subtitle, 0),
            TextTarget::Caption => Decoration(LayoutRole::Caption, 0),
            TextTarget::ColumnHeader(index) => Decoration(LayoutRole::ColumnHeader, *index),
            TextTarget::RowHeader(index) => Decoration(LayoutRole::RowHeader, *index),
            TextTarget::RowTitle(index) => Decoration(LayoutRole::RowTitle, *index),
            TextTarget::TextPanelTitle => LayoutTextSlot::TextPanelTitle,
            TextTarget::TextPanelBody => LayoutTextSlot::TextPanelBody,
        };
        let occurrence = scene
            .layout_texts
            .resolve(panel.unwrap_or_default(), slot)?;
        Ok((scene, occurrence, origin))
    }

    pub(crate) fn with_layout_report(mut self, report: crate::layout::LayoutReport) -> Self {
        self.layout_report = Some(report);
        self
    }

    pub(crate) fn with_fragment_ink(mut self, ink: crate::elements::drawn::FragmentInk) -> Self {
        self.fragment_ink = Some(Box::new(ink));
        self
    }

    pub(crate) fn with_drawn_registry(
        mut self,
        registry: crate::elements::drawn::DrawnRegistry,
    ) -> Self {
        self.drawn_registry = Some(Arc::new(registry));
        self
    }

    pub(crate) fn with_captured_legends(
        mut self,
        legends: Option<Arc<crate::decorations::legend::CapturedLegends>>,
    ) -> Self {
        self.captured_legends = legends;
        self
    }

    pub(crate) fn captured_legends(&self) -> Option<&crate::decorations::legend::CapturedLegends> {
        self.captured_legends
            .as_deref()
            .or_else(|| self.composition().and_then(|plan| plan.captured_legends()))
    }

    pub(crate) fn drawn_registry(&self) -> Option<&crate::elements::drawn::DrawnRegistry> {
        if let Some(reg) = self.drawn_registry.as_deref() {
            return Some(reg);
        }
        if let Some(comp) = self.composition() {
            return comp.base_drawn_registry();
        }
        None
    }

    pub(crate) fn native_frozen_fonts(
        &self,
    ) -> Option<Arc<crate::font::canonical::FrozenFontRegistry>> {
        match &self.outline_plan {
            SvgOutlinePlan::Ready(source) => source.fonts(),
            SvgOutlinePlan::Composed(_) => None,
        }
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
        use crate::layout::{InkExtent, PaintRole};
        let viewport = self.viewport()?;
        let Some(clip) = clip.intersection(viewport) else {
            return Ok(InkExtent::Empty);
        };
        if let Some(plan) = self.composition() {
            return plan.exact_ink(clip);
        }
        if let Some(fragment) = &self.fragment_ink {
            let ink = fragment.exact_ink(clip, viewport)?;
            if ink != InkExtent::Unknown {
                return Ok(ink);
            }
        }
        if let Some(report) = &self.layout_report {
            if report.paint_order().iter().any(|batch| {
                batch.role() == PaintRole::RootSurface
                    && batch.ink() == InkExtent::Bounds(report.viewport())
            }) {
                return Ok(InkExtent::Bounds(clip));
            }
            if report.nodes()[0].ink().clipped(clip) == InkExtent::Empty {
                return Ok(InkExtent::Empty);
            }
        }
        // A baked SVG preview of a deferred pixel field is not its
        // continuous alpha support.
        if self.native_outline_source()?.has_deferred_images() {
            return Ok(InkExtent::Unknown);
        }
        // Standalone scientific layers and fragments can have frozen
        // paint without a report. Only the shortcuts above need metadata.
        let bytes = self.svg_variant(crate::render::svg_backend::ReplayPolicy {
            unknown_images: true,
            parser_limit: Some(MAX_CONVERSION_SCENE_BYTES),
            ..crate::render::svg_backend::ReplayPolicy::new(true)
        })?;
        let source = std::str::from_utf8(&bytes)
            .map_err(|error| Error::Render(format!("frozen SVG UTF-8: {error}").into()))?;
        crate::render::ink::svg_ink(
            source,
            viewport,
            clip,
            true,
            crate::render::ink::Precision::Continuous,
            InkExtent::Empty,
        )
    }

    pub(crate) fn tight_ink(
        &self,
        clip: crate::layout::Rect,
        excluded: &[crate::layout::PaintBatchRef],
        coverage: Option<PngSizing>,
        included: crate::layout::InkExtent,
    ) -> Result<crate::layout::InkExtent, Error> {
        use crate::layout::{InkExtent, PaintBatch};
        use crate::render::svg_backend::ReplayPolicy;

        let mut exclude: Vec<PaintBatch> = Vec::new();
        if !excluded.is_empty() {
            let report = self.layout_report()?;
            for reference in excluded {
                let mut matches = report
                    .paint_order()
                    .iter()
                    .filter(|batch| batch.reference() == reference);
                let batch = matches
                    .next()
                    .filter(|_| matches.next().is_none())
                    .ok_or_else(|| {
                        Error::Data(
                            format!("excluded paint batch is missing or ambiguous: {reference:?}")
                                .into(),
                        )
                    })?;
                if !exclude.contains(batch) {
                    crate::data::source::reserve_source(&mut exclude, 1)?;
                    exclude.push(batch.clone());
                }
            }
            exclude.sort_by_key(|batch| (batch.buffer, batch.range.start));
        }
        if coverage.is_none()
            && matches!(included, InkExtent::Bounds(bounds) if bounds.contains(clip))
        {
            return Ok(InkExtent::Bounds(clip));
        }
        let policy = ReplayPolicy {
            paper: false,
            unknown_images: coverage.is_none(),
            exclude: &exclude,
            parser_limit: Some(MAX_CONVERSION_SCENE_BYTES),
            ..ReplayPolicy::new(true)
        };
        let bytes = self.svg_variant(policy)?;
        let source = std::str::from_utf8(&bytes)
            .map_err(|error| Error::Render(format!("frozen SVG UTF-8: {error}").into()))?;
        let viewport = self.viewport()?;
        let Some(sizing) = coverage else {
            return crate::render::ink::svg_ink(
                source,
                viewport,
                clip,
                true,
                crate::render::ink::Precision::OutwardQuantum,
                included,
            );
        };
        Ok(included.union(self.sampled_ink(clip, viewport, sizing, &bytes, source)?))
    }

    fn sampled_ink(
        &self,
        clip: crate::layout::Rect,
        viewport: crate::layout::Rect,
        sizing: PngSizing,
        bytes: &Arc<[u8]>,
        source: &str,
    ) -> Result<crate::layout::InkExtent, Error> {
        use crate::layout::InkExtent;
        use crate::render::svg_backend::{frame_svg, PngTargetPlan};
        let frame = crate::output::RegionPlan {
            selected: clip,
            padding: [0.; 4],
            size: if clip == viewport {
                self.size
            } else {
                RootSize::new(clip.width(), clip.height())
            },
            viewport,
        };
        let target = PngTargetPlan::new(frame.size, sizing)?;
        let options = PixelOptions::default().sizing(sizing);
        let framed = if frame.full_viewport() {
            Arc::clone(bytes)
        } else {
            frame_svg(source, frame, None, None, Some(MAX_CONVERSION_SCENE_BYTES))?.into()
        };
        let mut fields = std::collections::HashMap::new();
        self.collect_inline_fields("", &mut fields);
        let pixels = crate::render::svg_backend::rasterize_svg_bytes_with_fields(
            &framed, target, &options, &fields,
        )?;
        let (width, height) = (pixels.width(), pixels.height());
        let mut ink = None;
        for (y, row) in pixels
            .as_bytes()
            .chunks_exact(width as usize * 4)
            .enumerate()
        {
            crate::operation::checkpoint()?;
            for (x, pixel) in row.chunks_exact(4).enumerate() {
                if pixel[3] != 0 {
                    let x = u32::try_from(x).expect("admitted raster width");
                    let y = u32::try_from(y).expect("admitted raster height");
                    let bounds = ink.get_or_insert([x, y, x + 1, y + 1]);
                    bounds[0] = bounds[0].min(x);
                    bounds[1] = bounds[1].min(y);
                    bounds[2] = bounds[2].max(x + 1);
                    bounds[3] = bounds[3].max(y + 1);
                }
            }
        }
        let Some([left, top, right, bottom]) = ink else {
            return Ok(InkExtent::Empty);
        };
        let sx = clip.width() / f64::from(width);
        let sy = clip.height() / f64::from(height);
        Ok(InkExtent::Bounds(crate::layout::Rect::new(
            clip.left() + f64::from(left) * sx,
            clip.top() + f64::from(top) * sy,
            f64::from(right - left) * sx,
            f64::from(bottom - top) * sy,
        )?))
    }

    pub(crate) const fn size(&self) -> RootSize {
        self.size
    }

    pub(crate) fn viewport(&self) -> Result<crate::layout::Rect, Error> {
        let (width, height) = self.size.dimensions()?;
        crate::layout::Rect::new(0., 0., width, height)
    }

    pub(crate) fn resolve_rect(
        &self,
        reference: &crate::layout::RectRef,
    ) -> Result<crate::layout::Rect, Error> {
        use crate::layout::{Rect, RectRef};
        if let Some(plan) = self.composition() {
            let rect = plan.rect(reference)?;
            let origin = plan.origin();
            Rect::new(
                rect.left() + origin.0,
                rect.top() + origin.1,
                rect.width(),
                rect.height(),
            )
        } else if *reference == RectRef::viewport() {
            self.viewport()
        } else {
            self.layout_report()?.rect(reference)
        }
    }

    pub(crate) fn root_paper(&self) -> Option<crate::Color> {
        self.layout_report
            .as_ref()
            .map(crate::layout::LayoutReport::root_paper)
    }

    pub(crate) fn samples_fields(&self) -> bool {
        self.samples_fields
    }

    pub(crate) fn svg_variant(
        &self,
        policy: crate::render::svg_backend::ReplayPolicy<'_>,
    ) -> Result<Arc<[u8]>, Error> {
        if policy.paper
            && policy.exclude.is_empty()
            && !policy.unknown_images
            && (policy.sampling.is_none() || !self.samples_fields)
            && policy.ids.is_none()
        {
            if policy.outline {
                if let Some(limit) = policy.parser_limit {
                    self.outlined_for_raster(limit)?;
                } else {
                    self.outlined_svg_bytes()?;
                }
                return Ok(Arc::clone(
                    self.outlined_svg.get().expect("successful outline"),
                ));
            }
            return Ok(Arc::clone(&self.svg));
        }
        let bytes = self.outline_plan.derive_variant(self.size, policy)?;
        Ok(bytes.into())
    }

    pub(crate) fn publication_svg(
        &self,
        frame: crate::output::RegionPlan,
        svg: crate::render::svg_backend::ReplayPolicy<'_>,
        transparent: bool,
        matte: Option<crate::style::OpaqueColor>,
        parser_limit: Option<usize>,
        raster_dpi: Option<f64>,
    ) -> Result<Arc<[u8]>, Error> {
        use crate::render::svg_backend::{frame_svg, ReplayPolicy, SvgSampling};
        let sampling = raster_dpi.map(SvgSampling::new);
        if !svg.outline {
            self.validate_preserve_text()?;
        }
        let bytes = self.svg_variant(ReplayPolicy {
            paper: !transparent,
            parser_limit,
            sampling: sampling.as_ref(),
            ..svg
        })?;
        if frame.full_viewport() && matte.is_none() {
            return Ok(bytes);
        }
        let source = std::str::from_utf8(&bytes)
            .map_err(|error| Error::Render(format!("frozen SVG UTF-8: {error}").into()))?;
        let paper = if transparent { None } else { self.root_paper() };
        Ok(frame_svg(source, frame, paper, matte, parser_limit)?.into())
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
    #[cfg(test)]
    pub(crate) fn png_bytes(&self, options: &PngOptions) -> Result<Vec<u8>, Error> {
        self.encode_png(
            &PixelOptions::default().sizing(options.sizing),
            options.compression,
        )
    }

    pub(crate) fn encode_png(
        &self,
        options: &PixelOptions,
        compression: crate::output::PngCompression,
    ) -> Result<Vec<u8>, Error> {
        let frame = options.region.resolve(self)?;
        let target = crate::render::svg_backend::PngTargetPlan::new(
            frame.size,
            options.sizing.unwrap_or(PngSizing::Source),
        )?;
        let dpi = match options.sizing {
            Some(PngSizing::Dpi(dpi)) => Some(crate::layout::dpi_to_pixels_per_meter(dpi)?),
            _ => None,
        };
        let pixels = self.sample_pixels(frame, target, options)?;
        let size = resvg::tiny_skia::IntSize::from_wh(pixels.width(), pixels.height())
            .expect("admitted raster size");
        crate::render::svg_backend::encode_png(pixels.as_bytes(), size, compression, dpi)
    }

    pub(crate) fn pixels(
        &self,
        options: &PixelOptions,
        expected: Option<(u32, u32)>,
    ) -> Result<PixelBuffer, Error> {
        self.pixels_checked(options, expected, |_, _| Ok(()))
    }

    /// Check the actual cropped, scaled dimensions before allocating the raster.
    pub(crate) fn pixels_checked(
        &self,
        options: &PixelOptions,
        expected: Option<(u32, u32)>,
        validate: impl FnOnce(u32, u32) -> Result<(), Error>,
    ) -> Result<PixelBuffer, Error> {
        use crate::render::svg_backend::PngTargetPlan;
        let frame = options.region.resolve(self)?;
        let target = match (options.sizing, expected) {
            (None, Some(dimensions)) => PngTargetPlan::for_target(frame.size, dimensions)?,
            (sizing, _) => PngTargetPlan::new(frame.size, sizing.unwrap_or(PngSizing::Source))?,
        };
        if expected.is_some_and(|size| size != target.dimensions()) {
            return Err(Error::Data(
                "pixel target dimensions do not match the requested aspect ratio or sizing".into(),
            ));
        }
        let (width, height) = target.dimensions();
        validate(width, height)?;
        self.sample_pixels(frame, target, options)
    }

    fn sample_pixels(
        &self,
        frame: crate::output::RegionPlan,
        target: crate::render::svg_backend::PngTargetPlan,
        options: &PixelOptions,
    ) -> Result<PixelBuffer, Error> {
        let outlined = self.publication_svg(
            frame,
            crate::render::svg_backend::ReplayPolicy::new(true),
            options.transparent,
            None,
            Some(MAX_CONVERSION_SCENE_BYTES),
            None,
        )?;
        let mut fields = std::collections::HashMap::new();
        self.collect_inline_fields("", &mut fields);
        crate::render::svg_backend::rasterize_svg_bytes_with_fields(
            &outlined, target, options, &fields,
        )
    }

    pub(crate) fn collect_inline_fields(
        &self,
        prefix: &str,
        out: &mut std::collections::HashMap<
            String,
            Arc<crate::render::pixel_field::FrozenPixelImage>,
        >,
    ) {
        self.outline_plan.collect_inline_fields(prefix, out);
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

    #[test]
    fn single_copy_svg_outline_source_shares_allocation_and_replays_variants() -> Result<(), Error>
    {
        use crate::render::backend::{Backend, LayerRole, Point2D, PointStyle, SurfaceRole};
        use crate::render::svg_backend::{ReplayPolicy, SvgBackend};
        use crate::style::PointShape;
        use crate::theme::Color;

        let mut backend = SvgBackend::in_memory(120.0, 80.0);
        backend.begin(120.0, 80.0)?;
        backend.draw_surface(
            crate::layout::PixelRect::new(0.0, 120.0, 0.0, 80.0),
            Color::rgb(255, 255, 255),
            SurfaceRole::CanvasRoot,
        )?;
        backend.draw_surface(
            crate::layout::PixelRect::new(10.0, 110.0, 10.0, 70.0),
            Color::rgb(245, 245, 245),
            SurfaceRole::PlotPanel,
        )?;
        backend.begin_layer_with_role("grid", LayerRole::Grid)?;
        backend.draw_line(
            &[Point2D::new(10.0, 40.0), Point2D::new(110.0, 40.0)],
            &crate::render::backend::LineStyle::solid(Color::rgb(200, 200, 200), 1.0),
        )?;
        backend.end_layer()?;
        backend.begin_clip(crate::layout::PixelRect::new(10.0, 110.0, 10.0, 70.0))?;
        backend.draw_scatter(
            &[Point2D::new(30.0, 30.0), Point2D::new(70.0, 50.0)],
            &PointStyle {
                color: Color::rgb(20, 40, 80),
                radius: 4,
                outline: None,
                shape: PointShape::Diamond,
            },
        )?;
        backend.end_clip()?;
        backend.end()?;

        let scene = RenderedScene::new(RootSize::new(120, 80), backend.into_output())?;
        let source = scene.native_outline_source()?;
        assert!(Arc::ptr_eq(&scene.svg, source.svg_arc()));

        let outlined = scene.svg_with_text_as_paths()?;
        assert_eq!(outlined.as_slice(), scene.svg.as_ref());

        let transparent = scene.svg_variant(ReplayPolicy {
            paper: false,
            ..ReplayPolicy::new(true)
        })?;
        let transparent_str = std::str::from_utf8(&transparent).unwrap();
        assert!(!transparent_str.contains("width=\"100%\" height=\"100%\""));
        assert!(transparent_str.contains("<clipPath id=\"clip-0\">"));
        assert!(transparent_str.contains("<g id=\"grid\">"));
        assert_eq!(transparent_str.matches("<polygon points=").count(), 2);

        let closed = source.closed_outline(scene.size(), (0, 0)..(3, usize::MAX / 2));
        assert!(closed.is_err());
        let closed_ok = source.closed_outline(scene.size(), (2, 0)..(2, 0))?;
        assert!(closed_ok.contains("<defs>"));
        assert!(closed_ok.contains("</svg>"));
        Ok(())
    }
}
