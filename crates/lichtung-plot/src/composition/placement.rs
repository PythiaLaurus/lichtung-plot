//! A typed, owned source and its independent placement declaration.

use std::path::{Path, PathBuf};

use super::fixed::FixedSource;
use super::{ImageAsset, ImageRendering, ObjectFit, ObjectPosition, PlacedContent};
use crate::builder::PlotDescription;
use crate::decorations::legend::build::SharedLegendBuilds;
use crate::layout::{
    Anchor, BoundaryRef, BoxTarget, PlacePoint, Rect, RectRef, RootRequest, TextPanel,
};
use crate::{Canvas, Error, Output, Plot, Result};

/// A source accepted by final composition. Native declarations, retained
/// native outputs and sealed local images all retain their actual content.
#[derive(Clone)]
pub struct CompositionSource(
    pub(crate) Source,
    pub(crate) Option<crate::data::DataSourceInfo>,
);

/// One native panel projection supplier for a placement declaration.
///
/// A bare [`crate::layout::PanelPath`] resolves against the composition's first
/// base. Passing a frozen [`Output`] with a panel reads that output's captured
/// projection independently without copying or replaying its scene.
#[derive(Clone)]
pub struct ProjectionFrom {
    panel: crate::layout::PanelPath,
    output: Option<Output>,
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
}

impl From<crate::layout::PanelPath> for ProjectionFrom {
    fn from(panel: crate::layout::PanelPath) -> Self {
        Self {
            panel,
            output: None,
        }
    }
}

impl From<(&Output, crate::layout::PanelPath)> for ProjectionFrom {
    fn from((output, panel): (&Output, crate::layout::PanelPath)) -> Self {
        Self {
            panel,
            output: Some(output.clone()),
        }
    }
}

impl From<(&Output, &crate::layout::PanelPath)> for ProjectionFrom {
    fn from((output, panel): (&Output, &crate::layout::PanelPath)) -> Self {
        Self {
            panel: panel.clone(),
            output: Some(output.clone()),
        }
    }
}

impl From<(Output, crate::layout::PanelPath)> for ProjectionFrom {
    fn from((output, panel): (Output, crate::layout::PanelPath)) -> Self {
        Self {
            panel,
            output: Some(output),
        }
    }
}

impl From<(Output, &crate::layout::PanelPath)> for ProjectionFrom {
    fn from((output, panel): (Output, &crate::layout::PanelPath)) -> Self {
        Self {
            panel: panel.clone(),
            output: Some(output),
        }
    }
}

#[derive(Clone)]
pub(crate) enum Source {
    Plot(Box<PlotDescription>),
    Canvas(Box<Canvas>),
    Text(crate::canvas::PanelProse),
    Guide(super::guide::Source),
    Fixed(FixedSource),
    /// Native `Element` / `Layer` / geometry declaration prepared fresh (`01a`).
    Element(Box<crate::elements::ElementSnapshot>),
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

/// Root-level base view shared by final composition and editable Canvas placements.
pub(crate) struct FullPlacementBase<'a> {
    pub(super) report: Option<&'a crate::layout::LayoutReport>,
    pub(super) registry: Option<&'a crate::elements::drawn::DrawnRegistry>,
    pub(super) captured_legends: Option<&'a crate::decorations::legend::CapturedLegends>,
    pub(super) viewport: crate::layout::Rect,
}

impl<'a> FullPlacementBase<'a> {
    fn for_output(output: &'a Output) -> Result<Self> {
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
        let registry = self.registry.ok_or_else(|| {
            Error::Data(
                "PlacePoint::project requires a native target output with a scientific projection; pass an explicit CSS point for external images"
                    .into(),
            )
        })?;
        let resolve_panel = |panel: Option<&crate::layout::PanelPath>| -> Result<&crate::elements::drawn::CapturedPanelProjection> {
            let canonical = panel
                .map(|path| self.canonical_panel(path))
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
                    let css_x = self.viewport.left() + fx.get() * self.viewport.width();
                    let css_y = self.viewport.top() + (1.0 - fy.get()) * self.viewport.height();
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
                        self.viewport,
                        x_axis,
                        y_axis,
                    )?
                }
            }
        };
        crate::operation::checkpoint()?;
        Ok(css)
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
    captured: &'a crate::elements::drawn::CapturedPanelProjection,
    captured_legends: Option<&'a crate::decorations::legend::CapturedLegends>,
    origin: crate::layout::Rect,
    root_viewport: crate::layout::Rect,
}

impl<'a> PlotFloatingOccurrence<'a> {
    pub(crate) fn resolve(
        context: &'a crate::canvas::CapturedSlotPlacementContext<'_>,
        plot_panel: &crate::layout::PanelPath,
        scope_prefix: &crate::layout::PanelPath,
    ) -> Result<Self> {
        let report = context.report;
        let host_panel = report.canonical_panel(plot_panel)?;
        let scope_prefix = if scope_prefix.is_root() {
            crate::layout::PanelPath::root()
        } else {
            report.canonical_panel(scope_prefix)?
        };
        let projections = context.projections.ok_or_else(|| {
            Error::Render(
                "prepared plot occurrence has no projection index for its floating components"
                    .into(),
            )
        })?;
        let captured = projections.panel_projection(context.panels, &scope_prefix, &host_panel)?;
        let origin = report.rect(&crate::layout::RectRef::plot_area(host_panel.clone()))?;
        let root_viewport =
            crate::layout::Rect::new(0., 0., captured.root_size.0, captured.root_size.1)?;
        Ok(Self {
            report,
            host_panel,
            scope_prefix,
            captured,
            captured_legends: context.captured_legends,
            origin,
            root_viewport,
        })
    }

    pub(crate) fn host_panel(&self) -> &crate::layout::PanelPath {
        &self.host_panel
    }

    pub(crate) fn root_height(&self) -> f64 {
        self.captured.root_size.1
    }

    fn canonical_panel(
        &self,
        panel: &crate::layout::PanelPath,
    ) -> Result<crate::layout::PanelPath> {
        if panel.is_root() || panel == &self.host_panel {
            return Ok(self.host_panel.clone());
        }
        let prefixed = self.scope_prefix.prefixed(panel);
        let canonical = self.report.canonical_panel(&prefixed)?;
        if canonical == self.host_panel || canonical.steps().starts_with(self.scope_prefix.steps())
        {
            Ok(canonical)
        } else {
            Err(Error::Data(
                format!(
                    "plot floating component panel {panel:?} is outside its actual layout occurrence"
                )
                .into(),
            ))
        }
    }

    fn resolve_local(&self, reference: &crate::layout::RectRef) -> Result<crate::layout::Rect> {
        let reference = reference.canonical_paths(&|path| self.canonical_panel(path))?;
        let rect = self.report.rect(&reference)?;
        crate::layout::Rect::new(
            rect.left() - self.origin.left(),
            rect.top() - self.origin.top(),
            rect.width(),
            rect.height(),
        )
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
        let resolved = panel.map(|path| self.canonical_panel(path)).transpose()?;
        if let Some(path) = &resolved {
            if path != &self.host_panel {
                return Err(Error::Data(
                    format!("target plot has no scientific panel at path {path:?}").into(),
                ));
            }
        }
        let css = match point {
            crate::layout::ProjectedPosition::Data(position) => self
                .captured
                .project_position_css(position, x_axis, y_axis)?,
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
                ) = (resolved.as_ref(), &x.0, &y.0)
                {
                    let css_x = self.root_viewport.left() + fx.get() * self.root_viewport.width();
                    let css_y =
                        self.root_viewport.top() + (1.0 - fy.get()) * self.root_viewport.height();
                    if !css_x.is_finite() || !css_y.is_finite() {
                        return Err(Error::Data(
                            "projected placement coordinates are not finite".into(),
                        ));
                    }
                    (css_x, css_y)
                } else {
                    self.captured.project_text_coordinates_css(
                        x,
                        y,
                        self.root_viewport,
                        x_axis,
                        y_axis,
                    )?
                }
            }
        };
        let local = (css.0 - self.origin.left(), css.1 - self.origin.top());
        if !local.0.is_finite() || !local.1.is_finite() {
            return Err(Error::Data(
                "projected placement coordinates are not finite".into(),
            ));
        }
        crate::operation::checkpoint()?;
        Ok(local)
    }

    fn panel_projection(
        &self,
        path: &crate::layout::PanelPath,
    ) -> Result<&crate::elements::drawn::CapturedPanelProjection> {
        let canonical = self.canonical_panel(path)?;
        if canonical == self.host_panel {
            Ok(self.captured)
        } else {
            Err(Error::Data(
                format!("plot floating component source has no native panel at path {path:?}")
                    .into(),
            ))
        }
    }

    fn unique_panel(&self) -> Option<&crate::elements::drawn::CapturedPanelProjection> {
        Some(self.captured)
    }

    fn panel_count(&self) -> usize {
        1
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

    fn frozen_legend(
        &self,
        legend: &crate::guides::Legend,
    ) -> Result<crate::decorations::legend::FrozenLegend> {
        if let crate::guides::LegendSource::Panel(path) = legend.source() {
            let canonical = self.canonical_panel(path)?;
            let resolved = crate::guides::Legend::from_panel(canonical);
            return frozen_legend_from_base(Some(self.report), self.captured_legends, &resolved);
        }
        frozen_legend_from_base(Some(self.report), self.captured_legends, legend)
    }
}

/// Prepare all Plot-attached floating components for one actual Plot
/// occurrence on its frozen layout report and captured panel projection.
pub(crate) fn prepare_plot_floating_placements(
    placements: &[Placement],
    parent_theme: &crate::Theme,
    builds: &SharedLegendBuilds,
    occurrence: &PlotFloatingOccurrence<'_>,
) -> Result<Vec<PlacedContent>> {
    if placements.is_empty() {
        return Ok(Vec::new());
    }
    let mut prepared = Vec::new();
    crate::data::source::reserve_source(&mut prepared, placements.len())?;
    for (index, placement) in placements.iter().enumerate() {
        crate::operation::checkpoint()?;
        let placed = placement
            .clone()
            .prepare(
                |reference| occurrence.resolve_local(reference),
                Some(parent_theme),
                Some(occurrence as &dyn crate::elements::drawn::PlacementBase),
                builds,
            )
            .map_err(|error| error.with_prefix(&format!("Plot component placement {index}")))?;
        let placed = placed.shifted(occurrence.origin.left(), occurrence.origin.top())?;
        prepared.push(placed);
    }
    Ok(prepared)
}

impl<K: crate::kind::Marker> From<Plot<K>> for CompositionSource {
    fn from(plot: Plot<K>) -> Self {
        Self(Source::Plot(Box::new(plot.into_description())), None)
    }
}
impl<K: crate::kind::Marker> From<&Plot<K>> for CompositionSource {
    fn from(plot: &Plot<K>) -> Self {
        Self(Source::Plot(Box::new(plot.description().clone())), None)
    }
}
impl From<Canvas> for CompositionSource {
    fn from(canvas: Canvas) -> Self {
        Self(Source::Canvas(Box::new(canvas)), None)
    }
}
impl From<&Canvas> for CompositionSource {
    fn from(canvas: &Canvas) -> Self {
        Self::from(canvas.clone())
    }
}
impl From<TextPanel> for CompositionSource {
    fn from(text: TextPanel) -> Self {
        Self(Source::Text(text.into()), None)
    }
}
impl From<&TextPanel> for CompositionSource {
    fn from(text: &TextPanel) -> Self {
        Self::from(text.clone())
    }
}
impl TryFrom<crate::Text> for CompositionSource {
    type Error = Error;
    fn try_from(text: crate::Text) -> Result<Self> {
        Ok(Self(
            Source::Text(crate::canvas::PanelProse::body_only(text)?),
            None,
        ))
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
        Ok(Self(
            Source::Guide(super::guide::Source::Legend(legend)),
            None,
        ))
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
        Self::try_from(crate::guides::Legend::groups([group])?)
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
        Self::try_from(crate::guides::LegendGroup::entries([entry])?)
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
        Ok(Self(
            Source::Guide(super::guide::Source::Symbol(symbol)),
            None,
        ))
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
        Self(Source::Fixed(FixedSource::frozen(output)), None)
    }
}
impl From<&Output> for CompositionSource {
    fn from(output: &Output) -> Self {
        Self::from(output.clone())
    }
}
impl From<ImageAsset> for CompositionSource {
    fn from(asset: ImageAsset) -> Self {
        Self(Source::Fixed(FixedSource::Image(asset)), None)
    }
}
impl From<&ImageAsset> for CompositionSource {
    fn from(asset: &ImageAsset) -> Self {
        Self::from(asset.clone())
    }
}
impl From<crate::elements::ElementSnapshot> for CompositionSource {
    fn from(snapshot: crate::elements::ElementSnapshot) -> Self {
        Self(Source::Element(Box::new(snapshot)), None)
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
    crate::elements::Path2D,
    crate::elements::Polygon,
    crate::elements::MultiPolygon,
    crate::elements::Geometry2D,
);
impl From<crate::elements::DrawnElement> for CompositionSource {
    fn from(piece: crate::elements::DrawnElement) -> Self {
        Self(Source::Drawn(piece), None)
    }
}
impl From<&crate::elements::DrawnElement> for CompositionSource {
    fn from(piece: &crate::elements::DrawnElement) -> Self {
        Self::from(piece.clone())
    }
}
impl From<crate::elements::ElementRef> for CompositionSource {
    fn from(reference: crate::elements::ElementRef) -> Self {
        Self(Source::DrawnRef(reference), None)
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
        Ok(Self(Source::Axis(Box::new(axis.admit()?)), None))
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
        Ok(Self(Source::Axis(Box::new(ticks.admit()?)), None))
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

impl CompositionSource {
    #[expect(
        clippy::too_many_lines,
        reason = "one source prepare keeps the complete native/fixed branch table explicit"
    )]
    pub(super) fn prepare(
        self,
        constraint: Option<RootRequest>,
        parent_theme: Option<&crate::Theme>,
        projection_from: Option<&ProjectionFrom>,
        axes: &ContentAxes,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        builds: &SharedLegendBuilds,
    ) -> Result<FixedSource> {
        use crate::orchestrator::root::RootSource;
        if !axes.is_empty() && !matches!(self.0, Source::Element(_)) {
            return Err(Error::Data(
                "Placement::x_axis/y_axis requires native scientific Element/Layer content".into(),
            ));
        }
        let canonical_projection_from = || {
            projection_from
                .map(|projection| match base {
                    Some(base) => base.canonical_panel(projection.panel()),
                    None => Ok(projection.panel().clone()),
                })
                .transpose()
        };
        match self.0 {
            Source::Fixed(source) => {
                if projection_from.is_some() {
                    return Err(Error::Data(
                        "projection_from applies only to native Element/Layer declarations or ElementRef, not fixed image/output sources".into(),
                    ));
                }
                Ok(source)
            }
            Source::Drawn(piece) => {
                if projection_from.is_some() {
                    return Err(Error::Data(
                        "projection_from cannot be applied to an already frozen DrawnElement"
                            .into(),
                    ));
                }
                Ok(match piece.to_output()? {
                    Some(out) => FixedSource::frozen(out),
                    None => FixedSource::Empty,
                })
            }
            Source::DrawnRef(reference) => {
                if projection_from.is_some_and(ProjectionFrom::is_external) {
                    return Err(Error::Data(
                        "external projection_from cannot be applied to a frozen ElementRef shorthand"
                            .into(),
                    ));
                }
                let base = base.ok_or_else(|| {
                    Error::Data(
                        "composing an ElementRef shorthand requires a native Output base with drawn captures"
                            .into(),
                    )
                })?;
                let canonical = canonical_projection_from()?;
                let piece = base.drawn_element(&reference, canonical.as_ref())?;
                Ok(match piece.to_output()? {
                    Some(out) => FixedSource::frozen(out),
                    None => FixedSource::Empty,
                })
            }
            Source::Element(snapshot) => Self::prepare_element(
                *snapshot,
                projection_from,
                axes,
                base,
                constraint,
                parent_theme,
            ),
            Source::Plot(plot) => {
                if projection_from.is_some() {
                    return Err(Error::Data(
                        "projection_from applies only to native Element/Layer declarations or ElementRef, not Plot sources".into(),
                    ));
                }
                let mut plot = *plot;
                if let Some(request) = constraint {
                    plot.set_sizing_request(request);
                }
                if let Some(parent) = parent_theme {
                    plot.inherit_composition_theme(parent);
                }
                Ok(FixedSource::frozen(Output::new(
                    crate::orchestrator::render_scene_with_builds(RootSource::Plot(&plot), builds)?,
                )))
            }
            Source::Canvas(canvas) => {
                if projection_from.is_some() {
                    return Err(Error::Data(
                        "projection_from applies only to native Element/Layer declarations or ElementRef, not Canvas sources".into(),
                    ));
                }
                let mut canvas = *canvas;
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
                    )?,
                )))
            }
            Source::Text(text) => {
                if projection_from.is_some() {
                    return Err(Error::Data(
                        "projection_from applies only to native Element/Layer declarations or ElementRef, not Text/TextPanel sources".into(),
                    ));
                }
                super::text::prepare(text, constraint, parent_theme, builds)
                    .map(FixedSource::frozen)
            }
            Source::Guide(guide) => {
                if projection_from.is_some() {
                    return Err(Error::Data(
                        "projection_from applies only to native Element/Layer declarations or ElementRef, not Legend/LegendGroup/LegendEntry/LegendSymbol sources".into(),
                    ));
                }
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
                super::guide::prepare(guide, constraint, parent_theme, builds)
                    .map(FixedSource::frozen)
            }
            Source::Axis(axis_source) => Self::prepare_axis(
                axis_source.as_ref(),
                projection_from,
                constraint,
                parent_theme,
                base,
            ),
        }
    }

    fn prepare_axis(
        axis: &crate::coordinates::AxisSource,
        projection_from: Option<&ProjectionFrom>,
        constraint: Option<RootRequest>,
        parent_theme: Option<&crate::Theme>,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
    ) -> Result<FixedSource> {
        if projection_from.is_some() {
            return Err(Error::Data(
                "projection_from cannot be applied to a standalone axis or tick band".into(),
            ));
        }
        crate::canvas::standalone_axis::prepare_standalone_axis(
            axis,
            constraint,
            parent_theme,
            base,
        )
    }

    fn prepare_authored_snapshot(
        snapshot: crate::elements::ElementSnapshot,
        projection_from: Option<&ProjectionFrom>,
        axes: &ContentAxes,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        constraint: Option<RootRequest>,
        parent_theme: Option<&crate::Theme>,
    ) -> Result<FixedSource> {
        let supplier_base = projection_from
            .and_then(ProjectionFrom::output)
            .map(FullPlacementBase::for_output)
            .transpose()?;
        let content_base = match supplier_base.as_ref() {
            Some(base) => Some(base as &dyn crate::elements::drawn::PlacementBase),
            None => base,
        };
        let canonical = projection_from
            .map(|projection| match content_base {
                Some(base) => base.canonical_panel(projection.panel()),
                None => Ok(projection.panel().clone()),
            })
            .transpose()?;
        crate::orchestrator::elements_draw::AuthoredElementsSnapshot::prepare_standalone_snapshot(
            snapshot,
            canonical.as_ref(),
            axes,
            content_base,
            constraint,
            parent_theme,
        )
    }

    fn prepare_element(
        snapshot: crate::elements::ElementSnapshot,
        projection_from: Option<&ProjectionFrom>,
        axes: &ContentAxes,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        constraint: Option<RootRequest>,
        parent_theme: Option<&crate::Theme>,
    ) -> Result<FixedSource> {
        match snapshot {
            crate::elements::ElementSnapshot::Element(el) if el.has_component_layout() => {
                if projection_from.is_some() {
                    return Err(Error::Data(
                        "projection_from cannot be applied to a responsive Element group layout"
                            .into(),
                    ));
                }
                crate::orchestrator::elements_draw::AuthoredElementsSnapshot::prepare_standalone_responsive_element(
                    el,
                    constraint,
                    parent_theme,
                )
            }
            crate::elements::ElementSnapshot::Element(el) => {
                if el.has_component_layout_in_tree() {
                    return Err(Error::Data(
                        "responsive Element group layout must be the root standalone local Element group"
                            .into(),
                    ));
                }
                Self::prepare_authored_snapshot(
                    crate::elements::ElementSnapshot::Element(el),
                    projection_from,
                    axes,
                    base,
                    constraint,
                    parent_theme,
                )
            }
            crate::elements::ElementSnapshot::Layer(layer) => {
                let hosts_layout = matches!(
                    &layer.declaration,
                    crate::elements::LayerDeclaration::Authored(authored)
                        if authored
                            .elements
                            .iter()
                            .any(crate::Element::has_component_layout_in_tree)
                );
                if hosts_layout {
                    return Err(Error::Data(
                        "responsive Element group layout is only supported on standalone local Element panels, not authored layers"
                            .into(),
                    ));
                }
                Self::prepare_authored_snapshot(
                    crate::elements::ElementSnapshot::Layer(layer),
                    projection_from,
                    axes,
                    base,
                    constraint,
                    parent_theme,
                )
            }
        }
    }

    fn is_fixed(&self) -> bool {
        matches!(
            self.0,
            Source::Fixed(_) | Source::Drawn(_) | Source::DrawnRef(_)
        )
    }

    fn is_projected_primary_layer(
        &self,
        projection_from: Option<&ProjectionFrom>,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
    ) -> bool {
        let Source::Element(snapshot) = &self.0 else {
            return false;
        };
        let primary = matches!(
            snapshot.as_ref(),
            crate::elements::ElementSnapshot::Layer(layer)
                if matches!(
                    layer.declaration,
                    crate::elements::LayerDeclaration::Primary(_)
                )
        );
        primary && (projection_from.is_some() || base.is_some_and(|base| base.panel_count() > 0))
    }

    fn has_explicit_viewport(&self) -> bool {
        match &self.0 {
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

    pub(crate) fn has_owner_dependent_legend(&self) -> bool {
        matches!(
            &self.0,
            Source::Guide(super::guide::Source::Legend(legend))
                if !matches!(
                    legend.source(),
                    crate::guides::LegendSource::Groups(_)
                )
        )
    }

    fn supports_content_axes(&self) -> bool {
        let Source::Element(snapshot) = &self.0 else {
            return false;
        };
        match snapshot.as_ref() {
            crate::elements::ElementSnapshot::Layer(layer) => match &layer.declaration {
                crate::elements::LayerDeclaration::Primary(_)
                | crate::elements::LayerDeclaration::Points(_)
                | crate::elements::LayerDeclaration::BarPoints(_) => true,
                crate::elements::LayerDeclaration::Authored(authored) => {
                    crate::orchestrator::elements_draw::layer_uses_data_bindings(authored)
                }
            },
            crate::elements::ElementSnapshot::Element(element) => {
                crate::orchestrator::elements_draw::element_uses_data_space(element)
                    || element.closed_env.as_ref().is_some_and(|env| {
                        env.authored_layer.as_ref().is_some_and(
                            crate::orchestrator::elements_draw::layer_uses_data_bindings,
                        )
                    })
            }
        }
    }

    fn is_responsive_element(&self) -> bool {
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
    At(PlacePoint),
    Box(BoxTarget),
}

/// An owned item and a placement in the original base scene's CSS coordinates.
/// One placement chooses a point or a box; its optional boundary is independent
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
            Target::At(_) => {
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
        let reserved_slot = match &self.target {
            Target::At(point) => point.references_reservation_slot(),
            Target::Box(target) => target.references_reservation_slot(),
        };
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

    /// Select the actual horizontal scientific axis of the frozen content provider.
    ///
    /// This is independent of [`PlacePoint::project`] axis selection. Accepts
    /// the primary `x` axis or a horizontal secondary axis; floating and
    /// vertical axes, non-scientific content, and responsive groups are rejected.
    pub fn x_axis(mut self, axis: crate::coordinates::AxisRef) -> Result<Self> {
        Self::validate_content_axis(&self.source, &axis, true)?;
        self.content_axes.x = Some(axis);
        Ok(self)
    }

    /// Select the actual vertical scientific axis of the frozen content provider.
    ///
    /// Accepts the primary `y` axis or a vertical secondary axis; floating and
    /// horizontal axes, non-scientific content, and responsive groups are rejected.
    pub fn y_axis(mut self, axis: crate::coordinates::AxisRef) -> Result<Self> {
        Self::validate_content_axis(&self.source, &axis, false)?;
        self.content_axes.y = Some(axis);
        Ok(self)
    }

    fn validate_content_axis(
        source: &CompositionSource,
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

    pub(crate) fn has_recursive_contents(&self) -> bool {
        matches!(&self.source.0, Source::Plot(_) | Source::Canvas(_))
    }

    pub(crate) fn take_recursive_contents(
        self,
        pending: &mut Vec<crate::composition::release::Pending>,
    ) {
        let CompositionSource(source, _) = self.source;
        match source {
            Source::Plot(plot) => {
                pending.push(crate::composition::release::Pending::Plot(
                    (*plot).into_payload(),
                ));
            }
            Source::Canvas(canvas) => {
                pending.push(crate::composition::release::Pending::Canvas(canvas));
            }
            _ => {}
        }
    }

    pub(crate) fn projection_from_path(&self) -> Option<&crate::layout::PanelPath> {
        self.projection_from
            .as_ref()
            .and_then(ProjectionFrom::base_panel)
    }

    pub(crate) fn live_element_ref(&self) -> Option<&crate::elements::ElementRef> {
        match &self.source.0 {
            Source::DrawnRef(reference) => Some(reference),
            _ => None,
        }
    }

    pub(crate) fn borrows_unique_base_projection(&self) -> bool {
        if self.projection_from.is_some() {
            return false;
        }
        let Source::Element(snapshot) = &self.source.0 else {
            return false;
        };
        match snapshot.as_ref() {
            crate::elements::ElementSnapshot::Layer(layer) => match &layer.declaration {
                crate::elements::LayerDeclaration::Primary(desc) => desc.primary_visible_spec(),
                crate::elements::LayerDeclaration::Points(_) => true,
                crate::elements::LayerDeclaration::BarPoints(_) => false,
                crate::elements::LayerDeclaration::Authored(authored) => {
                    !authored
                        .elements
                        .iter()
                        .any(crate::Element::has_component_layout_in_tree)
                        && (authored.from_read_element
                            || crate::orchestrator::elements_draw::layer_uses_data_bindings(
                                authored,
                            ))
                }
            },
            crate::elements::ElementSnapshot::Element(el) => {
                !el.has_component_layout()
                    && !el.has_component_layout_in_tree()
                    && (el.closed_env.is_some()
                        || el.has_custom_callback()
                        || crate::orchestrator::elements_draw::element_uses_data_space(el))
            }
        }
    }

    pub(crate) fn has_owner_dependent_legend(&self) -> bool {
        self.source.has_owner_dependent_legend()
    }

    /// Validate this placement's authored options without resolving a base.
    pub fn validate(&self) -> Result<()> {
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
        if self.projection_from.is_some() && self.source.is_responsive_element() {
            return Err(Error::Data(
                "projection_from cannot be applied to a responsive Element group layout".into(),
            ));
        }
        if self.projection_from.is_some() && self.source.is_standalone_axis() {
            return Err(Error::Data(
                "projection_from cannot be applied to a standalone axis or tick band".into(),
            ));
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

    pub(crate) fn slot_borrow(&self) -> Result<(&crate::layout::PanelPath, usize, usize)> {
        self.validate()?;
        if self.boundary.is_some() {
            return Err(Error::Data(
                "a paint boundary requires a frozen base scene".into(),
            ));
        }
        match &self.target {
            Target::Box(target) => target.reservation_slot(),
            Target::At(_) => None,
        }
        .ok_or_else(|| {
            Error::Data("an editable Canvas placement must borrow a reserved slot".into())
        })
    }

    pub(crate) fn prepare(
        self,
        resolve: impl Fn(&RectRef) -> Result<Rect>,
        parent_theme: Option<&crate::Theme>,
        base: Option<&dyn crate::elements::drawn::PlacementBase>,
        builds: &SharedLegendBuilds,
    ) -> Result<PlacedContent> {
        self.validate()?;
        let fixed = self.source.is_fixed()
            || self.source.has_explicit_viewport()
            || self
                .source
                .is_projected_primary_layer(self.projection_from.as_ref(), base);
        let responsive = self.source.is_responsive_element() || self.source.is_standalone_axis();
        let rendering = self.rendering.unwrap_or_default();
        let proj_from = self.projection_from.as_ref();
        let content_axes = &self.content_axes;
        let project = |point: &crate::layout::ProjectedPosition,
                       panel: Option<&crate::layout::PanelPath>,
                       x_axis: Option<&crate::coordinates::AxisRef>,
                       y_axis: Option<&crate::coordinates::AxisRef>| {
            base.map_or_else(
                || {
                    Err(Error::Data(
                        "PlacePoint::project requires a native target output with a scientific projection; pass an explicit CSS point for external images"
                            .into(),
                    ))
                },
                |base| base.project_point(point, panel, x_axis, y_axis),
            )
        };
        let placed = match self.target {
            Target::Box(target) => {
                let frame = target.resolve(&resolve, &project)?;
                let is_bare_element = matches!(
                    &self.source.0,
                    Source::Element(snap)
                        if !matches!(
                            snap.as_ref(),
                            crate::elements::ElementSnapshot::Layer(layer)
                                if matches!(layer.declaration, crate::elements::LayerDeclaration::Primary(_))
                        )
                );
                let request = (!fixed && (responsive || !is_bare_element) && self.fit.is_none())
                    .then(|| RootRequest::size(frame.width(), frame.height()));
                let source = self.source.prepare(
                    request,
                    parent_theme,
                    proj_from,
                    content_axes,
                    base,
                    builds,
                )?;
                let fit = if responsive && !fixed {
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
            Target::At(target) => {
                let point = target.resolve(&resolve, &project)?;
                let request = match self.requested {
                    [Some(w), Some(h)] => Some(RootRequest::size(w, h)),
                    [Some(w), None] => Some(RootRequest::width(w)),
                    [None, Some(h)] => Some(RootRequest::height(h)),
                    [None, None] => None,
                };
                let is_element = matches!(self.source.0, Source::Element(_));
                let (request, placed_requested) = if responsive && !fixed {
                    (request, [None, None])
                } else if fixed || is_element {
                    (None, self.requested)
                } else {
                    (request, [None, None])
                };
                let source = self.source.prepare(
                    request,
                    parent_theme,
                    proj_from,
                    content_axes,
                    base,
                    builds,
                )?;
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
