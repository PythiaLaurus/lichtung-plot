//! A typed, owned source and its independent placement declaration.

mod scientific;
mod view;
pub(crate) use view::{ClippedView, NativeTarget, NativeViewport};

use std::path::{Path, PathBuf};

use super::fixed::FixedSource;
use super::{ImageAsset, ImageRendering, ObjectFit, ObjectPosition, PlacedContent};
use crate::builder::PlotDescription;
use crate::decorations::legend::build::SharedLegendBuilds;
use crate::layout::{
    Anchor, BoundaryRef, BoxTarget, PlacePoint, Rect, RectRef, RootRequest, TextPanel,
};
use crate::orchestrator::elements_draw::StandaloneDomain;
use crate::{Canvas, Error, Output, Plot, Result};

/// A source accepted by final composition. Native declarations, retained
/// native outputs and sealed local images all retain their actual content.
#[derive(Clone)]
pub struct CompositionSource(
    pub(crate) Source,
    pub(crate) Option<crate::data::DataSourceInfo>,
    // Standalone composition normalizes groups and entries into a Legend.
    // A bound Plot rail still needs the original component role for readback.
    pub(crate) Option<super::GuideRole>,
);

impl CompositionSource {
    pub(super) fn unbound(source: Source) -> Self {
        Self(source, None, None)
    }
}

/// One native panel projection supplier for a placement declaration.
///
/// A bare [`crate::layout::PanelPath`] resolves against the composition's first
/// base. Passing a frozen [`Output`] with a panel reads that output's captured
/// projection independently without copying or replaying its scene.
#[derive(Clone)]
pub struct ProjectionFrom {
    panel: crate::layout::PanelPath,
    output: Option<Output>,
    // Preserve the external binding and its original selector across recapture.
    pub(super) origin: Option<std::sync::Arc<crate::data::DataSourceInfo>>,
}

impl ProjectionFrom {
    pub(crate) fn is_external(&self) -> bool {
        self.output.is_some()
    }

    pub(crate) fn base_panel(&self) -> Option<&crate::layout::PanelPath> {
        self.output.is_none().then_some(&self.panel)
    }

    pub(crate) fn panel(&self) -> &crate::layout::PanelPath {
        &self.panel
    }

    pub(crate) fn output(&self) -> Option<&Output> {
        self.output.as_ref()
    }

    fn captured_panel(&self) -> Result<&crate::elements::drawn::CapturedPanelProjection> {
        let output = self.output().expect("external panel");
        let canonical = output.layout_report()?.canonical_panel_cow(self.panel())?;
        let registry = output
            .scene()
            .drawn_registry()
            .ok_or_else(|| Error::Data("output has no native panel projection registry".into()))?;
        registry.panel_projection(&canonical)
    }
}

impl From<crate::layout::PanelPath> for ProjectionFrom {
    fn from(panel: crate::layout::PanelPath) -> Self {
        Self {
            panel,
            output: None,
            origin: None,
        }
    }
}

impl From<(&Output, crate::layout::PanelPath)> for ProjectionFrom {
    fn from((output, panel): (&Output, crate::layout::PanelPath)) -> Self {
        (output.clone(), panel).into()
    }
}

impl From<(&Output, &crate::layout::PanelPath)> for ProjectionFrom {
    fn from((output, panel): (&Output, &crate::layout::PanelPath)) -> Self {
        (output.clone(), panel.clone()).into()
    }
}

impl From<(Output, crate::layout::PanelPath)> for ProjectionFrom {
    fn from((output, panel): (Output, crate::layout::PanelPath)) -> Self {
        Self {
            output: Some(output),
            ..panel.into()
        }
    }
}

impl From<(Output, &crate::layout::PanelPath)> for ProjectionFrom {
    fn from((output, panel): (Output, &crate::layout::PanelPath)) -> Self {
        (output, panel.clone()).into()
    }
}

#[derive(Clone)]
pub(crate) enum Source {
    Plot(Box<PlotDescription>),
    Canvas(Box<Canvas>),
    Faceted(Box<crate::Faceted>),
    Text(crate::canvas::PanelProse),
    Guide(super::guide::Source),
    Fixed(FixedSource),
    /// Native `Element` / `Layer` / geometry declaration prepared fresh (`01a`).
    Element(Box<crate::elements::ElementSnapshot>),
    /// The single installed declaration of a Canvas placement or Plot float.
    Local(std::sync::Arc<crate::canvas::element_panel::ElementPanelSource>),
    Panel(std::sync::Arc<scientific::ScientificPanel>),
    /// Immutable frozen native fragment extracted from an [`Output`] (`01a`).
    Drawn(crate::elements::DrawnElement),
    /// Shorthand reference resolved strictly against the base [`Output`] (`01a`).
    DrawnRef(crate::elements::ElementRef),
    /// Admitted standalone independent `Axis` or `Ticks` declaration.
    Axis(Box<crate::coordinates::AxisSource>),
}

/// Optional explicit x/y axis selections for a frozen scientific content provider.
#[derive(Clone, Debug, Default)]
pub(crate) struct ContentAxes {
    pub(crate) x: Option<crate::coordinates::AxisRef>,
    pub(crate) y: Option<crate::coordinates::AxisRef>,
}

impl ContentAxes {
    pub(crate) const fn is_empty(&self) -> bool {
        self.x.is_none() && self.y.is_none()
    }
}

#[derive(Clone, Copy)]
struct ContentProjection<'a> {
    from: Option<&'a ProjectionFrom>,
    axes: &'a ContentAxes,
    domain: StandaloneDomain,
}

/// Root-level base view shared by final composition and editable Canvas placements.
pub(crate) struct FullPlacementBase<'a> {
    pub(super) report: Option<&'a crate::layout::LayoutReport>,
    pub(super) registry: Option<&'a crate::elements::drawn::DrawnRegistry>,
    pub(super) captured_legends: Option<&'a crate::decorations::legend::CapturedLegends>,
    pub(super) viewport: crate::layout::Rect,
}

impl<'a> FullPlacementBase<'a> {
    pub(super) fn for_output(output: &'a Output) -> Result<Self> {
        let report = output.layout_report().map_err(|_| {
            Error::Data("external projection_from source output has no native panel layout".into())
        })?;
        let registry = output.scene().drawn_registry().ok_or_else(|| {
            Error::Data(
                "external projection_from requires a native Output source with captured panel projections"
                    .into(),
            )
        })?;
        Ok(Self {
            report: Some(report),
            registry: Some(registry),
            captured_legends: output.scene().captured_legends(),
            viewport: Rect::new(0., 0., output.width(), output.height())?,
        })
    }
}

fn flat_legend_error() -> Error {
    Error::Data(
        "Legend::from_panel(...) and Legend::shared() require a native Output base; a flat SVG, PNG or image has no addressable native legends"
            .into(),
    )
}

fn frozen_legend_from_base(
    report: Option<&crate::layout::LayoutReport>,
    captured: Option<&crate::decorations::legend::CapturedLegends>,
    legend: &crate::guides::Legend,
) -> Result<crate::decorations::legend::FrozenLegend> {
    use crate::guides::LegendSource;
    crate::operation::check()?;
    match legend.source() {
        LegendSource::Groups(_) => Err(Error::Data(
            "independent authored Legend::groups is not a frozen legend route".into(),
        )),
        LegendSource::Shared => {
            let _report = report.ok_or_else(flat_legend_error)?;
            captured
                .and_then(crate::decorations::legend::CapturedLegends::shared)
                .cloned()
                .ok_or_else(|| {
                    Error::Data(
                        "Legend::shared(): base Output has no effective Canvas Shared legend to copy"
                            .into(),
                    )
                })
        }
        LegendSource::Panel(path) => {
            let report = report.ok_or_else(flat_legend_error)?;
            let canonical = report
                .canonical_panel(path)
                .map_err(|error| error.with_prefix(&format!("Legend::from_panel({path:?})")))?;
            if let Some(captured) = captured {
                if let Some(found) = captured.panel(&canonical)? {
                    return Ok(found.clone());
                }
            }
            if report.is_plot_owner(&canonical)? {
                let hint = if captured.is_some_and(|legends| legends.shared().is_some()) {
                    "; use Legend::shared() for this Canvas's shared legend"
                } else {
                    ""
                };
                return Err(Error::Data(
                    format!(
                        "Legend::from_panel({path:?}): Plot at {canonical:?} has no effective PerPlot legend{hint}"
                    )
                    .into(),
                ));
            }
            let Some(role) = report.owner_role(&canonical)? else {
                return Err(Error::Data(
                    format!("Legend::from_panel({path:?}): no actual panel at {canonical:?}")
                        .into(),
                ));
            };
            Err(Error::Data(
                format!(
                    "Legend::from_panel({path:?}): owner at {canonical:?} has layout role {role:?}, not an actual Plot PerPlot legend owner"
                )
                .into(),
            ))
        }
    }
}

/// Share the same typed target projection for final, editable and Plot placements.
/// A pair of figure fractions needs no scientific panel unless one was selected.
pub(crate) fn project_placement_point<'a>(
    point: &crate::layout::ProjectedPosition,
    panel: Option<&crate::layout::PanelPath>,
    x_axis: Option<&crate::coordinates::AxisRef>,
    y_axis: Option<&crate::coordinates::AxisRef>,
    viewport: Rect,
    resolve_panel: impl FnOnce(
        Option<&crate::layout::PanelPath>,
    ) -> Result<&'a crate::elements::drawn::CapturedPanelProjection>,
) -> Result<(f64, f64)> {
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
                let css_x = viewport.left() + fx.get() * viewport.width();
                let css_y = viewport.top() + (1.0 - fy.get()) * viewport.height();
                if !css_x.is_finite() || !css_y.is_finite() {
                    return Err(Error::Data(
                        "projected placement coordinates are not finite".into(),
                    ));
                }
                (css_x, css_y)
            } else {
                resolve_panel(panel)?
                    .project_text_coordinates_css(x, y, viewport, x_axis, y_axis)?
            }
        }
    };
    crate::operation::checkpoint()?;
    Ok(css)
}

fn missing_projection(panel: Option<&crate::layout::PanelPath>) -> Error {
    let error = Error::Data(
        "PlacePoint::project requires a native target output with a scientific projection; pass an explicit CSS point for external images".into(),
    );
    match panel {
        Some(path) => error.at_panel("projected point", path),
        None => error,
    }
}

impl crate::elements::drawn::PlacementBase for FullPlacementBase<'_> {
    fn canonical_panel(
        &self,
        panel: &crate::layout::PanelPath,
    ) -> Result<crate::layout::PanelPath> {
        self.report
            .map_or_else(|| Ok(panel.clone()), |report| report.canonical_panel(panel))
    }

    fn project_point(
        &self,
        point: &crate::layout::ProjectedPosition,
        panel: Option<&crate::layout::PanelPath>,
        x_axis: Option<&crate::coordinates::AxisRef>,
        y_axis: Option<&crate::coordinates::AxisRef>,
    ) -> Result<(f64, f64)> {
        crate::operation::checkpoint()?;
        let registry = self.registry.ok_or_else(|| missing_projection(panel))?;
        let resolve_panel = |panel: Option<&crate::layout::PanelPath>| -> Result<&crate::elements::drawn::CapturedPanelProjection> {
            let canonical = panel
                .map(|path| self.canonical_panel(path))
                .transpose()?;
            registry.scientific_panel_projection(canonical.as_ref())
        };
        project_placement_point(point, panel, x_axis, y_axis, self.viewport, resolve_panel)
    }

    fn panel_projection(
        &self,
        path: &crate::layout::PanelPath,
    ) -> Result<&crate::elements::drawn::CapturedPanelProjection> {
        let registry = self.registry.ok_or_else(|| {
            Error::Data(
                "projection_from requires a native Output base with captured panel projections"
                    .into(),
            )
        })?;
        registry.panel_projection(path)
    }

    fn unique_panel(&self) -> Option<&crate::elements::drawn::CapturedPanelProjection> {
        self.registry.and_then(|registry| registry.unique_panel())
    }

    fn panel_count(&self) -> usize {
        self.registry.map_or(0, |registry| registry.panels().len())
    }

    fn drawn_element(
        &self,
        reference: &crate::elements::ElementRef,
        panel: Option<&crate::layout::PanelPath>,
    ) -> Result<crate::elements::DrawnElement> {
        self.registry
            .ok_or_else(|| {
                Error::Data(
                    "composing an ElementRef shorthand requires a native Output base with drawn captures"
                        .into(),
                )
            })?
            .get(reference, panel)
    }

    fn frozen_legend(
        &self,
        legend: &crate::guides::Legend,
    ) -> Result<crate::decorations::legend::FrozenLegend> {
        frozen_legend_from_base(self.report, self.captured_legends, legend)
    }
}

/// Resolved frozen base views for one actual Plot occurrence's floating
/// components.
pub(crate) struct PlotFloatingOccurrence<'a> {
    report: &'a crate::layout::LayoutReport,
    host_panel: crate::layout::PanelPath,
    scope_prefix: crate::layout::PanelPath,
    partition: Option<crate::layout::PanelPath>,
    captured: Option<&'a crate::elements::drawn::CapturedPanelProjection>,
    context: &'a crate::canvas::CanvasPlacementContext<'a>,
    origin: crate::layout::Rect,
    projections: &'a crate::elements::drawn::ProjectionIndex,
}

impl<'a> PlotFloatingOccurrence<'a> {
    // A cell, free panel or inset addresses suppliers relative to its
    // immediate parent, both during staged edits and at render time.
    fn prefix(host: &crate::layout::PanelPath) -> crate::layout::PanelPath {
        host.steps()
            .split_last()
            .map_or_else(crate::layout::PanelPath::root, |(_, parent)| {
                crate::layout::PanelPath::from_steps(parent)
            })
    }

    pub(crate) fn resolve(
        context: &'a crate::canvas::CanvasPlacementContext<'_>,
        plot_panel: &crate::layout::PanelPath,
        declaring_panel: &crate::layout::PanelPath,
        connector_frame: Option<crate::layout::PixelRect>,
    ) -> Result<Self> {
        let report = context
            .report
            .ok_or_else(|| Error::Render("missing layout for floating Plot component".into()))?;
        let host_panel = report.canonical_panel(plot_panel)?;
        // A connector has a common layout owner, which may have no
        // projection itself. Both endpoints are local to that owner.
        let scope_prefix = if connector_frame.is_some() {
            declaring_panel.clone()
        } else {
            Self::prefix(declaring_panel)
        };
        let partition = (&host_panel != declaring_panel).then(|| declaring_panel.clone());
        let projections = context.projections.ok_or_else(|| {
            Error::Render(
                "prepared plot occurrence has no projection index for its floating components"
                    .into(),
            )
        })?;
        let (captured, origin) = if let Some(frame) = connector_frame {
            (None, Rect::from_panel(frame, report.viewport().height())?)
        } else {
            (
                Some(projections.panel_projection(context.panels, &scope_prefix, &host_panel)?),
                report.rect(&crate::layout::RectRef::plot_area(host_panel.clone()))?,
            )
        };
        Ok(Self {
            report,
            host_panel,
            scope_prefix,
            partition,
            captured,
            context,
            origin,
            projections,
        })
    }

    pub(crate) fn prepare(
        &self,
        placement: &Placement,
        parent_theme: &crate::Theme,
        builds: &SharedLegendBuilds,
    ) -> Result<PlacedContent> {
        placement.clone().prepare(
            |reference| self.resolve_rect(reference),
            Some(parent_theme),
            Some(self),
            self.raw_origin(),
            builds,
            None,
        )
    }

    fn canonical_panel(
        &self,
        panel: &crate::layout::PanelPath,
    ) -> Result<crate::layout::PanelPath> {
        if panel.is_root() {
            return Ok(self.host_panel.clone());
        }
        let prefix = Self::supplier_prefix(&self.scope_prefix, self.partition.as_ref(), panel);
        self.report.canonical_panel(&prefix.prefixed(panel))
    }

    /// Resolve a borrowed path before the layout report exists. The caller
    /// supplies the exact registered occurrence for an empty reference.
    pub(crate) fn relative_supplier(
        declaring: &crate::layout::PanelPath,
        partitioned: bool,
        path: &crate::layout::PanelPath,
    ) -> crate::layout::PanelPath {
        let prefix = Self::prefix(declaring);
        Self::supplier_prefix(&prefix, partitioned.then_some(declaring), path).prefixed(path)
    }

    // One facet step is Plot-local. A named or positioned anchor still
    // starts at the enclosing Canvas, even inside a repeated partition.
    fn supplier_prefix<'p>(
        canvas: &'p crate::layout::PanelPath,
        partition: Option<&'p crate::layout::PanelPath>,
        path: &crate::layout::PanelPath,
    ) -> &'p crate::layout::PanelPath {
        if matches!(
            path.steps().first(),
            Some(crate::layout::PanelStep::Facet(_))
        ) {
            return partition.unwrap_or(canvas);
        }
        canvas
    }

    pub(crate) fn raw_origin(&self) -> (f64, f64) {
        (self.origin.left(), self.origin.top())
    }

    pub(crate) fn canonical_rect(&self, reference: &RectRef) -> Result<RectRef> {
        reference.canonical_paths(&|path| self.canonical_panel(path))
    }

    pub(crate) fn resolve_rect(&self, reference: &RectRef) -> Result<Rect> {
        self.report.rect(&self.canonical_rect(reference)?)
    }
}

impl crate::elements::drawn::PlacementBase for PlotFloatingOccurrence<'_> {
    fn canonical_panel(
        &self,
        panel: &crate::layout::PanelPath,
    ) -> Result<crate::layout::PanelPath> {
        PlotFloatingOccurrence::canonical_panel(self, panel)
    }

    fn project_point(
        &self,
        point: &crate::layout::ProjectedPosition,
        panel: Option<&crate::layout::PanelPath>,
        x_axis: Option<&crate::coordinates::AxisRef>,
        y_axis: Option<&crate::coordinates::AxisRef>,
    ) -> Result<(f64, f64)> {
        crate::operation::checkpoint()?;
        project_placement_point(
            point,
            panel,
            x_axis,
            y_axis,
            self.report.viewport(),
            |target| {
                let captured = if let Some(path) = target {
                    self.panel_projection(&self.canonical_panel(path)?)?
                } else if let Some(captured) = self.captured {
                    captured
                } else {
                    self.panel_projection(&self.host_panel)?
                };
                if !captured.is_scientific() {
                    return Err(Error::Data(
                        format!("panel {:?} has no scientific projection", captured.panel).into(),
                    ));
                }
                Ok(captured)
            },
        )
    }

    fn panel_projection(
        &self,
        path: &crate::layout::PanelPath,
    ) -> Result<&crate::elements::drawn::CapturedPanelProjection> {
        // PlacementBase callers already canonicalized this path. Prefixing it
        // again would select a different supplier in repeated nested mounts.
        self.projections
            .panel_projection(self.context.panels, &self.scope_prefix, path)
    }

    fn unique_panel(&self) -> Option<&crate::elements::drawn::CapturedPanelProjection> {
        self.captured
    }

    fn panel_count(&self) -> usize {
        usize::from(self.captured.is_some())
    }

    fn drawn_element(
        &self,
        _reference: &crate::elements::ElementRef,
        _panel: Option<&crate::layout::PanelPath>,
    ) -> Result<crate::elements::DrawnElement> {
        Err(Error::Data(
            "Plot floating components do not support ElementRef shorthand; pass a drawn element or source declaration"
                .into(),
        ))
    }
}

impl<K: crate::kind::Marker> From<Plot<K>> for CompositionSource {
    fn from(plot: Plot<K>) -> Self {
        Self::unbound(Source::Plot(Box::new(plot.into_description())))
    }
}
impl<K: crate::kind::Marker> From<&Plot<K>> for CompositionSource {
    fn from(plot: &Plot<K>) -> Self {
        Self::unbound(Source::Plot(Box::new(plot.description().clone())))
    }
}
impl From<Canvas> for CompositionSource {
    fn from(canvas: Canvas) -> Self {
        Self::unbound(Source::Canvas(Box::new(canvas)))
    }
}
impl From<&Canvas> for CompositionSource {
    fn from(canvas: &Canvas) -> Self {
        Self::from(canvas.clone())
    }
}
impl From<crate::Faceted> for CompositionSource {
    fn from(root: crate::Faceted) -> Self {
        Self::unbound(Source::Faceted(Box::new(root)))
    }
}
impl From<&crate::Faceted> for CompositionSource {
    fn from(root: &crate::Faceted) -> Self {
        Self::from(root.clone())
    }
}
impl From<TextPanel> for CompositionSource {
    fn from(text: TextPanel) -> Self {
        Self::unbound(Source::Text(text.into()))
    }
}
impl From<&TextPanel> for CompositionSource {
    fn from(text: &TextPanel) -> Self {
        Self::from(text.clone())
    }
}
impl TryFrom<crate::plots::Cell> for CompositionSource {
    type Error = Error;
    fn try_from(cell: crate::plots::Cell) -> crate::Result<Self> {
        Ok(cell.into_component_table()?.into())
    }
}

impl TryFrom<&crate::plots::Cell> for CompositionSource {
    type Error = Error;
    fn try_from(cell: &crate::plots::Cell) -> crate::Result<Self> {
        Self::try_from(cell.clone())
    }
}

impl TryFrom<crate::Text> for CompositionSource {
    type Error = Error;
    fn try_from(text: crate::Text) -> Result<Self> {
        Ok(Self::unbound(Source::Text(
            crate::canvas::PanelProse::body_only(text)?,
        )))
    }
}
impl TryFrom<&crate::Text> for CompositionSource {
    type Error = Error;
    fn try_from(text: &crate::Text) -> Result<Self> {
        Self::try_from(text.clone())
    }
}
impl TryFrom<crate::guides::Legend> for CompositionSource {
    type Error = Error;
    fn try_from(legend: crate::guides::Legend) -> Result<Self> {
        Ok(Self::unbound(Source::Guide(super::guide::Source::Legend(
            legend,
        ))))
    }
}
impl TryFrom<&crate::guides::Legend> for CompositionSource {
    type Error = Error;
    fn try_from(legend: &crate::guides::Legend) -> Result<Self> {
        Self::try_from(legend.clone())
    }
}
impl TryFrom<crate::guides::LegendGroup> for CompositionSource {
    type Error = Error;
    fn try_from(group: crate::guides::LegendGroup) -> Result<Self> {
        let legend = crate::guides::Legend::groups([group])?;
        Ok(Self(
            Source::Guide(super::GuideSource::Legend(legend)),
            None,
            Some(super::GuideRole::Group),
        ))
    }
}
impl TryFrom<&crate::guides::LegendGroup> for CompositionSource {
    type Error = Error;
    fn try_from(group: &crate::guides::LegendGroup) -> Result<Self> {
        Self::try_from(group.clone())
    }
}
impl TryFrom<crate::guides::LegendEntry> for CompositionSource {
    type Error = Error;
    fn try_from(entry: crate::guides::LegendEntry) -> Result<Self> {
        let group = crate::guides::LegendGroup::entries([entry])?;
        let legend = crate::guides::Legend::groups([group])?;
        Ok(Self(
            Source::Guide(super::GuideSource::Legend(legend)),
            None,
            Some(super::GuideRole::Entry),
        ))
    }
}
impl TryFrom<&crate::guides::LegendEntry> for CompositionSource {
    type Error = Error;
    fn try_from(entry: &crate::guides::LegendEntry) -> Result<Self> {
        Self::try_from(entry.clone())
    }
}
impl TryFrom<crate::guides::LegendSymbol> for CompositionSource {
    type Error = Error;
    fn try_from(symbol: crate::guides::LegendSymbol) -> Result<Self> {
        crate::operation::check()?;
        if symbol.0.is_empty() {
            return Err(Error::Data(
                "a legend symbol requires at least one part".into(),
            ));
        }
        Ok(Self::unbound(Source::Guide(super::guide::Source::Symbol(
            symbol,
        ))))
    }
}
impl TryFrom<&crate::guides::LegendSymbol> for CompositionSource {
    type Error = Error;
    fn try_from(symbol: &crate::guides::LegendSymbol) -> Result<Self> {
        Self::try_from(symbol.clone())
    }
}
impl From<Output> for CompositionSource {
    fn from(output: Output) -> Self {
        Self::unbound(Source::Fixed(FixedSource::frozen(output)))
    }
}
impl From<&Output> for CompositionSource {
    fn from(output: &Output) -> Self {
        Self::from(output.clone())
    }
}
impl From<ImageAsset> for CompositionSource {
    fn from(asset: ImageAsset) -> Self {
        Self::unbound(Source::Fixed(FixedSource::Image(asset)))
    }
}
impl From<&ImageAsset> for CompositionSource {
    fn from(asset: &ImageAsset) -> Self {
        Self::from(asset.clone())
    }
}
impl From<crate::elements::ElementSnapshot> for CompositionSource {
    fn from(snapshot: crate::elements::ElementSnapshot) -> Self {
        Self::unbound(Source::Element(Box::new(snapshot)))
    }
}
impl From<&crate::elements::ElementSnapshot> for CompositionSource {
    fn from(snapshot: &crate::elements::ElementSnapshot) -> Self {
        Self::from(snapshot.clone())
    }
}
impl From<crate::Element> for CompositionSource {
    fn from(element: crate::Element) -> Self {
        Self::from(crate::elements::ElementSnapshot::Element(element))
    }
}
impl From<&crate::Element> for CompositionSource {
    fn from(element: &crate::Element) -> Self {
        Self::from(element.clone())
    }
}
impl From<crate::Layer> for CompositionSource {
    fn from(layer: crate::Layer) -> Self {
        Self::from(crate::elements::ElementSnapshot::Layer(layer))
    }
}
impl From<&crate::Layer> for CompositionSource {
    fn from(layer: &crate::Layer) -> Self {
        Self::from(layer.clone())
    }
}
macro_rules! geometry_source {
    ($($ty:ty),+ $(,)?) => {$(
        impl From<$ty> for CompositionSource {
            fn from(value: $ty) -> Self {
                Self::from(crate::elements::ElementSnapshot::from(value))
            }
        }
        impl From<&$ty> for CompositionSource {
            fn from(value: &$ty) -> Self {
                Self::from(value.clone())
            }
        }
    )+};
}
geometry_source!(
    crate::elements::GuideSpec,
    crate::elements::Path2D,
    crate::elements::Polygon,
    crate::elements::MultiPolygon,
    crate::elements::Geometry2D,
);
impl From<crate::elements::DrawnElement> for CompositionSource {
    fn from(piece: crate::elements::DrawnElement) -> Self {
        Self::unbound(Source::Drawn(piece))
    }
}
impl From<&crate::elements::DrawnElement> for CompositionSource {
    fn from(piece: &crate::elements::DrawnElement) -> Self {
        Self::from(piece.clone())
    }
}
impl From<crate::elements::ElementRef> for CompositionSource {
    fn from(reference: crate::elements::ElementRef) -> Self {
        Self::unbound(Source::DrawnRef(reference))
    }
}
impl From<&crate::elements::ElementRef> for CompositionSource {
    fn from(reference: &crate::elements::ElementRef) -> Self {
        Self::from(reference.clone())
    }
}
impl TryFrom<crate::coordinates::Axis> for CompositionSource {
    type Error = Error;
    fn try_from(axis: crate::coordinates::Axis) -> Result<Self> {
        Ok(Self::unbound(Source::Axis(Box::new(axis.admit()?))))
    }
}
impl TryFrom<&crate::coordinates::Axis> for CompositionSource {
    type Error = Error;
    fn try_from(axis: &crate::coordinates::Axis) -> Result<Self> {
        Self::try_from(axis.clone())
    }
}
impl TryFrom<crate::coordinates::Ticks> for CompositionSource {
    type Error = Error;
    fn try_from(ticks: crate::coordinates::Ticks) -> Result<Self> {
        Ok(Self::unbound(Source::Axis(Box::new(ticks.admit()?))))
    }
}
impl TryFrom<&crate::coordinates::Ticks> for CompositionSource {
    type Error = Error;
    fn try_from(ticks: &crate::coordinates::Ticks) -> Result<Self> {
        Self::try_from(ticks.clone())
    }
}

macro_rules! local_source {
    ($($ty:ty),+ $(,)?) => {$(
        impl TryFrom<$ty> for CompositionSource {
            type Error = Error;
            fn try_from(path: $ty) -> Result<Self> {
                Ok(ImageAsset::read_path(path.as_ref())?.into())
            }
        }
    )+};
}
local_source!(&str, String, &Path, PathBuf, &PathBuf);

impl Source {
    fn into_snapshot(self) -> Result<Box<crate::elements::ElementSnapshot>> {
        match self {
            Self::Element(snapshot) => Ok(snapshot),
            Self::Local(source) => Ok(Box::new(crate::elements::ElementSnapshot::Element(
                source.root().try_snapshot()?,
            ))),
            _ => unreachable!("expected a loose declaration or a local element"),
        }
    }
}

impl CompositionSource {
    pub(super) fn append_placements<'a>(
        &'a self,
        placements: &mut Vec<&'a Placement>,
    ) -> Result<()> {
        use crate::{
            layout::{fit::reserve_growth, PanelPath, PlotComponents},
            CanvasPlacementDeclaration,
        };
        fn append_plot<'a>(
            placements: &mut Vec<&'a Placement>,
            scopes: Vec<(PanelPath, PlotComponents<'a>)>,
        ) -> Result<()> {
            for (_, views) in scopes {
                for placement in views.placements() {
                    crate::operation::check()?;
                    reserve_growth(placements, 1, "composition placement declarations")?;
                    placements.push(placement);
                }
            }
            Ok(())
        }
        let canvas = match &self.0 {
            Source::Plot(source) => return append_plot(placements, source.component_scopes()?),
            Source::Canvas(canvas) => canvas.as_ref(),
            Source::Faceted(faceted) => &faceted.canvas,
            _ => return Ok(()),
        };
        for declaration in canvas.placement_declarations()? {
            match declaration {
                CanvasPlacementDeclaration::Free { placement, .. } => {
                    crate::operation::check()?;
                    reserve_growth(placements, 1, "composition placement declarations")?;
                    placements.push(placement);
                }
                CanvasPlacementDeclaration::Plot { scopes, .. } => append_plot(placements, scopes)?,
                CanvasPlacementDeclaration::Frozen { .. } => {}
            }
        }
        Ok(())
    }

    // Check source/option compatibility at admission, before preparation
    // would resolve a supplier or run any user callbacks.
    fn validate_projection(&self, projection: &ProjectionFrom) -> Result<()> {
        let message = match &self.0 {
            Source::Element(_) | Source::Local(_) if self.is_responsive_element() => {
                "projection_from cannot be applied to a responsive Element group layout"
            }
            Source::Element(_) | Source::Local(_) | Source::Panel(_) => return Ok(()),
            Source::DrawnRef(_) if !projection.is_external() => return Ok(()),
            Source::DrawnRef(_) => {
                "external projection_from cannot be applied to a frozen ElementRef shorthand"
            }
            Source::Drawn(_) => {
                "projection_from cannot be applied to an already frozen DrawnElement"
            }
            Source::Axis(_) => {
                "projection_from cannot be applied to a standalone axis or tick band"
            }
            Source::Fixed(_)
            | Source::Plot(_)
            | Source::Canvas(_)
            | Source::Faceted(_)
            | Source::Text(_)
            | Source::Guide(_) => {
                "projection_from applies only to native Element/Layer declarations or ElementRef"
            }
        };
        Err(Error::Data(message.into()))
    }

    fn content_projection<'a>(
        &self,
        from: Option<&'a ProjectionFrom>,
        axes: &'a ContentAxes,
    ) -> Result<ContentProjection<'a>> {
        let domain = match &self.0 {
            Source::Panel(_) | Source::Element(_) if from.is_some() || !axes.is_empty() => {
                StandaloneDomain::Provider
            }
            Source::Element(snapshot) => StandaloneDomain::declaration(snapshot)?,
            Source::Panel(panel) => panel.domain,
            _ => StandaloneDomain::Local,
        };
        Ok(ContentProjection { from, axes, domain })
    }

    pub(super) fn prepare_base(
        self,
        builds: &SharedLegendBuilds,
        picks: Option<&mut crate::elements::picking::PickCollector>,
    ) -> Result<FixedSource> {
        let axes = ContentAxes::default();
        let projection = self.content_projection(None, &axes)?;
        self.prepare(None, None, projection, None, builds, picks)
    }

    fn prepare(
        self,
        constraint: Option<RootRequest>,
        parent_theme: Option<&crate::Theme>,
        projection: ContentProjection<'_>,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        builds: &SharedLegendBuilds,
        picks: Option<&mut crate::elements::picking::PickCollector>,
    ) -> Result<FixedSource> {
        use crate::orchestrator::root::RootSource;
        if !projection.axes.is_empty() && !matches!(self.0, Source::Element(_) | Source::Panel(_)) {
            return Err(Error::Data(
                "Placement::x_axis/y_axis requires native scientific Element/Layer content".into(),
            ));
        }
        let canonical_projection_from = || {
            projection
                .from
                .map(|projection| match base {
                    Some(base) => base.canonical_panel(projection.panel()),
                    None => Ok(projection.panel().clone()),
                })
                .transpose()
        };
        match self.0 {
            Source::Fixed(source) => Ok(source),
            Source::Drawn(piece) => piece.placement_source(picks),
            Source::DrawnRef(reference) => {
                let base = base.ok_or_else(|| {
                    Error::Data(
                        "composing an ElementRef shorthand requires a native Output base with drawn captures"
                            .into(),
                    )
                })?;
                let canonical = canonical_projection_from()?;
                let piece = base.drawn_element(&reference, canonical.as_ref())?;
                piece.placement_source(picks)
            }
            source @ (Source::Element(_) | Source::Panel(_) | Source::Local(_)) => {
                Self::prepare_element(source, projection, base, constraint, parent_theme, picks)
            }
            Source::Plot(plot) => {
                let mut plot = *plot;
                if let Some(request) = constraint {
                    plot.set_sizing_request(request);
                }
                if let Some(parent) = parent_theme {
                    plot.inherit_composition_theme(parent);
                }
                Ok(FixedSource::frozen(Output::new(
                    crate::orchestrator::render_scene_with_builds(
                        RootSource::Plot(&plot),
                        builds,
                        picks,
                    )?,
                )))
            }
            Source::Canvas(canvas) => {
                Self::prepare_canvas(*canvas, constraint, parent_theme, builds, picks)
            }
            Source::Faceted(root) => {
                Self::prepare_canvas(root.canvas, constraint, parent_theme, builds, picks)
            }
            Source::Text(text) => {
                super::text::prepare(text, constraint, parent_theme, builds, picks)
                    .map(FixedSource::frozen)
            }
            Source::Guide(guide) => {
                let guide = match guide {
                    super::guide::Source::Legend(legend)
                        if !matches!(legend.source(), crate::guides::LegendSource::Groups(_)) =>
                    {
                        let base = base.ok_or_else(|| {
                            Error::Data(
                                "Legend::from_panel(...) and Legend::shared() require a native Output base"
                                    .into(),
                            )
                        })?;
                        super::guide::Source::Frozen(base.frozen_legend(&legend)?)
                    }
                    other => other,
                };
                super::guide::prepare(guide, constraint, parent_theme, builds, picks)
                    .map(FixedSource::frozen)
            }
            Source::Axis(axis_source) => crate::canvas::standalone_axis::prepare_standalone_axis(
                axis_source.as_ref(),
                constraint,
                parent_theme,
                base,
                picks,
            ),
        }
    }

    fn prepare_canvas(
        mut canvas: Canvas,
        constraint: Option<RootRequest>,
        parent_theme: Option<&crate::Theme>,
        builds: &SharedLegendBuilds,
        picks: Option<&mut crate::elements::picking::PickCollector>,
    ) -> Result<FixedSource> {
        use crate::orchestrator::root::RootSource;
        if let Some(request) = constraint {
            canvas.set_sizing_request(request);
        }
        if let Some(parent) = parent_theme {
            if canvas.get_theme().is_none() {
                canvas = canvas.theme(parent.clone());
            }
        }
        Ok(FixedSource::frozen(Output::new(
            crate::orchestrator::render_scene_with_builds(
                RootSource::Canvas(&canvas),
                builds,
                picks,
            )?,
        )))
    }

    fn prepare_content(
        input: crate::orchestrator::elements_draw::StandaloneInput<'_>,
        projection: ContentProjection<'_>,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        constraint: Option<RootRequest>,
        parent_theme: Option<&crate::Theme>,
        picks: Option<&mut crate::elements::picking::PickCollector>,
    ) -> Result<crate::orchestrator::elements_draw::StandaloneOutput> {
        let supplier_base = projection
            .from
            .and_then(ProjectionFrom::output)
            .map(FullPlacementBase::for_output)
            .transpose()?;
        let content_base = match supplier_base.as_ref() {
            Some(base) => Some(base as &dyn crate::elements::drawn::PlacementBase),
            None => base,
        };
        let canonical = projection
            .from
            .map(|projection| match content_base {
                Some(base) => base.canonical_panel(projection.panel()),
                None => Ok(projection.panel().clone()),
            })
            .transpose()?;
        crate::orchestrator::elements_draw::AuthoredElementsSnapshot::prepare_standalone_snapshot(
            projection.domain,
            input,
            canonical.as_ref(),
            projection.axes,
            content_base,
            constraint,
            parent_theme,
            picks,
        )
    }

    fn prepare_element(
        source: Source,
        projection: ContentProjection<'_>,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        constraint: Option<RootRequest>,
        parent_theme: Option<&crate::Theme>,
        picks: Option<&mut crate::elements::picking::PickCollector>,
    ) -> Result<FixedSource> {
        use crate::elements::{ElementSnapshot, LayerDeclaration};
        use crate::orchestrator::elements_draw::{AuthoredElementsSnapshot, StandaloneInput};
        if let Source::Panel(panel) = source {
            if panel.host.added_layers_spec().is_empty() {
                return Err(Error::Data(
                    "removed scientific panel has no declaration".into(),
                ));
            }
            return Self::prepare_frozen_content(
                StandaloneInput::Frozen(&panel.host),
                projection,
                base,
                constraint,
                parent_theme,
                picks,
            );
        }
        let snapshot = source.into_snapshot()?;
        match snapshot.as_ref() {
            ElementSnapshot::Element(el) if el.has_component_layout() => {
                let ElementSnapshot::Element(el) = *snapshot else {
                    unreachable!()
                };
                return AuthoredElementsSnapshot::prepare_standalone_responsive_element(
                    el,
                    constraint,
                    parent_theme,
                    picks,
                );
            }
            ElementSnapshot::Element(el) if el.has_component_layout_in_tree() => {
                return Err(Error::Data(
                    "responsive Element group layout must be the root standalone local Element group".into(),
                ));
            }
            ElementSnapshot::Layer(layer)
                if matches!(
                    &layer.declaration,
                    LayerDeclaration::Authored(authored)
                        if authored.elements.iter().any(crate::Element::has_component_layout_in_tree)
                ) =>
            {
                return Err(Error::Data(
                    "responsive Element group layout is only supported on standalone local Element panels, not authored layers".into(),
                ));
            }
            _ => {}
        }
        Self::prepare_frozen_content(
            StandaloneInput::Detached(snapshot),
            projection,
            base,
            constraint,
            parent_theme,
            picks,
        )
    }

    fn prepare_frozen_content(
        input: crate::orchestrator::elements_draw::StandaloneInput<'_>,
        projection: ContentProjection<'_>,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        constraint: Option<RootRequest>,
        parent_theme: Option<&crate::Theme>,
        picks: Option<&mut crate::elements::picking::PickCollector>,
    ) -> Result<FixedSource> {
        use crate::orchestrator::elements_draw::StandaloneOutput;
        match Self::prepare_content(input, projection, base, constraint, parent_theme, picks)? {
            StandaloneOutput::Frozen(source) => Ok(source),
            StandaloneOutput::Empty => Ok(FixedSource::Empty),
            StandaloneOutput::Mounted(_) => unreachable!("detached content"),
        }
    }

    fn is_fixed(&self) -> bool {
        matches!(
            self.0,
            Source::Fixed(_) | Source::Drawn(_) | Source::DrawnRef(_)
        )
    }

    fn takes_allocation(
        &self,
        projection: ContentProjection<'_>,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
    ) -> bool {
        if let Source::Local(source) = &self.0 {
            return source.root().viewport.is_none() && source.root().has_component_layout();
        }
        if let Source::Panel(panel) = &self.0 {
            let Some(entry) = panel.host.added_layers_spec().first() else {
                return false;
            };
            return match entry.as_authored() {
                None => {
                    projection.from.is_none() && base.is_none_or(|base| base.panel_count() == 0)
                }
                Some(layer) => {
                    projection.domain == StandaloneDomain::BoundLayer
                        && !(layer.elements.len() == 1 && layer.elements[0].viewport.is_some())
                }
            };
        }
        let Source::Element(snapshot) = &self.0 else {
            return !self.is_fixed();
        };
        if self.has_explicit_viewport() {
            return false;
        }
        match snapshot.as_ref() {
            crate::elements::ElementSnapshot::Element(el) => {
                el.has_component_layout() || projection.domain == StandaloneDomain::BoundLayer
            }
            crate::elements::ElementSnapshot::Layer(layer) => match layer.declaration {
                crate::elements::LayerDeclaration::Primary(..) => {
                    projection.from.is_none() && base.is_none_or(|base| base.panel_count() == 0)
                }
                _ => projection.domain == StandaloneDomain::BoundLayer,
            },
        }
    }

    fn has_explicit_viewport(&self) -> bool {
        match &self.0 {
            Source::Local(source) => source.root().viewport.is_some(),
            Source::Element(snap) => match snap.as_ref() {
                crate::elements::ElementSnapshot::Element(el) => el.viewport.is_some(),
                crate::elements::ElementSnapshot::Layer(layer) => matches!(
                    &layer.declaration,
                    crate::elements::LayerDeclaration::Authored(al)
                        if al.elements.len() == 1 && al.elements[0].viewport.is_some()
                ),
            },
            _ => false,
        }
    }

    fn is_image(&self) -> bool {
        matches!(self.0, Source::Fixed(FixedSource::Image(_)))
    }

    fn supports_content_axes(&self) -> bool {
        if let Source::Panel(panel) = &self.0 {
            return panel.supports_axes;
        }
        let Source::Element(snapshot) = &self.0 else {
            return false;
        };
        match snapshot.as_ref() {
            crate::elements::ElementSnapshot::Layer(layer) => match &layer.declaration {
                crate::elements::LayerDeclaration::Primary(..)
                | crate::elements::LayerDeclaration::Points(_)
                | crate::elements::LayerDeclaration::BarPoints(_) => true,
                crate::elements::LayerDeclaration::Authored(authored) => {
                    crate::orchestrator::elements_draw::layer_uses_data_bindings(authored)
                }
            },
            crate::elements::ElementSnapshot::Element(element) => {
                crate::orchestrator::elements_draw::element_uses_data_space(element, None)
                    || element.closed_env.as_ref().is_some_and(|env| {
                        env.authored_layer.as_deref().is_some_and(
                            crate::orchestrator::elements_draw::layer_uses_data_bindings,
                        )
                    })
            }
        }
    }

    fn is_responsive_element(&self) -> bool {
        if let Source::Local(source) = &self.0 {
            return source.root().has_component_layout();
        }
        matches!(
            &self.0,
            Source::Element(snapshot)
                if matches!(
                    snapshot.as_ref(),
                    crate::elements::ElementSnapshot::Element(el)
                        if el.has_component_layout()
                )
        )
    }

    fn is_standalone_axis(&self) -> bool {
        matches!(self.0, Source::Axis(_))
    }
}

#[derive(Clone)]
pub(super) enum Target {
    Connector,
    At(PlacePoint),
    Box(BoxTarget),
}

pub(super) enum ResolvedTarget {
    Connector(Box<crate::Element>),
    At((f64, f64)),
    Box(Rect),
}

/// An owned item and a placement in the original base scene's CSS coordinates.
/// One placement chooses a point, box or dual-target connector; its optional boundary is independent
/// of its geometric target.
#[derive(Clone)]
#[must_use]
pub struct Placement {
    pub(super) source: CompositionSource,
    pub(super) target: Target,
    pub(super) fit: Option<ObjectFit>,
    pub(super) position: Option<ObjectPosition>,
    pub(super) anchor: Option<Anchor>,
    pub(super) requested: [Option<f64>; 2],
    pub(super) rendering: Option<ImageRendering>,
    pub(super) boundary: Option<BoundaryRef>,
    pub(super) projection_from: Option<ProjectionFrom>,
    pub(super) content_axes: ContentAxes,
}

impl std::fmt::Debug for Placement {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Placement").finish_non_exhaustive()
    }
}

impl Placement {
    pub(super) fn new(source: CompositionSource, target: Target) -> Self {
        Self {
            source,
            target,
            fit: None,
            position: None,
            anchor: None,
            requested: [None, None],
            rendering: None,
            boundary: None,
            projection_from: None,
            content_axes: ContentAxes::default(),
        }
    }

    /// Connect two targets against this composition's first base.
    pub fn connector(element: crate::Element) -> Result<Self> {
        element.validate_connector()?;
        Ok(Self::new(element.into(), Target::Connector))
    }

    fn source_element(&self) -> Option<&crate::Element> {
        match &self.source.0 {
            Source::Element(snapshot) => match snapshot.as_ref() {
                crate::elements::ElementSnapshot::Element(el) => Some(el),
                _ => None,
            },
            Source::Local(source) => Some(source.root()),
            _ => None,
        }
    }

    /// The dual-target declaration, retaining the authored endpoints and stroke.
    #[must_use]
    pub fn get_connector(&self) -> Option<&crate::Element> {
        self.source_element()
            .filter(|_| matches!(self.target, Target::Connector))
    }

    /// Place a source by its own viewport anchor.
    pub fn at(
        item: impl TryInto<CompositionSource, Error: Into<Error>>,
        at: impl TryInto<PlacePoint, Error: Into<Error>>,
    ) -> Result<Self> {
        Ok(Self::new(
            item.try_into().map_err(Into::into)?,
            Target::At(at.try_into().map_err(Into::into)?),
        ))
    }

    /// Fit a source into a real CSS rectangle or a frozen layout reference.
    pub fn boxed(
        item: impl TryInto<CompositionSource, Error: Into<Error>>,
        target: impl TryInto<BoxTarget, Error: Into<Error>>,
    ) -> Result<Self> {
        Ok(Self::new(
            item.try_into().map_err(Into::into)?,
            Target::Box(target.try_into().map_err(Into::into)?),
        ))
    }

    /// Use the complete allocated footprint of an actual reserved anchor.
    pub fn in_slot(
        item: impl TryInto<CompositionSource, Error: Into<Error>>,
        row: usize,
        column: usize,
    ) -> Result<Self> {
        Self::boxed(item, RectRef::slot(row, column))
    }

    /// Bind a reserved-slot placement to the [`crate::layout::PanelPath`] of its owning Grid.
    ///
    /// Rejects non-slot placements rather than ignoring the owner.
    pub fn slot_owner(mut self, owner: impl Into<crate::layout::PanelPath>) -> Result<Self> {
        match &mut self.target {
            Target::Box(target) => target.set_slot_owner(owner.into())?,
            Target::Connector | Target::At(_) => {
                return Err(Error::Data(
                    "Placement::slot_owner is only valid on a reserved-slot placement".into(),
                ))
            }
        }
        Ok(self)
    }

    /// Set an explicit fixed-source fitting policy for this box.
    pub fn fit(mut self, fit: ObjectFit) -> Self {
        self.fit = Some(fit);
        self
    }
    /// Set the object's position within its box.
    pub fn position(mut self, position: ObjectPosition) -> Self {
        self.position = Some(position);
        self
    }
    /// Choose the source viewport point for an at-placement.
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = Some(anchor);
        self
    }
    /// Request an at-placement width in CSS pixels.
    pub fn width(mut self, width: f64) -> Self {
        self.requested[0] = Some(width);
        self
    }
    /// Request an at-placement height in CSS pixels.
    pub fn height(mut self, height: f64) -> Self {
        self.requested[1] = Some(height);
        self
    }
    /// Request an at-placement size in CSS pixels.
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.requested = [Some(width), Some(height)];
        self
    }
    /// Set the sampling policy for an image source.
    pub fn image_rendering(mut self, rendering: ImageRendering) -> Self {
        self.rendering = Some(rendering);
        self
    }
    /// Use a real closed boundary of the original native base.
    pub fn at_boundary(mut self, boundary: BoundaryRef) -> Self {
        self.boundary = Some(boundary);
        self
    }

    /// Validate one Plot-attached floating placement without a base scene.
    ///
    /// Plot components reuse ordinary [`Placement`] preparation, but boundary
    /// insertion and reserved Canvas slots belong to explicit editable/frozen
    /// Canvas placement rather than a single Plot.
    pub(crate) fn validate_plot_component(&self) -> Result<()> {
        self.validate()?;
        if self.boundary.is_some() {
            return Err(Error::Data(
                "Plot floating components do not support a paint boundary; use final composition for boundary insertion"
                    .into(),
            ));
        }
        let mut reserved_slot = false;
        self.visit_target_rect_refs(&mut |reference| {
            reserved_slot |= reference.reservation_slot().is_some();
        });
        if reserved_slot {
            return Err(Error::Data(
                "Plot floating components do not support reserved-slot targets".into(),
            ));
        }
        if matches!(self.source.0, Source::DrawnRef(_)) {
            return Err(Error::Data(
                "Plot floating components do not support ElementRef shorthand; pass a drawn element or source declaration"
                    .into(),
            ));
        }
        Ok(())
    }

    /// Borrow the frozen projection of one native base panel when preparing a
    /// standalone declaration (or narrow a multi-facet [`crate::elements::ElementRef`] shorthand) (`01a`).
    ///
    /// A bare [`crate::layout::PanelPath`] resolves against the composition's first
    /// base. Pass `(&output, panel)` to use another frozen [`Output`]'s captured
    /// projection independently. The declaration retains the supplier for preparation;
    /// the finished composition does not replay its scene.
    pub fn projection_from(mut self, projection: impl Into<ProjectionFrom>) -> Self {
        self.projection_from = Some(projection.into());
        self
    }

    pub(crate) fn paints_frozen(&self) -> bool {
        !matches!(&self.source.0, Source::Fixed(FixedSource::Image(_)))
    }

    pub(crate) fn with_source(&self, source: CompositionSource) -> Self {
        Self {
            source,
            target: self.target.clone(),
            fit: self.fit,
            position: self.position,
            anchor: self.anchor,
            requested: self.requested,
            rendering: self.rendering,
            boundary: self.boundary.clone(),
            projection_from: self.projection_from.clone(),
            content_axes: self.content_axes.clone(),
        }
    }

    /// Select the actual horizontal scientific axis of the frozen content provider.
    ///
    /// Accepts [`crate::coordinates::AxisRef`] (e.g. `AxisRef::X`, `AxisRef::secondary(...)`)
    /// or [`crate::coordinates::AxisSide`] (shorthand for `AxisRef::secondary(side, 0)`).
    ///
    /// This is independent of [`PlacePoint::project`] axis selection. Accepts
    /// the primary `x` axis or a horizontal secondary axis; floating and
    /// vertical axes, non-scientific content, and responsive groups are rejected.
    pub fn x_axis(mut self, axis: impl Into<crate::coordinates::AxisRef>) -> Result<Self> {
        let axis = axis.into();
        Self::validate_content_axis(&self.source, &axis, true)?;
        self.content_axes.x = Some(axis);
        Ok(self)
    }

    /// Select the actual vertical scientific axis of the frozen content provider.
    ///
    /// Accepts [`crate::coordinates::AxisRef`] (e.g. `AxisRef::Y`, `AxisRef::secondary(...)`)
    /// or [`crate::coordinates::AxisSide`] (shorthand for `AxisRef::secondary(side, 0)`).
    ///
    /// Accepts the primary `y` axis or a vertical secondary axis; floating and
    /// horizontal axes, non-scientific content, and responsive groups are rejected.
    pub fn y_axis(mut self, axis: impl Into<crate::coordinates::AxisRef>) -> Result<Self> {
        let axis = axis.into();
        Self::validate_content_axis(&self.source, &axis, false)?;
        self.content_axes.y = Some(axis);
        Ok(self)
    }

    pub(super) fn validate_axis_direction(
        axis: &crate::coordinates::AxisRef,
        horizontal: bool,
    ) -> Result<()> {
        let name = if horizontal { "x_axis" } else { "y_axis" };
        match axis {
            crate::coordinates::AxisRef::Floating(_) => {
                return Err(Error::Data(
                    format!(
                        "Placement::{name} requires a scientific axis, not a floating axis"
                    )
                    .into(),
                ))
            }
            crate::coordinates::AxisRef::X if !horizontal => {
                return Err(Error::Data(
                    format!(
                        "Placement::{name} axis has the wrong orientation; expected a vertical scientific axis"
                    )
                    .into(),
                ))
            }
            crate::coordinates::AxisRef::Y if horizontal => {
                return Err(Error::Data(
                    format!(
                        "Placement::{name} axis has the wrong orientation; expected a horizontal scientific axis"
                    )
                    .into(),
                ))
            }
            crate::coordinates::AxisRef::Secondary { side, .. }
                if side.is_horizontal() != horizontal =>
            {
                return Err(Error::Data(
                    format!(
                        "Placement::{name} axis has the wrong orientation; expected a {} scientific axis",
                        if horizontal { "horizontal" } else { "vertical" }
                    )
                    .into(),
                ))
            }
            _ => {}
        }
        Ok(())
    }

    fn validate_content_axis(
        source: &CompositionSource,
        axis: &crate::coordinates::AxisRef,
        horizontal: bool,
    ) -> Result<()> {
        Self::validate_axis_direction(axis, horizontal)?;
        if source.is_responsive_element() {
            return Err(Error::Data(
                "Placement::x_axis/y_axis cannot be applied to a responsive Element group layout"
                    .into(),
            ));
        }
        if !source.supports_content_axes() {
            return Err(Error::Data(
                "Placement::x_axis/y_axis requires native scientific Element/Layer content".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn boundary(&self) -> Option<&BoundaryRef> {
        self.boundary.as_ref()
    }

    pub(crate) fn visit_target_rect_refs(&self, visit: &mut impl FnMut(&RectRef)) {
        match &self.target {
            Target::At(point) => point.visit_rect_refs(visit),
            Target::Box(target) => target.visit_rect_refs(visit),
            Target::Connector => {
                let spec = self
                    .get_connector()
                    .and_then(crate::Element::get_connector)
                    .expect("connector declaration");
                spec.start.visit_rect_refs(visit);
                spec.end.visit_rect_refs(visit);
            }
        }
    }

    pub(crate) fn visit_target_panel_paths(
        &self,
        visit: &mut impl FnMut(&crate::layout::PanelPath),
    ) -> bool {
        match &self.target {
            Target::At(point) => point.visit_panel_paths(visit),
            Target::Box(target) => target.visit_panel_paths(visit),
            Target::Connector => {
                let spec = self
                    .get_connector()
                    .and_then(crate::Element::get_connector)
                    .expect("connector declaration");
                spec.start.visit_panel_paths(visit) | spec.end.visit_panel_paths(visit)
            }
        }
    }

    pub(crate) fn visit_source_panel_paths(
        &self,
        visit: &mut impl FnMut(&crate::layout::PanelPath),
    ) {
        match &self.source.0 {
            Source::Plot(plot) => {
                for grid in plot.grid_lines_spec() {
                    if let Some(reference) = grid.get_axis().borrowed_ref() {
                        visit(&reference.path);
                    }
                }
            }
            Source::Axis(axis) => {
                if let Some(reference) = axis.borrowed_ref() {
                    visit(&reference.path);
                }
            }
            Source::Guide(super::guide::Source::Legend(legend)) => {
                if let crate::guides::LegendSource::Panel(path) = legend.source() {
                    visit(path);
                }
            }
            Source::Guide(super::guide::Source::Symbol(_) | super::guide::Source::Frozen(_))
            | Source::Canvas(_)
            | Source::Faceted(_)
            | Source::Text(_)
            | Source::Fixed(_)
            | Source::Element(_)
            | Source::Panel(_)
            | Source::Local(_)
            | Source::Drawn(_)
            | Source::DrawnRef(_) => {}
        }
    }

    // Only inspect the immediate edge: SharedPayload uses this even for
    // arbitrarily deep chains of Plot-in-Plot placements.
    pub(crate) fn owns_native_root(&self) -> bool {
        matches!(
            self.source.0,
            Source::Plot(_) | Source::Canvas(_) | Source::Faceted(_)
        )
    }

    pub(crate) fn has_recursive_contents(&self) -> bool {
        match &self.source.0 {
            Source::Plot(plot) => plot.payload.has_recursive_contents(),
            Source::Canvas(_) | Source::Faceted(_) => true,
            _ => false,
        }
    }

    pub(crate) fn take_recursive_contents(
        self,
        pending: &mut Vec<crate::composition::release::Pending>,
    ) {
        let source = self.source.0;
        match source {
            Source::Plot(plot) if plot.payload.has_recursive_contents() => {
                pending.push(crate::composition::release::Pending::Plot(
                    (*plot).into_payload(),
                ));
            }
            Source::Canvas(canvas) => {
                (*canvas).take_recursive_contents(pending);
            }
            Source::Faceted(root) => root.canvas.take_recursive_contents(pending),
            _ => {}
        }
    }

    pub(crate) fn projection_from_path(&self) -> Option<&crate::layout::PanelPath> {
        if self.empty_scientific_panel() {
            return None;
        }
        self.projection_from
            .as_ref()
            .and_then(ProjectionFrom::base_panel)
    }

    /// Bind the same local source used by grid and LayoutRect panels. Targets
    /// may project a point; an explicit content projection has its own path.
    pub(crate) fn install_local(self) -> Result<Self> {
        let mut placement =
            self.install_with(crate::canvas::element_panel::ElementPanelSource::new)?;
        placement.source.install_scientific(false)?;
        Ok(placement)
    }

    pub(crate) fn install_connector(element: crate::Element) -> Result<Self> {
        element.validate_connector()?;
        let source = crate::canvas::element_panel::ElementPanelSource::from_component(element);
        Ok(Self::new(
            CompositionSource::unbound(Source::Local(crate::data::source::source_arc(source)?)),
            Target::Connector,
        ))
    }

    pub(crate) fn install_component(self) -> Result<Self> {
        if let Some(link) = self.get_connector() {
            return Self::install_connector(link.try_snapshot()?);
        }
        let mut placement =
            self.install_with(crate::canvas::element_panel::ElementPanelSource::floating)?;
        placement.source.install_scientific(true)?;
        Ok(placement)
    }

    pub(crate) fn component_birth(&self) -> Option<&crate::data::InstanceId> {
        self.local_source()
            .map(|source| &source.root().id)
            .or_else(|| self.scientific_host()?.component_birth())
    }

    fn install_with(
        mut self,
        attach: impl FnOnce(crate::Element) -> Result<crate::canvas::element_panel::ElementPanelSource>,
    ) -> Result<Self> {
        use crate::canvas::element_panel::ElementPanelSource;
        use crate::elements::ElementSnapshot;
        if !matches!(self.source.0, Source::Local(_) | Source::Element(_)) {
            return Ok(self);
        }
        let snapshot = *self.source.0.into_snapshot()?;
        let element = match snapshot {
            ElementSnapshot::Element(el)
                if self.projection_from.is_none()
                    && self.content_axes.is_empty()
                    && ElementPanelSource::accepts(&el)? =>
            {
                el
            }
            other => {
                self.source.0 = Source::Element(Box::new(other));
                return Ok(self);
            }
        };
        self.source.0 = Source::Local(crate::data::source::source_arc(attach(element)?)?);
        Ok(self)
    }

    pub(crate) fn local_source(&self) -> Option<&crate::canvas::element_panel::ElementPanelSource> {
        if let Source::Local(source) = &self.source.0 {
            Some(source)
        } else {
            None
        }
    }

    pub(crate) fn local_source_mut(
        &mut self,
    ) -> Option<&mut crate::canvas::element_panel::ElementPanelSource> {
        if let Source::Local(source) = &mut self.source.0 {
            Some(std::sync::Arc::make_mut(source))
        } else {
            None
        }
    }

    pub(crate) fn live_element_ref(&self) -> Option<&crate::elements::ElementRef> {
        match &self.source.0 {
            Source::DrawnRef(reference) => Some(reference),
            _ => None,
        }
    }

    pub(crate) fn content_borrows_unique_base_projection(&self) -> Result<bool> {
        if self.projection_from.is_some() || self.empty_scientific_panel() {
            return Ok(false);
        }
        Ok(self
            .source
            .content_projection(None, &self.content_axes)?
            .domain
            .uses_provider())
    }

    /// Resolve custom projection transform identities required by this
    /// placement's external frozen supplier without evaluating callbacks.
    ///
    /// Validates the selected provider axes and walks the effective content
    /// transforms to retain only transforms used by declared data. Bindings use
    /// the result to keep only the required supplier callback roots alive.
    #[doc(hidden)]
    pub fn external_projection_transform_ids(
        &self,
    ) -> Result<Vec<crate::coordinates::ProjectionTransformId>> {
        let Some(projection) = self.projection_from.as_ref() else {
            return Ok(Vec::new());
        };
        if !projection.is_external() || self.empty_scientific_panel() {
            return Ok(Vec::new());
        }
        let captured = projection.captured_panel()?;
        let selected =
            captured.select_axes(self.content_axes.x.as_ref(), self.content_axes.y.as_ref())?;
        let installed;
        let snapshot = match &self.source.0 {
            Source::Element(snapshot) => snapshot.as_ref(),
            Source::Panel(panel) => {
                installed = panel.snapshot()?;
                &installed
            }
            _ => return Ok(Vec::new()),
        };
        crate::orchestrator::elements_draw::external_projection_transform_ids(
            snapshot, captured, &selected,
        )
    }

    /// Actual descendant declarations, including mounted Plot children.
    #[doc(hidden)]
    pub fn content_placements(&self) -> Result<Vec<&Placement>> {
        let mut placements = Vec::new();
        self.source.append_placements(&mut placements)?;
        let mut index = 0;
        while let Some(&placement) = placements.get(index) {
            crate::operation::check()?;
            placement.source.append_placements(&mut placements)?;
            index += 1;
        }
        Ok(placements)
    }

    /// Validate this placement's authored options without resolving a base.
    pub fn validate(&self) -> Result<()> {
        if matches!(self.target, Target::Connector) {
            self.get_connector()
                .ok_or_else(|| Error::Data("missing connector declaration".into()))?
                .validate_connector()?;
            if self.fit.is_some()
                || self.position.is_some()
                || self.anchor.is_some()
                || self.requested != [None, None]
                || self.rendering.is_some()
                || self.projection_from.is_some()
                || !self.content_axes.is_empty()
            {
                return Err(Error::Data("Placement::connector accepts only a paint boundary; specify axes and offsets on the two endpoints".into()));
            }
            return Ok(());
        }
        if self
            .source_element()
            .and_then(crate::Element::get_connector)
            .is_some()
        {
            return Err(Error::Data(
                "layout connectors require Placement::connector".into(),
            ));
        }
        if self
            .requested
            .into_iter()
            .flatten()
            .any(|value| !value.is_finite() || value <= 0.)
        {
            return Err(Error::Data(
                "placement dimensions must be positive finite CSS pixels".into(),
            ));
        }
        match self.target {
            Target::At(_) if self.fit.is_some() || self.position.is_some() => {
                return Err(Error::Data(
                    "fit and position require a placement box".into(),
                ))
            }
            Target::Box(_)
                if self.anchor.is_some() || self.requested.iter().any(Option::is_some) =>
            {
                return Err(Error::Data(
                    "anchor, width and height require an at-placement".into(),
                ))
            }
            _ => {}
        }
        if self.rendering.is_some() && !self.source.is_image() {
            return Err(Error::Data(
                "image_rendering requires an image source".into(),
            ));
        }
        if let Some(projection) = &self.projection_from {
            self.source.validate_projection(projection)?;
        }
        if !self.content_axes.is_empty() {
            if self.source.is_responsive_element() {
                return Err(Error::Data(
                    "Placement::x_axis/y_axis cannot be applied to a responsive Element group layout"
                        .into(),
                ));
            }
            if !self.source.supports_content_axes() {
                return Err(Error::Data(
                    "Placement::x_axis/y_axis requires native scientific Element/Layer content"
                        .into(),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn is_standalone_axis(&self) -> bool {
        self.source.is_standalone_axis()
    }

    pub(crate) fn legend_route(&self) -> Option<&crate::guides::Legend> {
        match &self.source.0 {
            Source::Guide(super::guide::Source::Legend(legend))
                if !matches!(legend.source(), crate::guides::LegendSource::Groups(_)) =>
            {
                Some(legend)
            }
            _ => None,
        }
    }

    pub(crate) fn editable_target_borrow(
        &self,
    ) -> Result<Option<(&crate::layout::PanelPath, usize, usize)>> {
        // Only an exact, whole-slot placement inherits the owning Grid's theme.
        let slot = self.editable_slot_target()?;
        Ok(slot.filter(|_| !matches!(&self.target, Target::Box(target) if target.has_inset())))
    }

    pub(crate) fn editable_slot_target(
        &self,
    ) -> Result<Option<(&crate::layout::PanelPath, usize, usize)>> {
        if self.empty_scientific_panel() {
            return Ok(None);
        }
        self.validate()?;
        if self.boundary.is_some() {
            return Err(Error::Data(
                "a paint boundary requires a frozen base scene".into(),
            ));
        }
        Ok(match &self.target {
            Target::Box(target) => target.reservation_slot(),
            Target::At(_) => None,
            Target::Connector => {
                return Err(Error::Data(
                    "connectors do not allocate a free panel; use Canvas::add_connector".into(),
                ))
            }
        })
    }

    pub(super) fn point_request(&self) -> Option<RootRequest> {
        match self.requested {
            [Some(w), Some(h)] => Some(RootRequest::size(w, h)),
            [Some(w), None] => Some(RootRequest::width(w)),
            [None, Some(h)] => Some(RootRequest::height(h)),
            [None, None] => None,
        }
    }

    pub(super) fn resolve_target(
        &self,
        resolve: &impl Fn(&RectRef) -> Result<Rect>,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        raw_origin: (f64, f64),
    ) -> Result<ResolvedTarget> {
        let project = |point: &crate::layout::ProjectedPosition,
                       panel: Option<&crate::layout::PanelPath>,
                       x_axis: Option<&crate::coordinates::AxisRef>,
                       y_axis: Option<&crate::coordinates::AxisRef>| {
            base.ok_or_else(|| missing_projection(panel))?
                .project_point(point, panel, x_axis, y_axis)
        };
        match &self.target {
            Target::Connector => {
                let mut link = self
                    .get_connector()
                    .expect("connector declaration")
                    .try_snapshot()?;
                link.resolve_connector(|point| point.resolve(resolve, &project, raw_origin))?;
                Ok(ResolvedTarget::Connector(Box::new(link)))
            }
            Target::Box(target) => Ok(ResolvedTarget::Box(
                target.resolve(resolve, &project, raw_origin)?,
            )),
            Target::At(target) => Ok(ResolvedTarget::At(
                target.resolve(resolve, &project, raw_origin)?,
            )),
        }
    }

    pub(crate) fn prepare(
        self,
        resolve: impl Fn(&RectRef) -> Result<Rect>,
        parent_theme: Option<&crate::Theme>,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        raw_origin: (f64, f64),
        builds: &SharedLegendBuilds,
        picks: Option<&mut crate::elements::picking::PickCollector>,
    ) -> Result<PlacedContent> {
        self.validate()?;
        let projection = self
            .source
            .content_projection(self.projection_from.as_ref(), &self.content_axes)?;
        let allocated = self.source.takes_allocation(projection, base);
        let responsive = self.source.is_responsive_element() || self.source.is_standalone_axis();
        let rendering = self.rendering.unwrap_or_default();
        let placed = match self.resolve_target(&resolve, base, raw_origin)? {
            ResolvedTarget::Connector(link) => {
                // Geometry already lives in base CSS. Preserve its actual tight
                // ink origin, including arrows, effects and negative offsets.
                let source = CompositionSource::from(*link).prepare(
                    None,
                    parent_theme,
                    projection,
                    None,
                    builds,
                    picks,
                )?;
                PlacedContent::at(
                    source,
                    (0., 0.),
                    [None, None],
                    Anchor::Local(0., 0.),
                    rendering,
                )?
            }
            ResolvedTarget::Box(frame) => {
                let request = (allocated && self.fit.is_none())
                    .then(|| RootRequest::size(frame.width(), frame.height()));
                let source =
                    self.source
                        .prepare(request, parent_theme, projection, base, builds, picks)?;
                let fit = if responsive && allocated {
                    self.fit.unwrap_or(ObjectFit::None)
                } else if request.is_some() {
                    ObjectFit::Fill
                } else {
                    self.fit.unwrap_or_default()
                };
                PlacedContent::boxed(
                    source,
                    frame,
                    fit,
                    self.position.unwrap_or_default(),
                    rendering,
                )?
            }
            ResolvedTarget::At(point) => {
                let (request, placed_requested) = if allocated {
                    (self.point_request(), [None, None])
                } else {
                    (None, self.requested)
                };
                let source =
                    self.source
                        .prepare(request, parent_theme, projection, base, builds, picks)?;
                PlacedContent::at(
                    source,
                    point,
                    placed_requested,
                    self.anchor.unwrap_or_default(),
                    rendering,
                )?
            }
        };
        placed.prepare()?;
        Ok(placed)
    }
}
