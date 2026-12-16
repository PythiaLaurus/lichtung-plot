//! Final composition keeps the first base and a sequence of independently
//! prepared placements. All coordinates remain relative to that first base.

use std::path::Path;

use crate::layout::{BoundaryRef, InkExtent, LayoutReport, Rect, RectRef, RootSize};
use crate::operation::{self, OperationOptions};
use crate::output::{PngOptions, PngSizing};
use crate::{Canvas, Error, Output, Plot, Result};

use super::fixed::FixedSource;
use super::{
    CompositionSource, ImageAsset, ImageRendering, ObjectFit, ObjectPosition, PlacedContent,
    Placement,
};
use crate::decorations::legend::build::SharedLegendBuilds;

/// Options for one final composition.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ComposeOptions {
    /// Enlarge the current viewport only for actual new, visible ink.
    pub expand_canvas: bool,
}

/// One completed, immutable composition, retaining its first coordinate frame.
#[derive(Debug, Clone)]
pub struct Composite {
    output: Output,
}

#[derive(Clone)]
pub(crate) enum FrozenBase {
    Native(Output),
    Image(PlacedContent),
}

/// A real closed position in the original native serializer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct PaintCut {
    pub(crate) buffer: usize,
    pub(crate) offset: usize,
}

#[derive(Clone)]
pub(crate) struct FrozenPlacement {
    pub(crate) content: PlacedContent,
    pub(crate) cut: Option<PaintCut>,
    // Later expansions must not uncover parts clipped by an earlier operation.
    pub(crate) clip: Rect,
}

#[derive(Clone)]
pub(crate) struct FrozenComposition {
    pub(crate) base: FrozenBase,
    pub(crate) original: Rect,
    pub(crate) extent: Rect,
    pub(crate) placements: Vec<FrozenPlacement>,
}

impl FrozenComposition {
    fn new(source: FixedSource) -> Result<Self> {
        let (base, original) = match source {
            FixedSource::Frozen { output, .. } => {
                if let Some(composition) = output.scene().composition() {
                    return Ok(composition.clone());
                }
                let original = Rect::new(0., 0., output.width(), output.height())?;
                (FrozenBase::Native(output), original)
            }
            FixedSource::Image(image) => {
                let (width, height) = image.intrinsics().complete().ok_or_else(|| {
                    Error::Data("a flat base needs a definite intrinsic CSS viewport".into())
                })?;
                let original = Rect::new(0., 0., width, height)?;
                let item = PlacedContent::boxed(
                    FixedSource::Image(image),
                    original,
                    ObjectFit::Fill,
                    ObjectPosition::top_left(),
                    ImageRendering::Auto,
                )?;
                item.prepare()?;
                (FrozenBase::Image(item), original)
            }
            FixedSource::Empty => {
                return Err(Error::Data(
                    "a composition base cannot be a known-empty fragment without a viewport".into(),
                ));
            }
        };
        Ok(Self {
            base,
            original,
            extent: original,
            placements: Vec::new(),
        })
    }

    pub(crate) fn base_drawn_registry(&self) -> Option<&crate::elements::drawn::DrawnRegistry> {
        match &self.base {
            FrozenBase::Native(output) => output.scene().drawn_registry(),
            FrozenBase::Image(_) => None,
        }
    }

    pub(crate) fn report(&self) -> Option<&LayoutReport> {
        match &self.base {
            FrozenBase::Native(output) => output.layout_report().ok(),
            FrozenBase::Image(_) => None,
        }
    }

    pub(crate) fn rect(&self, reference: &RectRef) -> Result<Rect> {
        if *reference == RectRef::viewport() {
            return Ok(self.original);
        }
        self.report()
            .ok_or_else(|| Error::Data("flat image base has no native layout rectangles".into()))?
            .rect(reference)
    }

    pub(crate) fn project_point(
        &self,
        point: &crate::layout::ProjectedPosition,
        panel: Option<&crate::layout::PanelPath>,
        x_axis: Option<&crate::coordinates::AxisRef>,
        y_axis: Option<&crate::coordinates::AxisRef>,
    ) -> Result<(f64, f64)> {
        operation::checkpoint()?;
        let registry = self.base_drawn_registry().ok_or_else(|| {
            Error::Data(
                "PlacePoint::project requires a native target output with a scientific projection; pass an explicit CSS point for external images".into(),
            )
        })?;
        let resolve_panel = |panel: Option<&crate::layout::PanelPath>| -> Result<&crate::elements::drawn::CapturedPanelProjection> {
            let canonical = panel
                .map(|path| {
                    self.report()
                        .map_or_else(|| Ok(path.clone()), |report| report.canonical_panel(path))
                })
                .transpose()?;
            registry.scientific_panel_projection(canonical.as_ref())
        };
        let css = match point {
            crate::layout::ProjectedPosition::Data(position) => {
                resolve_panel(panel)?.project_position_css(position, x_axis, y_axis)?
            }
            crate::layout::ProjectedPosition::Text(position) => {
                let crate::text::position::Position::Coordinates(x, y) = &position.0 else {
                    return Err(Error::Data(
                        "PlacePoint::project does not accept TextPosition::corner; pass explicit TextPosition::new(x, y) coordinates or use PlacePoint::on(RectRef::plot_area(...), Anchor::...)"
                            .into(),
                    ));
                };
                if let (
                    None,
                    crate::text::position::Coordinate::Figure(fx),
                    crate::text::position::Coordinate::Figure(fy),
                ) = (panel, &x.0, &y.0)
                {
                    let css_x = self.original.left() + fx.get() * self.original.width();
                    let css_y = self.original.top() + (1.0 - fy.get()) * self.original.height();
                    if !css_x.is_finite() || !css_y.is_finite() {
                        return Err(Error::Data(
                            "projected placement coordinates are not finite".into(),
                        ));
                    }
                    (css_x, css_y)
                } else {
                    resolve_panel(panel)?.project_text_coordinates_css(
                        x,
                        y,
                        self.original,
                        x_axis,
                        y_axis,
                    )?
                }
            }
        };
        operation::checkpoint()?;
        Ok(css)
    }

    fn boundary(&self, boundary: &BoundaryRef) -> Result<PaintCut> {
        let report = self
            .report()
            .ok_or_else(|| Error::Data("flat image base has no native paint boundaries".into()))?;
        if !report.boundaries().contains(boundary) {
            return Err(Error::Data(
                "paint boundary does not identify an actual unique adjacent pair in the base"
                    .into(),
            ));
        }
        let batch = if let Some(ahead) = boundary.ahead() {
            report
                .paint_order()
                .iter()
                .find(|batch| batch.reference() == ahead)
        } else {
            report
                .paint_order()
                .iter()
                .find(|batch| Some(batch.reference()) == boundary.behind())
        }
        .ok_or_else(|| Error::Render("accepted paint boundary has no captured batch".into()))?;
        Ok(PaintCut {
            buffer: batch.buffer,
            offset: if boundary.ahead().is_some() {
                batch.range.start
            } else {
                batch.range.end
            },
        })
    }

    fn add<'a>(
        &mut self,
        items: impl IntoIterator<Item = (Placement, Option<&'a crate::Theme>)>,
        expand: bool,
        builds: &SharedLegendBuilds,
    ) -> Result<()> {
        let first = self.placements.len();
        let mut extent = self.extent;
        let mut unresolved = Vec::new();
        for (index, (item, parent_theme)) in items.into_iter().enumerate() {
            operation::checkpoint()?;
            let prepared = (|| {
                let cut = item
                    .boundary()
                    .map(|boundary| self.boundary(boundary))
                    .transpose()?;
                let content = item.prepare(
                    |reference| self.rect(reference),
                    |point, panel, x_axis, y_axis| self.project_point(point, panel, x_axis, y_axis),
                    parent_theme,
                    self.report(),
                    self.base_drawn_registry(),
                    builds,
                )?;
                if expand && !content.is_empty() {
                    if let Some(possible) = content.object.intersection(content.frame) {
                        if !extent.contains(possible) {
                            match content.exact_ink(possible)? {
                                InkExtent::Empty => {}
                                InkExtent::Bounds(bounds) => extent = extent.union(bounds),
                                InkExtent::Unknown => {
                                    crate::data::source::reserve_source(&mut unresolved, 1)?;
                                    unresolved.push((index, possible));
                                }
                            }
                        }
                    }
                }
                Ok(FrozenPlacement {
                    content,
                    cut,
                    clip: self.extent,
                })
            })()
            .map_err(|error: Error| error.with_prefix(&format!("placement {index}")))?;
            crate::data::source::reserve_source(&mut self.placements, 1)?;
            self.placements.push(prepared);
        }
        if let Some((index, _)) = unresolved
            .into_iter()
            .find(|(_, possible)| !extent.contains(*possible))
        {
            return Err(Error::Render(format!("placement {index}: cannot determine actual visible ink required to expand the canvas for this source").into()));
        }
        // Validate the resulting actual viewport before making it observable.
        RootSize::new(extent.width(), extent.height()).dimensions()?;
        self.extent = extent;
        for item in &mut self.placements[first..] {
            item.clip = extent;
        }
        Ok(())
    }

    pub(crate) fn size(&self) -> RootSize {
        if self.extent == self.original {
            if let FrozenBase::Native(output) = &self.base {
                return output.scene().size();
            }
        }
        RootSize::new(self.extent.width(), self.extent.height())
    }

    pub(crate) fn is_flat_base(&self) -> bool {
        matches!(self.base, FrozenBase::Image(_))
    }

    pub(crate) fn origin(&self) -> (f64, f64) {
        let positive = |value: f64| if value == 0. { 0. } else { -value };
        (positive(self.extent.left()), positive(self.extent.top()))
    }

    pub(crate) fn validate_preserve_text(&self) -> Result<()> {
        match &self.base {
            FrozenBase::Native(output) => output.scene().validate_preserve_text()?,
            FrozenBase::Image(content) => content.validate_preserve_text()?,
        }
        for item in &self.placements {
            item.content.validate_preserve_text()?;
        }
        Ok(())
    }

    pub(crate) fn font_substitutions(&self, substitutions: &mut Vec<super::ImageFontSubstitution>) {
        match &self.base {
            FrozenBase::Native(output) => output
                .scene()
                .collect_image_font_substitutions(substitutions),
            FrozenBase::Image(content) => content.font_substitutions(substitutions),
        }
        for item in &self.placements {
            item.content.font_substitutions(substitutions);
        }
    }

    pub(crate) fn exact_ink(&self, clip: Rect) -> Result<InkExtent> {
        let clip = Rect::new(
            clip.left() + self.extent.left(),
            clip.top() + self.extent.top(),
            clip.width(),
            clip.height(),
        )?;
        let mut ink = match &self.base {
            FrozenBase::Native(output) => output.scene().exact_ink(clip)?,
            FrozenBase::Image(content) => content.exact_ink(clip)?,
        };
        let mut unresolved = if ink == InkExtent::Unknown {
            ink = InkExtent::Empty;
            self.original.intersection(clip)
        } else {
            None
        };
        for item in &self.placements {
            operation::checkpoint()?;
            let Some(local) = clip.intersection(item.clip) else {
                continue;
            };
            let Some(possible) = item
                .content
                .frame
                .intersection(item.content.object)
                .and_then(|possible| possible.intersection(local))
            else {
                continue;
            };
            if let InkExtent::Bounds(known) = ink {
                // Any possible contribution entirely inside the proven ink
                // bounds cannot change the extrema of their union.
                if known.contains(possible) {
                    continue;
                }
            }
            match item.content.exact_ink(local)? {
                InkExtent::Unknown => {
                    unresolved = Some(unresolved.map_or(possible, |prior| prior.union(possible)));
                }
                proven => ink = ink.union(proven),
            }
        }
        if let Some(possible) = unresolved {
            if !matches!(ink, InkExtent::Bounds(bounds) if bounds.contains(possible)) {
                return Ok(InkExtent::Unknown);
            }
        }
        match ink {
            InkExtent::Bounds(rect) => Ok(InkExtent::Bounds(Rect::new(
                rect.left() - self.extent.left(),
                rect.top() - self.extent.top(),
                rect.width(),
                rect.height(),
            )?)),
            other => Ok(other),
        }
    }
}

impl Composite {
    /// Compose ordered items on a base, with its original viewport unchanged.
    pub fn new(
        base: impl TryInto<CompositionSource, Error: Into<Error>>,
        items: impl IntoIterator<Item = Placement>,
    ) -> Result<Self> {
        Self::with_options(base, items, ComposeOptions::default())
    }

    /// Compose using the requested viewport policy.
    pub fn with_options(
        base: impl TryInto<CompositionSource, Error: Into<Error>>,
        items: impl IntoIterator<Item = Placement>,
        options: ComposeOptions,
    ) -> Result<Self> {
        Self::with_operation(base, items, options, &OperationOptions::default())
    }

    /// Compose one independent request, retaining cancellation through capture
    /// and all new item preparations.
    pub fn with_operation(
        base: impl TryInto<CompositionSource, Error: Into<Error>>,
        items: impl IntoIterator<Item = Placement>,
        options: ComposeOptions,
        operation_options: &OperationOptions,
    ) -> Result<Self> {
        operation::run(operation_options, || {
            let base = base.try_into().map_err(Into::into)?;
            Self::prepare(base, items, options, None)
        })
    }

    pub(crate) fn prepare(
        base: CompositionSource,
        items: impl IntoIterator<Item = Placement>,
        options: ComposeOptions,
        parent_theme: Option<&crate::Theme>,
    ) -> Result<Self> {
        let builds = SharedLegendBuilds::default();
        Self::prepare_with_builds(base, items, options, parent_theme, &builds)
    }

    pub(crate) fn prepare_with_builds(
        base: CompositionSource,
        items: impl IntoIterator<Item = Placement>,
        options: ComposeOptions,
        parent_theme: Option<&crate::Theme>,
        builds: &SharedLegendBuilds,
    ) -> Result<Self> {
        let base = base.prepare(None, None, None, None, None, builds)?;
        Ok(Self {
            output: Output::new(prepare_scene(
                base,
                items.into_iter().map(|item| (item, parent_theme)),
                options,
                builds,
            )?),
        })
    }

    /// Put one independently prepared item into an actual reserved slot.
    pub fn in_slot(
        base: impl TryInto<CompositionSource, Error: Into<Error>>,
        item: impl TryInto<CompositionSource, Error: Into<Error>>,
        row: usize,
        column: usize,
    ) -> Result<Self> {
        Self::new(base, [Placement::in_slot(item, row, column)?])
    }

    /// Borrow the complete frozen output, without preparing or converting it.
    pub fn output(&self) -> &Output {
        &self.output
    }

    /// Final CSS width.
    pub fn width(&self) -> f64 {
        self.output.width()
    }
    /// Final CSS height.
    pub fn height(&self) -> f64 {
        self.output.height()
    }

    /// The original native base's accepted report, if it has one.
    pub fn layout_report(&self) -> Result<&LayoutReport> {
        self.output.layout_report()
    }

    fn plan(&self) -> &FrozenComposition {
        self.output.scene().composition().expect("composite scene")
    }

    /// Position of the original base's top-left in this completed output.
    pub fn base_origin_in_output(&self) -> (f64, f64) {
        self.plan().origin()
    }

    /// The chain's default PNG sampling when no sizing was requested.
    pub fn default_png_sizing(&self) -> PngSizing {
        if self.plan().is_flat_base() {
            PngSizing::Source
        } else {
            PngOptions::default().sizing
        }
    }

    /// Publish the completed outlined SVG.
    pub fn svg(&self, path: impl AsRef<Path>) -> Result<Output> {
        self.output.svg(path)
    }
    /// Publish outlined SVG using this call's operation options.
    pub fn svg_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Output> {
        self.output.svg_with_operation(path, options)
    }
    /// Publish with actual retained text.
    pub fn svg_preserve_text(&self, path: impl AsRef<Path>) -> Result<Output> {
        self.output.svg_preserve_text(path)
    }
    /// Publish retained text using this call's operation options.
    pub fn svg_preserve_text_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Output> {
        self.output.svg_preserve_text_with_operation(path, options)
    }
    /// Extract one frozen native vector fragment by birth identity (`ElementRef`) from this composition's base (`01a`).
    pub fn drawn_element(
        &self,
        reference: &crate::elements::ElementRef,
    ) -> Result<crate::elements::DrawnElement> {
        self.output.drawn_element(reference)
    }

    /// Extract one frozen native vector fragment restricted to one exact source [`crate::layout::PanelPath`] (`01a`).
    pub fn drawn_element_in(
        &self,
        panel: &crate::layout::PanelPath,
        reference: &crate::elements::ElementRef,
    ) -> Result<crate::elements::DrawnElement> {
        self.output.drawn_element_in(panel, reference)
    }

    /// Extract one frozen native vector fragment using a stable `36a` recipe selector.
    pub fn select_drawn(
        &self,
        selector: &crate::elements::DrawnSelector,
    ) -> Result<crate::elements::DrawnElement> {
        self.output.select_drawn(selector)
    }

    /// Publish with the chain's default PNG sampling (1× for a flat base,
    /// 300 DPI for a native base).
    pub fn png(&self, path: impl AsRef<Path>) -> Result<Output> {
        self.png_with_operation(path, &OperationOptions::default())
    }
    /// Publish the default PNG with operation options.
    pub fn png_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Output> {
        self.save_with_operation(path, crate::output::Format::png(), options)
    }
    /// Publish an explicit PNG sampling/encoding request.
    pub fn png_with_options(&self, path: impl AsRef<Path>, options: PngOptions) -> Result<Output> {
        self.output.png_with_options(path, options)
    }
    /// Publish explicit device sizing with this call's operation options.
    pub fn png_with_options_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: PngOptions,
        operation: &OperationOptions,
    ) -> Result<Output> {
        self.output
            .png_with_options_with_operation(path, options, operation)
    }
    /// Publish a source-sized PNG.
    pub fn png_preview(&self, path: impl AsRef<Path>) -> Result<Output> {
        self.output.png_preview(path)
    }
    /// Publish a source-sized PNG using this call's operation options.
    pub fn png_preview_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Output> {
        self.output.png_preview_with_operation(path, options)
    }
}

fn prepare_scene<'a>(
    base: FixedSource,
    items: impl IntoIterator<Item = (Placement, Option<&'a crate::Theme>)>,
    options: ComposeOptions,
    builds: &SharedLegendBuilds,
) -> Result<crate::scene::RenderedScene> {
    operation::phase(crate::errors::OperationPhase::Prepare)?;
    let mut plan = FrozenComposition::new(base)?;
    plan.add(items, options.expand_canvas, builds)?;
    let size = plan.size();
    let report = plan.report().cloned();
    operation::phase(crate::errors::OperationPhase::Freeze)?;
    let finalized = crate::render::svg_backend::FinalizedSvgOutput::from_composition(size, plan)?;
    let mut scene = crate::scene::RenderedScene::new(size, Some(finalized))?;
    if let Some(report) = report {
        scene = scene.with_layout_report(report);
    }
    operation::phase(crate::errors::OperationPhase::Publish)?;
    Ok(scene)
}

pub(crate) fn append_slot_placements<'a>(
    base: Output,
    items: impl IntoIterator<Item = (Placement, &'a crate::Theme)>,
    builds: &SharedLegendBuilds,
) -> Result<crate::scene::RenderedScene> {
    prepare_scene(
        FixedSource::frozen(base),
        items.into_iter().map(|(item, parent)| (item, Some(parent))),
        ComposeOptions::default(),
        builds,
    )
}

impl From<Composite> for CompositionSource {
    fn from(composite: Composite) -> Self {
        composite.output.into()
    }
}
impl From<&Composite> for CompositionSource {
    fn from(composite: &Composite) -> Self {
        composite.output().into()
    }
}

/// Compose items on a base, using the same operation as the receiver method.
pub fn compose(
    base: impl TryInto<CompositionSource, Error: Into<Error>>,
    items: impl IntoIterator<Item = Placement>,
) -> Result<Composite> {
    Composite::new(base, items)
}

macro_rules! compose_methods {
    () => {
        /// Compose independently prepared items on this base.
        pub fn compose(&self, items: impl IntoIterator<Item = Placement>) -> Result<Composite> {
            Composite::new(self, items)
        }
        /// Compose using an explicit viewport policy.
        pub fn compose_with_options(
            &self,
            items: impl IntoIterator<Item = Placement>,
            options: ComposeOptions,
        ) -> Result<Composite> {
            Composite::with_options(self, items, options)
        }
        /// Compose with this call's cancellation and viewport policy.
        pub fn compose_with_operation(
            &self,
            items: impl IntoIterator<Item = Placement>,
            options: ComposeOptions,
            operation: &OperationOptions,
        ) -> Result<Composite> {
            Composite::with_operation(self, items, options, operation)
        }
    };
}
impl<K: crate::kind::Marker> Plot<K> {
    compose_methods!();
}
impl Canvas {
    compose_methods!();
}
impl crate::recipe::RecipeFigure {
    compose_methods!();
}
impl Output {
    compose_methods!();
}
impl ImageAsset {
    compose_methods!();
}
impl Composite {
    compose_methods!();
}
