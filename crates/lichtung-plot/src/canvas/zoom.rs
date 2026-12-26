//! Editable overview and detail panels. Only the relationship belongs to
//! the layout; windows, styles and bindings belong to the two ordinary plots.
mod domains;
mod paint;
pub(super) mod recipe;
pub(super) use domains::declare;
pub(super) use paint::paint;

use std::sync::Arc;

use super::{Canvas, FacetPlotSource, PanelContent};
use crate::{
    builder::PlotDescription,
    coordinates::{AxisBound, AxisOptions, AxisRef, AxisWindow, AxisWindow2D},
    data::InstanceId,
    elements::overlay::{plot_axis_domain_kinds, AxisDomainKind},
    layout::{fit, PanelPath, TrackSize},
    Error, Plot, Result,
};

/// Position of the detail plot relative to its context.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ZoomSide {
    /// Detail in the first column.
    Left,
    /// Detail in the second column.
    #[default]
    Right,
    /// Detail in the first row.
    Top,
    /// Detail in the second row.
    Bottom,
}

/// Construction options consumed by [`Canvas::facet_zoom`].
#[derive(Clone, Debug, PartialEq)]
pub struct FacetZoom {
    windows: [Option<AxisWindow>; 2],
    side: ZoomSide,
    ratio: f64,
    show_region: bool,
    connectors: bool,
}

impl FacetZoom {
    /// Magnify x and follow the context's effective y window.
    pub fn x<B: Into<AxisBound>>(lo: B, hi: B) -> Result<Self> {
        Self::from_windows(Some((lo, hi).try_into()?), None)
    }

    /// Magnify y and follow the context's effective x window.
    pub fn y<B: Into<AxisBound>>(lo: B, hi: B) -> Result<Self> {
        Self::from_windows(None, Some((lo, hi).try_into()?))
    }

    /// Set independent detail windows on both axes.
    pub fn xy<X: Into<AxisBound>, Y: Into<AxisBound>>(x0: X, x1: X, y0: Y, y1: Y) -> Result<Self> {
        Self::from_windows(Some((x0, x1).try_into()?), Some((y0, y1).try_into()?))
    }

    /// Construct from typed windows, at least one of which must be present.
    pub fn from_windows(x: Option<AxisWindow>, y: Option<AxisWindow>) -> Result<Self> {
        if x.is_none() && y.is_none() {
            return Err(Error::Data("facet_zoom requires an x or y window".into()));
        }
        Ok(Self {
            windows: [x, y],
            side: ZoomSide::Right,
            ratio: 1.5,
            show_region: true,
            connectors: true,
        })
    }

    /// Choose the detail panel's side (default: right).
    #[must_use]
    pub const fn side(mut self, side: ZoomSide) -> Self {
        self.side = side;
        self
    }

    /// Set the detail track's weight relative to the context (default: 1.5).
    pub fn zoom_ratio(mut self, ratio: f64) -> Result<Self> {
        if !ratio.is_finite() || ratio <= 0. {
            return Err(Error::Data("zoom_ratio must be finite and positive".into()));
        }
        self.ratio = ratio;
        Ok(self)
    }

    /// Show the projected reference band and outline (default: true).
    #[must_use]
    pub const fn show_region(mut self, visible: bool) -> Self {
        self.show_region = visible;
        self
    }

    /// Show the two corner connectors (default: true).
    #[must_use]
    pub const fn connectors(mut self, visible: bool) -> Self {
        self.connectors = visible;
        self
    }
}

/// A directed relationship between two actual plot occurrences. The two
/// paths are relative to the Canvas that owns the relationship.
#[derive(Clone, Debug)]
pub struct ZoomRegion {
    context: PanelPath,
    zoom: PanelPath,
    inherit_axes: Vec<AxisRef>,
    source_window: Option<AxisWindow2D>,
    show_region: bool,
    connectors: bool,
    // Identity of the derived band and its two links, never projected geometry.
    marks: [InstanceId; 3],
}

impl PartialEq for ZoomRegion {
    fn eq(&self, other: &Self) -> bool {
        self.context == other.context
            && self.zoom == other.zoom
            && self.inherit_axes == other.inherit_axes
            && self.source_window == other.source_window
            && self.show_region == other.show_region
            && self.connectors == other.connectors
    }
}

impl ZoomRegion {
    /// Mark the detail plot's actual window on the context. Neither axis
    /// inherits a window until explicitly requested.
    pub fn new(context: impl Into<PanelPath>, zoom: impl Into<PanelPath>) -> Self {
        Self {
            context: context.into(),
            zoom: zoom.into(),
            inherit_axes: Vec::new(),
            source_window: None,
            show_region: true,
            connectors: true,
            marks: std::array::from_fn(|_| InstanceId::new()),
        }
    }

    /// Select distinct primary axes that follow the context on every preparation.
    pub fn inherit_axes(mut self, axes: impl IntoIterator<Item = AxisRef>) -> Result<Self> {
        self.inherit_axes.clear();
        for axis in axes {
            if !matches!(axis, AxisRef::X | AxisRef::Y) || self.inherit_axes.contains(&axis) {
                return Err(Error::Data(
                    format!("zoom inherit_axes requires distinct primary axes; got {axis:?}")
                        .into(),
                ));
            }
            self.inherit_axes.push(axis);
        }
        if self.inherit_axes.len() == 2 && self.inherit_axes[0] == AxisRef::Y {
            self.inherit_axes.swap(0, 1);
        }
        Ok(self)
    }

    /// Override only the marked window in context coordinates.
    #[must_use]
    pub fn source_window(mut self, window: impl Into<Option<AxisWindow2D>>) -> Self {
        self.source_window = window.into();
        self
    }

    /// Show the reference band and its boundary independently of the links.
    #[must_use]
    pub const fn show_region(mut self, visible: bool) -> Self {
        self.show_region = visible;
        self
    }

    /// Connect the marked window to the actual detail plot area.
    #[must_use]
    pub const fn connectors(mut self, visible: bool) -> Self {
        self.connectors = visible;
        self
    }

    /// Context plot path.
    #[must_use]
    pub const fn get_context(&self) -> &PanelPath {
        &self.context
    }
    /// Detail plot path.
    #[must_use]
    pub const fn get_zoom(&self) -> &PanelPath {
        &self.zoom
    }
    /// Axes currently following the context.
    #[must_use]
    pub fn get_inherit_axes(&self) -> &[AxisRef] {
        &self.inherit_axes
    }
    /// Explicit context marker, or `None` to use the detail window.
    #[must_use]
    pub const fn get_source_window(&self) -> Option<&AxisWindow2D> {
        self.source_window.as_ref()
    }
    /// Whether the reference band is shown.
    #[must_use]
    pub const fn get_show_region(&self) -> bool {
        self.show_region
    }
    /// Whether the links are shown.
    #[must_use]
    pub const fn get_connectors(&self) -> bool {
        self.connectors
    }
}

fn require_pair(plot: &PlotDescription) -> Result<()> {
    if !plot.is_single_scientific_area()
        || plot.kind() == crate::plots::PlotKind::Table
        || !plot.coordinates_spec().is_cartesian()
    {
        return Err(Error::Data(
            "zoom requires a unique Cartesian x/y axis pair".into(),
        ));
    }
    for (side, kind) in plot_axis_domain_kinds(plot).into_iter().enumerate() {
        if matches!(
            kind,
            AxisDomainKind::None | AxisDomainKind::Categorical { .. }
        ) {
            return Err(Error::Data(
                format!(
                    "zoom cannot infer {}-axis correspondence ({})",
                    ["x", "y"][side],
                    kind.describe()
                )
                .into(),
            ));
        }
    }
    Ok(())
}

impl Canvas {
    /// Snapshot a plot once and mount it as ordinary `context` and `zoom`
    /// panels. Both use all observations. An omitted axis follows the context.
    pub fn facet_zoom(source: impl FacetPlotSource, options: FacetZoom) -> Result<Self> {
        let context = source.into_facet_plot()?;
        require_pair(context.description())?;
        let mut zoom = context.clone();
        let mut region = ZoomRegion::new("context", "zoom")
            .show_region(options.show_region)
            .connectors(options.connectors);
        for (axis, window) in [AxisRef::X, AxisRef::Y].into_iter().zip(options.windows) {
            if let Some(window) = window {
                let edit = AxisOptions::new().window(window)?;
                zoom = zoom.panel_axis(axis, edit)?;
            } else {
                region.inherit_axes.push(axis);
            }
        }
        let horizontal = matches!(options.side, ZoomSide::Left | ZoomSide::Right);
        let first = usize::from(matches!(options.side, ZoomSide::Left | ZoomSide::Top));
        let mut page = if horizontal {
            Self::grid(1, 2)?
        } else {
            Self::grid(2, 1)?
        };
        for (plot, name, index, weight) in [
            (context, "context", first, 1.),
            (zoom, "zoom", 1 - first, options.ratio),
        ] {
            let (row, col) = if horizontal { (0, index) } else { (index, 0) };
            let track = TrackSize::weight(weight)?;
            page = if horizontal {
                page.column_track(index, track)?
            } else {
                page.row_track(index, track)?
            };
            page = page
                .panel(row, col, PanelContent::plot(plot.into_description()))?
                .name_panel(row, col, name)?;
        }
        page.set_zoom_region(region)
    }

    /// Borrow the directed declarations in installation order.
    #[must_use]
    pub fn get_zoom_regions(&self) -> &[ZoomRegion] {
        &self.zoom_regions
    }

    pub(super) fn validate_zoom_range_member(&self, axis: &AxisRef, index: usize) -> Result<()> {
        for region in self.zoom_regions.iter() {
            crate::operation::check()?;
            if let [step] = region.zoom.steps() {
                if region.inherit_axes.contains(axis)
                    && self.placements.resolve_step(step)? == index
                {
                    return Err(Error::Data(format!("inherited zoom {axis:?} axis at {:?} cannot also participate in a range group",region.zoom).into()));
                }
            }
        }
        Ok(())
    }

    // Resolve the declaration itself. An axisless table need not have any
    // elements, and a grid name is local to its own level.
    fn resolve_plot_owner<'a>(
        &'a self,
        path: &PanelPath,
        mut visit: impl FnMut(&Canvas, usize),
    ) -> Result<&'a PlotDescription> {
        use super::placement::Payload;
        let mut canvas = self;
        for (depth, step) in path.steps().iter().enumerate() {
            crate::operation::check()?;
            let index = canvas.placements.resolve_step(step)?;
            visit(canvas, index);
            let Some(payload) = canvas.placements.payload(index) else {
                break;
            };
            match payload {
                Payload::Canvas(child) => canvas = child,
                Payload::Plot(plot) | Payload::Table(plot)
                    if depth + 1 == path.steps().len() && plot.panel_root.is_none() =>
                {
                    return Ok(plot)
                }
                _ => break,
            }
        }
        Err(Error::Data(
            format!("expected a Canvas plot at {path:?}").into(),
        ))
    }

    fn plot_indices(&self, path: &PanelPath) -> Result<Vec<usize>> {
        let mut indices = Vec::new();
        fit::reserve(&mut indices, path.steps().len(), "Canvas plot path")?;
        let plot = self.resolve_plot_owner(path, |_, index| indices.push(index))?;
        if plot.kind() == crate::plots::PlotKind::Table {
            return Err(Error::Data(
                format!("expected a scientific Canvas plot at {path:?}").into(),
            ));
        }
        Ok(indices)
    }

    /// Take an independent snapshot of a plot or table without inheriting the
    /// Canvas theme or attaching its window relationships.
    pub fn get_panel(&self, panel: &PanelPath) -> Result<Plot> {
        self.resolve_plot_owner(panel, |_, _| {})
            .cloned()
            .map(Plot::from_recipe_description)
    }

    /// Borrow the legend and plot style at a callback ownership path, including
    /// inset templates. A Canvas itself has no plot style.
    #[doc(hidden)]
    #[must_use]
    pub fn mounted_guides(
        &self,
        path: &PanelPath,
    ) -> Option<(
        &crate::guides::LegendContent,
        Option<crate::layout::MountedPlotStyle<'_>>,
    )> {
        use super::placement::Payload;
        let mut canvas = self;
        for (i, step) in path.steps().iter().enumerate() {
            let slot = canvas.placements.resolve_step(step).ok()?;
            match canvas.placements.payload(slot)? {
                Payload::Canvas(child) => canvas = child,
                Payload::Plot(plot) => {
                    let plot = plot.mounted_plot(&path.steps()[i + 1..])?;
                    return Some((
                        plot.legend_content_spec(),
                        Some(crate::layout::MountedPlotStyle(plot)),
                    ));
                }
                _ => return None,
            }
        }
        Some((canvas.get_legend_content(), None))
    }

    /// Resolve the actual mount of a plot or table for callback ownership.
    #[doc(hidden)]
    pub fn canonical_plot_path(&self, panel: &PanelPath) -> Result<PanelPath> {
        let mut steps = Vec::new();
        fit::reserve(
            &mut steps,
            panel.steps().len(),
            "Canvas panel snapshot path",
        )?;
        self.resolve_plot_owner(panel, |canvas, index| {
            steps.push(canvas.placements.owner_step(index));
        })?;
        Ok(PanelPath::from_steps_owned(steps))
    }

    fn region_index(&self, context: &PanelPath, zoom: &PanelPath) -> Result<Option<usize>> {
        let a = self.plot_indices(context)?;
        let b = self.plot_indices(zoom)?;
        if a == b {
            return Err(Error::Data(
                "zoom requires distinct context and zoom panels".into(),
            ));
        }
        for (i, r) in self.zoom_regions.iter().enumerate() {
            if self.plot_indices(&r.context)? == a && self.plot_indices(&r.zoom)? == b {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    /// Install or replace the declaration for a context/detail pair.
    pub fn set_zoom_region(mut self, mut region: ZoomRegion) -> Result<Self> {
        let index = self.region_index(&region.context, &region.zoom)?;
        region.marks = std::array::from_fn(|_| InstanceId::new());
        let regions = Arc::make_mut(&mut self.zoom_regions);
        if let Some(index) = index {
            regions[index] = region;
        } else {
            fit::reserve_growth(regions, 1, "Canvas zoom regions")?;
            regions.push(region);
        }
        self.validate_zoom_dependencies()?;
        Ok(self)
    }

    /// Remove one relationship, retaining both plots and their own windows.
    pub fn remove_zoom_region(
        mut self,
        context: impl Into<PanelPath>,
        zoom: impl Into<PanelPath>,
    ) -> Result<Self> {
        let index = self
            .region_index(&context.into(), &zoom.into())?
            .ok_or_else(|| Error::Data("unknown Canvas zoom region".into()))?;
        Arc::make_mut(&mut self.zoom_regions).remove(index);
        Ok(self)
    }

    /// Edit the addressed plot's actual axis. Choosing a window on an
    /// inherited axis detaches that axis; a later reset uses local auto.
    pub fn axis_in(
        mut self,
        panel: impl Into<PanelPath>,
        axis: AxisRef,
        edit: AxisOptions,
    ) -> Result<Self> {
        let panel = panel.into();
        let indices = self.plot_indices(&panel)?;
        let mut canvas = &mut self;
        for (depth, &index) in indices.iter().enumerate() {
            if edit.get_axis_limits().is_some() || edit.patch.window_auto {
                for i in 0..canvas.zoom_regions.len() {
                    let region = &canvas.zoom_regions[i];
                    if region.inherit_axes.contains(&axis)
                        && canvas.plot_indices(&region.zoom)? == indices[depth..]
                    {
                        Arc::make_mut(&mut canvas.zoom_regions)[i]
                            .inherit_axes
                            .retain(|item| item != &axis);
                    }
                }
            }
            let placements = Arc::make_mut(&mut canvas.placements);
            if depth + 1 == indices.len() {
                if placements.facets.is_some() {
                    placements.set_facet_axis(index, axis, edit)?;
                    break;
                }
                let plot = placements.plot_mut(index).expect("resolved plot");
                *plot = Plot::<crate::kind::Any>::from_recipe_description(plot.clone())
                    .panel_axis(axis, edit)?
                    .into_description();
                break;
            }
            canvas = placements.canvas_mut(index).expect("resolved canvas");
        }
        Ok(self)
    }
}
