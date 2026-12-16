//! Opaque terminal output handle.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::operation::OperationOptions;
use crate::scene::RenderedScene;
use crate::{
    output::{Format, PngCompression, PngOptions, PngSizing},
    Error,
};

/// Opaque handle to one scene that has already been rendered.
///
/// Each output method borrows this handle, publishes its requested file immediately
/// and returns a shared handle to the same frozen scene for chaining. Publication
/// failure leaves the original handle usable; cloning never renders again.
///
/// Terminal methods complete the final native filename with their conventional
/// lowercase suffix. A filename already ending in the complete expected suffix
/// under ASCII case-insensitive comparison is preserved exactly; otherwise the
/// suffix is appended literally. Other filename text is never interpreted or
/// replaced, so `plot.v1` becomes `plot.v1.svg` and `plot.png` passed to
/// [`Output::svg`] becomes `plot.png.svg`.
///
/// Suffix completion happens only after format conversion succeeds. The caller
/// path must have a filename and must not currently identify a directory. Its
/// parent must already exist.
#[derive(Debug, Clone)]
pub struct Output {
    scene: Arc<RenderedScene>,
}

impl Output {
    pub(crate) fn scene(&self) -> &RenderedScene {
        &self.scene
    }
    pub(crate) fn new(scene: RenderedScene) -> Self {
        Self {
            scene: Arc::new(scene),
        }
    }

    /// Frozen canonical scene width in CSS pixels.
    ///
    /// This is the SVG root width, independent of PNG raster sizing. Inspecting
    /// it does not measure, render, or alter the retained scene.
    #[must_use]
    pub fn width(&self) -> f64 {
        self.scene
            .size()
            .dimensions()
            .expect("frozen scene geometry")
            .0
    }

    /// Frozen canonical scene height in CSS pixels.
    ///
    /// This is the SVG root height, independent of PNG raster sizing. All
    /// chained publications retain the same canonical dimensions.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.scene
            .size()
            .dimensions()
            .expect("frozen scene geometry")
            .1
    }

    /// Original physical size request, if this root was explicitly sized in an
    /// absolute publication unit.
    pub fn physical_size(&self) -> Option<crate::layout::PhysicalSize> {
        self.scene.size().physical_size()
    }

    /// Read the same accepted layout retained by this frozen output.
    pub fn layout_report(&self) -> Result<&crate::layout::LayoutReport, Error> {
        self.scene.layout_report()
    }

    /// Lazily yield custom projection transform identities referenced by captured winning panels.
    ///
    /// Includes custom primary/coordinate transforms and transforms captured from selected
    /// secondary axes. The iterator allocates nothing, preserves panel order, may repeat an
    /// identity used by multiple panels, and can be invoked repeatedly for the same frozen
    /// output.
    pub fn projection_transform_ids(
        &self,
    ) -> impl Iterator<Item = &crate::coordinates::ProjectionTransformId> + '_ {
        self.scene
            .drawn_registry()
            .into_iter()
            .flat_map(crate::elements::drawn::DrawnRegistry::panels)
            .flat_map(|panel| {
                panel
                    .projection
                    .0
                    .custom_transform_ids()
                    .chain(panel.metadata.custom_transform_ids())
            })
    }

    /// Lazily yield custom projection transform identities referenced by one
    /// captured panel at `panel`, without copying or re-rendering the output.
    pub fn projection_transform_ids_in(
        &self,
        panel: &crate::layout::PanelPath,
    ) -> Result<impl Iterator<Item = &crate::coordinates::ProjectionTransformId> + '_, Error> {
        let canonical = self.layout_report()?.canonical_panel_cow(panel)?;
        let registry = self
            .scene()
            .drawn_registry()
            .ok_or_else(|| Error::Data("output has no native panel projection registry".into()))?;
        let captured = registry.panel_projection(&canonical)?;
        Ok(captured
            .projection
            .0
            .custom_transform_ids()
            .chain(captured.metadata.custom_transform_ids()))
    }

    /// Yield custom projection transform identities needed by one captured
    /// panel's selected content axes, validating the selection against that
    /// panel without evaluating callbacks. Unselected secondary axes and other
    /// panels are excluded.
    pub fn projection_transform_ids_for_content_axes_in(
        &self,
        panel: &crate::layout::PanelPath,
        x_axis: Option<&crate::coordinates::AxisRef>,
        y_axis: Option<&crate::coordinates::AxisRef>,
        explicit_axes: &[crate::coordinates::AxisRef],
    ) -> Result<Vec<&crate::coordinates::ProjectionTransformId>, Error> {
        let canonical = self.layout_report()?.canonical_panel_cow(panel)?;
        let registry = self
            .scene()
            .drawn_registry()
            .ok_or_else(|| Error::Data("output has no native panel projection registry".into()))?;
        let captured = registry.panel_projection(&canonical)?;
        let selected = captured.select_axes(x_axis, y_axis)?;
        captured.selected_projection_transform_ids(&selected, explicit_axes)
    }

    /// Read the selected local metrics and page geometry of a native root
    /// slot (including Canvas headers), text element or layer with one
    /// unambiguous text placement. Narrow repeated labels by original row
    /// and panel as needed.
    /// An absent role is an error. A hidden role has no lines, while a fully
    /// clipped role keeps its lines and has no visible bounds. This reads
    /// the frozen output even if its original configuration has since changed.
    pub fn text_metrics(
        &self,
        target: impl Into<crate::TextTarget>,
    ) -> crate::Result<crate::TextMetrics> {
        self.read_text_metrics(&target.into(), None)
    }

    /// Restrict a text query to one actual owner, including a Plot's own
    /// title, subtitle or caption and a TextPanel's title or body.
    /// Canvas names resolve to their frozen anchors; covered cells are
    /// not owners. A scale reference's panel or an existing occurrence
    /// restriction on an element reference must agree.
    pub fn text_metrics_in(
        &self,
        panel: &crate::layout::PanelPath,
        target: impl Into<crate::TextTarget>,
    ) -> crate::Result<crate::TextMetrics> {
        self.read_text_metrics(&target.into(), Some(panel))
    }

    fn read_text_metrics(
        &self,
        target: &crate::TextTarget,
        panel: Option<&crate::layout::PanelPath>,
    ) -> crate::Result<crate::TextMetrics> {
        use crate::text::target::SelectedText;
        let (scene, occurrence, origin) = self.scene.resolve_text(target, panel)?;
        match occurrence.selected {
            SelectedText::Hidden(size) => crate::TextMetrics::hidden(size),
            SelectedText::Placed(command) => {
                crate::TextMetrics::from_command(&command, scene, origin, &occurrence.scopes)
            }
        }
    }

    /// Extract the clipped, unioned solid vector outline of one frozen native text
    /// target in page CSS pixels (`+x` right, `+y` down from the output top left).
    ///
    /// Preserves true quadratic and cubic Bézier curves, counters, math rules and
    /// decorations without internal seams, reflow, font rediscovery or SVG readback.
    /// Hidden, whitespace-only, phantom or fully clipped text returns an empty
    /// [`crate::elements::Path2D`]; transparent paint and zero-opacity ancestor
    /// groups still return their repaintable geometry. The frozen [`Output`] remains
    /// unchanged and reusable even if extraction fails.
    pub fn text_outline(
        &self,
        target: impl Into<crate::TextTarget>,
    ) -> crate::Result<crate::elements::Path2D> {
        self.text_outline_with_operation(
            target,
            crate::text::OutlineSpace::Page,
            &OperationOptions::default(),
        )
    }

    /// Extract one frozen native text outline in the requested coordinate [`crate::text::OutlineSpace`].
    pub fn text_outline_with(
        &self,
        target: impl Into<crate::TextTarget>,
        space: crate::text::OutlineSpace,
    ) -> crate::Result<crate::elements::Path2D> {
        self.text_outline_with_operation(target, space, &OperationOptions::default())
    }

    /// Extract one frozen native text outline under the supplied operation options.
    pub fn text_outline_with_operation(
        &self,
        target: impl Into<crate::TextTarget>,
        space: crate::text::OutlineSpace,
        options: &OperationOptions,
    ) -> crate::Result<crate::elements::Path2D> {
        crate::operation::run(options, || {
            self.read_text_outline(&target.into(), None, space)
        })
    }

    /// Extract one frozen native text outline in page CSS pixels restricted to one
    /// exact owning [`crate::layout::PanelPath`].
    pub fn text_outline_in(
        &self,
        panel: &crate::layout::PanelPath,
        target: impl Into<crate::TextTarget>,
    ) -> crate::Result<crate::elements::Path2D> {
        self.text_outline_in_with_operation(
            panel,
            target,
            crate::text::OutlineSpace::Page,
            &OperationOptions::default(),
        )
    }

    /// Extract one frozen native text outline restricted to one owning
    /// [`crate::layout::PanelPath`] in the requested coordinate [`crate::text::OutlineSpace`].
    pub fn text_outline_in_with(
        &self,
        panel: &crate::layout::PanelPath,
        target: impl Into<crate::TextTarget>,
        space: crate::text::OutlineSpace,
    ) -> crate::Result<crate::elements::Path2D> {
        self.text_outline_in_with_operation(panel, target, space, &OperationOptions::default())
    }

    /// Extract one frozen native text outline restricted to one owning
    /// [`crate::layout::PanelPath`] under the supplied operation options.
    pub fn text_outline_in_with_operation(
        &self,
        panel: &crate::layout::PanelPath,
        target: impl Into<crate::TextTarget>,
        space: crate::text::OutlineSpace,
        options: &OperationOptions,
    ) -> crate::Result<crate::elements::Path2D> {
        crate::operation::run(options, || {
            self.read_text_outline(&target.into(), Some(panel), space)
        })
    }

    /// Extract in the caller's operation, including when resolving a recipe path.
    pub(crate) fn read_text_outline(
        &self,
        target: &crate::TextTarget,
        panel: Option<&crate::layout::PanelPath>,
        space: crate::text::OutlineSpace,
    ) -> crate::Result<crate::elements::Path2D> {
        use crate::errors::OperationPhase;
        use crate::text::target::SelectedText;
        let (scene, occurrence, origin) = self.scene.resolve_text(target, panel)?;
        match occurrence.selected {
            SelectedText::Hidden(_) => Ok(crate::elements::Path2D::new()),
            SelectedText::Placed(command) => {
                crate::operation::phase(OperationPhase::Write)?;
                crate::text::outline::extract_outline(
                    &command,
                    scene,
                    origin,
                    &occurrence.scopes,
                    space,
                )
            }
        }
    }

    /// Extract one immutable, self-contained frozen vector fragment from this rendered
    /// native [`Output`] strictly by birth identity (`01a`).
    ///
    /// Never runs user callbacks, statistics, or data projections, and never matches
    /// foreign references by sibling name. For a multi-facet declaration, pass an
    /// explicit panel via [`Self::drawn_element_in`].
    pub fn drawn_element(
        &self,
        reference: &crate::elements::ElementRef,
    ) -> Result<crate::elements::DrawnElement, Error> {
        let registry = self.scene.drawn_registry().ok_or_else(|| {
            Error::Data(
                "cannot extract a native drawn element from a flat or non-native output".into(),
            )
        })?;
        registry.get(reference, None)
    }

    /// Extract one frozen native vector fragment restricted to one exact source [`crate::layout::PanelPath`] (`01a`).
    pub fn drawn_element_in(
        &self,
        panel: &crate::layout::PanelPath,
        reference: &crate::elements::ElementRef,
    ) -> Result<crate::elements::DrawnElement, Error> {
        let registry = self.scene.drawn_registry().ok_or_else(|| {
            Error::Data(
                "cannot extract a native drawn element from a flat or non-native output".into(),
            )
        })?;
        let canonical = match self.scene.layout_report() {
            Ok(report) => Some(report.canonical_panel(panel)?),
            Err(_) => None,
        };
        registry.get(reference, Some(canonical.as_ref().unwrap_or(panel)))
    }

    /// Extract one frozen native vector fragment using a stable `36a` recipe selector.
    pub fn select_drawn(
        &self,
        selector: &crate::elements::DrawnSelector,
    ) -> Result<crate::elements::DrawnElement, Error> {
        let registry = self.scene.drawn_registry().ok_or_else(|| {
            Error::Data(
                "cannot select a native drawn element from a flat or non-native output".into(),
            )
        })?;
        if let (Some(panel), Ok(report)) = (selector.panel.as_ref(), self.scene.layout_report()) {
            let canonical = report.canonical_panel(panel)?;
            if &canonical != panel {
                let resolved = selector.clone().panel(canonical);
                return registry.select(&resolved);
            }
        }
        registry.select(selector)
    }

    /// Actual font substitutions made for external SVG image text during
    /// this scene's preparation. Reading the records never selects fonts.
    pub fn image_font_substitutions(&self) -> Vec<crate::composition::ImageFontSubstitution> {
        let mut substitutions = Vec::new();
        self.scene
            .collect_image_font_substitutions(&mut substitutions);
        substitutions
    }

    /// Publish a self-contained outlined SVG atomically.
    ///
    /// After text outlining succeeds, the final native filename is completed
    /// with `.svg`. A complete ASCII case-insensitive match such as `.SVG` is
    /// preserved exactly; otherwise `.svg` is appended without interpreting an
    /// existing extension.
    pub fn svg(&self, path: impl AsRef<Path>) -> Result<Self, Error> {
        self.svg_with_operation(path, &OperationOptions::default())
    }

    /// Publish outlined SVG under the supplied operation options.
    pub fn svg_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Self, Error> {
        self.save_with_operation(path, Format::svg(), options)
    }

    /// Publish SVG with selectable and searchable text atomically.
    ///
    /// The final filename is completed with `.svg` using the literal
    /// suffix rule documented on [`Output`].
    pub fn svg_preserve_text(&self, path: impl AsRef<Path>) -> Result<Self, Error> {
        self.svg_preserve_text_with_operation(path, &OperationOptions::default())
    }

    /// Publish selectable-text SVG under the supplied operation options.
    pub fn svg_preserve_text_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Self, Error> {
        self.save_with_operation(path, Format::svg().preserve_text(true), options)
    }

    /// Publish a 300-DPI balanced-compression PNG atomically.
    ///
    /// The final native filename is completed with `.png` by
    /// [`Output::png_with_options`] after rasterization succeeds.
    pub fn png(&self, path: impl AsRef<Path>) -> Result<Self, Error> {
        self.png_with_operation(path, &OperationOptions::default())
    }

    /// Publish default PNG with the supplied operation options.
    pub fn png_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Self, Error> {
        self.png_with_options_with_operation(path, PngOptions::default(), options)
    }

    /// Publish a source-sized balanced-compression PNG without density metadata.
    ///
    /// The final native filename is completed with `.png` by
    /// [`Output::png_with_options`] after rasterization succeeds.
    pub fn png_preview(&self, path: impl AsRef<Path>) -> Result<Self, Error> {
        self.png_preview_with_operation(path, &OperationOptions::default())
    }

    /// Publish source-sized PNG with the supplied operation options.
    pub fn png_preview_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Self, Error> {
        self.png_with_options_with_operation(
            path,
            PngOptions {
                sizing: PngSizing::Source,
                compression: PngCompression::Balanced,
            },
            options,
        )
    }

    /// Publish a PNG atomically using the exact caller-provided options.
    ///
    /// After rasterization succeeds, the final native filename is completed
    /// with `.png`. A complete ASCII case-insensitive match such as `.PNG` is
    /// preserved exactly; otherwise `.png` is appended without interpreting an
    /// existing extension.
    pub fn png_with_options(
        &self,
        path: impl AsRef<Path>,
        options: PngOptions,
    ) -> Result<Self, Error> {
        self.png_with_options_with_operation(path, options, &OperationOptions::default())
    }

    /// Publish PNG using the device and cancellation options.
    pub fn png_with_options_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: PngOptions,
        operation: &OperationOptions,
    ) -> Result<Self, Error> {
        self.save_with_operation(path, options, operation)
    }
}

pub(super) fn complete_suffix(path: &Path, expected: &str) -> Result<PathBuf, Error> {
    if path.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "render output path {} identifies a directory",
                path.display()
            ),
        )
        .into());
    }
    let file_name = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("render output path {} has no file name", path.display()),
        )
    })?;
    let encoded = file_name.as_encoded_bytes();
    if encoded
        .get(encoded.len().saturating_sub(expected.len())..)
        .is_some_and(|ending| ending.eq_ignore_ascii_case(expected.as_bytes()))
    {
        return Ok(path.to_path_buf());
    }

    let mut completed = OsString::from(file_name);
    completed.push(expected);
    Ok(path.with_file_name(completed))
}
