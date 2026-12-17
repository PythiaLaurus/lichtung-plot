//! Independently owned scientific plots mounted at exact facet addresses.

use std::{collections::HashMap, num::NonZeroUsize, path::Path, sync::Arc};

use super::{
    placement::{Footprint, Payload},
    Canvas, PanelContent,
};
use crate::{
    builder::PlotDescription,
    coordinates::AxisRef,
    data::{source::collect_source, DataRoleInfo, DataSelector, DataValue},
    elements::{
        ElementEdit, ElementInfo, ElementProperties, ElementQuery, ElementRef, ElementSnapshot,
        LayerOrder, PickFrame,
    },
    kind::Marker,
    layout::{FacetCell, FacetKey, FacetScales, PanelPath},
    Error, Output, Plot, Result, Theme,
};

/// Placement policy for independent scientific panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FacetLayout {
    /// One row per key.
    Row,
    /// One column per key.
    Column,
    /// Crossed row and column keys, each in first-occurrence order.
    Grid,
    /// Single keys in row-major order.
    Wrap(NonZeroUsize),
}

impl FacetLayout {
    /// Place each key in a separate row.
    pub const fn row() -> Self {
        Self::Row
    }
    /// Place each key in a separate column.
    pub const fn column() -> Self {
        Self::Column
    }
    /// Place each crossed key at its row and column.
    pub const fn grid() -> Self {
        Self::Grid
    }
    /// Wrap single keys after the requested number of columns.
    pub fn wrap(columns: usize) -> Result<Self> {
        NonZeroUsize::new(columns)
            .map(Self::Wrap)
            .ok_or_else(|| Error::Data("facet wrap requires positive columns".into()))
    }
}

/// A scientific plot declaration that can be acquired without preparing it.
pub trait FacetPlotSource {
    /// Acquire an independently editable configuration snapshot.
    fn snapshot_plot(&self) -> Result<Plot>;

    /// Transfer an owned configuration, or snapshot a borrowed source.
    fn into_facet_plot(self) -> Result<Plot>
    where
        Self: Sized,
    {
        self.snapshot_plot()
    }
}

impl<K: Marker> FacetPlotSource for Plot<K> {
    fn snapshot_plot(&self) -> Result<Plot> {
        self.clone().into_facet_plot()
    }
    fn into_facet_plot(self) -> Result<Plot> {
        Ok(K::into_erased(self))
    }
}

impl<S: FacetPlotSource + ?Sized> FacetPlotSource for &S {
    fn snapshot_plot(&self) -> Result<Plot> {
        S::snapshot_plot(*self)
    }
}

/// A scientific composite with independent plot declarations at original facet keys.
#[derive(Clone)]
pub struct Faceted {
    pub(crate) canvas: Canvas,
}

/// The layout solver uses physical slots. Only occupied slots are addressable.
#[derive(Default)]
pub(super) struct FacetPositions {
    pub(super) slots: HashMap<Arc<FacetCell>, usize>,
    pub(super) cells: Vec<Option<Arc<FacetCell>>>,
}

fn dimension_index(indices: &mut HashMap<FacetKey, usize>, key: &FacetKey) -> Result<usize> {
    let next = indices.len();
    super::reserve_canvas_range_map(indices, 1, "facet dimension")?;
    Ok(*indices.entry(key.clone()).or_insert(next))
}

fn child_plot(cell: &FacetCell, source: impl FacetPlotSource) -> Result<PlotDescription> {
    let plot = source.into_facet_plot()?.into_description();
    if plot.has_facets()
        || matches!(
            plot.kind(),
            crate::plots::PlotKind::Matrix | crate::plots::PlotKind::Marginal
        )
    {
        return Err(Error::Data(
            format!("facet {cell:?} requires one scientific plot, not a multi-panel source").into(),
        ));
    }
    Ok(plot)
}

impl Plot {
    /// Acquire a nonempty ordered collection of scientific plots. Shared domains
    /// are resolved at preparation, using the then-current scale policy.
    pub fn facet_series<K: Into<FacetCell>, S: FacetPlotSource>(
        panels: impl IntoIterator<Item = (K, S)>,
        layout: FacetLayout,
    ) -> Result<Faceted> {
        let mut rows = HashMap::new();
        let mut columns = HashMap::new();
        let mut positions = FacetPositions::default();
        let panels = collect_source(panels.into_iter().enumerate().map(|(i, (key, source))| {
            let cell = Arc::new(key.into());
            let (row, col) = match (layout, cell.grid_levels()) {
                (FacetLayout::Grid, Some((r, c))) => (
                    dimension_index(&mut rows, r)?,
                    dimension_index(&mut columns, c)?,
                ),
                (FacetLayout::Row, None) => (i, 0),
                (FacetLayout::Column, None) => (0, i),
                (FacetLayout::Wrap(n), None) => (i / n.get(), i % n.get()),
                _ => {
                    return Err(Error::Data(
                        format!("facet {cell:?} does not match {layout:?} layout").into(),
                    ))
                }
            };
            super::reserve_canvas_range_map(&mut positions.slots, 1, "facet addresses")?;
            if positions.slots.insert(cell.clone(), i).is_some() {
                return Err(Error::Data(format!("duplicate facet {cell:?}").into()));
            }
            let plot = child_plot(&cell, source)?;
            Ok((cell, row, col, plot))
        }))?;
        let count = panels.len();
        if count == 0 {
            return Err(Error::Data(
                "facet_series requires at least one plot".into(),
            ));
        }
        let (height, width) = match layout {
            FacetLayout::Row => (count, 1),
            FacetLayout::Column => (1, count),
            FacetLayout::Wrap(n) => (count.div_ceil(n.get()), n.get().min(count)),
            FacetLayout::Grid => (rows.len(), columns.len()),
        };
        let mut canvas = Canvas::grid(height, width)?;
        let placements = Arc::make_mut(&mut canvas.placements);
        positions.cells = collect_source((0..placements.grid_len()).map(|_| Ok(None)))?;
        for (cell, row, col, _) in &panels {
            let slot = row * width + col;
            *positions.slots.get_mut(cell).expect("collected cell") = slot;
            positions.cells[slot] = Some(cell.clone());
        }
        placements.facets = Some(Arc::new(positions));
        for (_, row, column, plot) in panels {
            crate::operation::check()?;
            placements.insert(
                Footprint {
                    row,
                    column,
                    row_span: 1,
                    column_span: 1,
                },
                Payload::Plot(plot),
            )?;
        }
        Faceted { canvas }.facet_scales(FacetScales::Fixed)
    }
}

impl TryFrom<Faceted> for PanelContent {
    type Error = Error;
    fn try_from(value: Faceted) -> Result<Self> {
        value.canvas.try_into()
    }
}
impl TryFrom<&Faceted> for PanelContent {
    type Error = Error;
    fn try_from(value: &Faceted) -> Result<Self> {
        (&value.canvas).try_into()
    }
}

impl Faceted {
    /// Share only the selected raw domains. Child formatting and direction remain local.
    pub fn facet_scales(mut self, scales: FacetScales) -> Result<Self> {
        self.canvas.clear_range_groups_in_place();
        for (axis, free) in [
            (AxisRef::X, FacetScales::FreeX),
            (AxisRef::Y, FacetScales::FreeY),
        ] {
            if scales != FacetScales::Free && scales != free {
                let placements = Arc::clone(&self.canvas.placements);
                let paths = (0..placements.grid_len())
                    .filter(|&i| placements.plot(i).is_some())
                    .map(|i| placements.owner_path(i));
                self.canvas
                    .declare_range_group(axis, crate::scales::RangeShare::Domain, paths)?;
            }
        }
        Ok(self)
    }

    fn index(&self, path: &PanelPath) -> Result<usize> {
        let [step] = path.steps() else {
            return Err(Error::Data(
                format!("expected one facet at {path:?}").into(),
            ));
        };
        self.canvas.placements.resolve_step(step)
    }

    /// Snapshot the plot at an exact facet address, retaining its actual family.
    pub fn get_panel(&self, path: &PanelPath) -> Result<Plot> {
        let index = self.index(path)?;
        let source = self.canvas.placements.plot(index).expect("resolved plot");
        Ok(Plot::from_recipe_description(source.clone()))
    }

    /// Replace one plot with a fresh occurrence at the same address.
    pub fn replace_panel(mut self, path: &PanelPath, source: impl FacetPlotSource) -> Result<Self> {
        let index = self.index(path)?;
        let placements = Arc::make_mut(&mut self.canvas.placements);
        let cell = placements.facet_cell(index).expect("resolved facet");
        let plot = child_plot(cell, source)?;
        let footprint = placements.footprint(index).expect("occupied facet");
        placements.replace(footprint, Payload::Plot(plot))?;
        Ok(self)
    }

    /// Set the root's exact viewport in CSS pixels.
    #[must_use]
    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.canvas = self.canvas.size(width, height);
        self
    }
    /// Replace or clear the explicit parent theme.
    #[must_use]
    pub fn theme(mut self, theme: impl Into<Option<Theme>>) -> Self {
        self.canvas = self.canvas.theme(theme);
        self
    }
    /// Set or clear the construction default for this root.
    #[must_use]
    pub fn default_theme(mut self, theme: impl Into<Option<Theme>>) -> Self {
        self.canvas = self.canvas.default_theme(theme);
        self
    }
    /// Explicit parent theme.
    pub fn get_theme(&self) -> Option<&Theme> {
        self.canvas.get_theme()
    }
    /// Construction default of this root.
    pub fn get_default_theme(&self) -> Option<&Theme> {
        self.canvas.get_default_theme()
    }
    /// Validate this configuration without publishing it.
    pub fn preflight(&self) -> Result<()> {
        self.canvas.preflight()
    }
    /// Measure the native panel tree and decorations.
    pub fn layout_report(&self) -> Result<crate::layout::LayoutReport> {
        self.canvas.layout_report()
    }
    /// Prepare and freeze this composite.
    pub fn render(&self) -> Result<Output> {
        self.canvas.render()
    }
    /// Prepare output and its picking index together.
    pub fn render_for_picking(&self) -> Result<PickFrame> {
        self.canvas.render_for_picking()
    }
    /// Freeze the output with its scientific results.
    pub fn render_with_results(&self) -> Result<crate::stats::RenderWithResults> {
        self.canvas.render_with_results()
    }
    /// Publish the composed SVG.
    pub fn svg(&self, path: impl AsRef<Path>) -> Result<Output> {
        self.canvas.svg(path)
    }
    /// Publish the composed PNG.
    pub fn png(&self, path: impl AsRef<Path>) -> Result<Output> {
        self.canvas.png(path)
    }

    /// Resolve declarations in the mounted tree.
    pub fn elements(&self, query: ElementQuery) -> Result<Vec<ElementRef>> {
        self.canvas.elements(query)
    }
    /// Resolve one mounted declaration.
    pub fn element_ref(&self, query: impl Into<ElementQuery>) -> Result<ElementRef> {
        self.canvas.element_ref(query)
    }
    /// Inspect the addressed declaration and its occurrence.
    pub fn element_info(&self, reference: &ElementRef) -> Result<ElementInfo> {
        self.canvas.element_info(reference)
    }
    /// Inspect the addressed declaration's properties.
    pub fn element_properties(&self, reference: &ElementRef) -> Result<ElementProperties> {
        self.canvas.element_properties(reference)
    }
    /// Snapshot one declaration.
    pub fn read_element(&self, reference: &ElementRef) -> Result<ElementSnapshot> {
        self.canvas.read_element(reference)
    }
    /// Edit existing mounted declarations atomically.
    pub fn edit_elements(
        mut self,
        references: impl IntoIterator<Item = ElementRef>,
        edits: impl IntoIterator<Item = ElementEdit>,
    ) -> Result<Self> {
        self.canvas = self.canvas.edit_elements(references, edits)?;
        Ok(self)
    }
    /// Replace one mounted declaration.
    pub fn replace_element(
        mut self,
        reference: &ElementRef,
        replacement: impl Into<ElementSnapshot>,
    ) -> Result<Self> {
        self.canvas = self.canvas.replace_element(reference, replacement)?;
        Ok(self)
    }
    /// Reorder layers within one panel.
    pub fn move_elements(
        mut self,
        references: impl IntoIterator<Item = ElementRef>,
        order: LayerOrder,
    ) -> Result<Self> {
        self.canvas = self.canvas.move_elements(references, order)?;
        Ok(self)
    }
    /// Remove mounted declarations.
    pub fn remove_elements(
        mut self,
        references: impl IntoIterator<Item = ElementRef>,
    ) -> Result<Self> {
        self.canvas = self.canvas.remove_elements(references)?;
        Ok(self)
    }
    /// Enumerate the original scientific roles.
    pub fn data_roles(&self) -> Result<Vec<DataRoleInfo>> {
        self.canvas.data_roles()
    }
    /// Enumerate the roles of one mounted declaration.
    pub fn data_roles_at(&self, target: &ElementRef) -> Result<Vec<DataRoleInfo>> {
        self.canvas.data_roles_at(target)
    }
    /// Enumerate roles at one panel.
    pub fn data_roles_in(&self, panel: &PanelPath) -> Result<Vec<DataRoleInfo>> {
        self.canvas.data_roles_in(panel)
    }
    /// Read data by its mounted role.
    pub fn data(&self, selector: impl Into<DataSelector>) -> Result<DataValue> {
        self.canvas.data(selector)
    }
}
