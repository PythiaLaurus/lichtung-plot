//! Independently owned scientific plots mounted at exact facet addresses.

mod controls;
use controls::Controls;
mod empty;
pub(crate) use empty::Crossings;
mod mapping;
pub use mapping::FacetMapMode;
mod order;
pub(crate) mod recipe;
pub(crate) mod style;

use std::{collections::HashMap, num::NonZeroUsize, path::Path, sync::Arc};

use super::{
    placement::{Footprint, Placements},
    Canvas, PanelContent,
};
use crate::builder::strip_layers;
use crate::{
    builder::PlotDescription,
    coordinates::{AxisOptions, AxisRef},
    data::{source::collect_source, DataRoleInfo, DataSelector, DataValue},
    elements::{
        ElementEdit, ElementInfo, ElementProperties, ElementQuery, ElementRef, ElementSnapshot,
        GuideSpec, LayerOrder, PickFrame, PlotTextAnnotation, ViewTarget,
    },
    guides::{CanvasLegendPolicy, LegendComposition},
    kind::Marker,
    layout::{FacetCell, FacetKey, FacetScales, FacetSpace, PanelPath},
    operation::OperationOptions,
    output::PngOptions,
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

/// Keep the declaration with the occupied slots so a Canvas snapshot
/// shares the same mapping and edits. Only occupied slots are addressable.
#[derive(Clone)]
pub(super) struct FacetPositions {
    layout: FacetLayout,
    mapping: Option<Arc<mapping::Mapping>>,
    scales: FacetScales,
    row_order: Option<Arc<Vec<FacetKey>>>,
    column_order: Option<Arc<Vec<FacetKey>>>,
    pub(super) axes: crate::layout::FacetAxes,
    pub(super) space: FacetSpace,
    retained: empty::Retained,
    pub(super) slots: HashMap<Arc<FacetCell>, usize>,
    pub(super) cells: Vec<Arc<super::strip::FacetSlot>>,
    // Acquisition ordinal -> occupied slot. Sparse row-major order alone
    // cannot reconstruct the order of first encounters along each axis.
    pub(super) authored: Vec<usize>,
    guide_error: Option<String>,
    pub(super) edits: HashMap<usize, PanelEdits>,
}

impl FacetPositions {
    // A joint subtotal can fill the crossing of two earlier marginal tracks.
    pub(super) fn occupy_crossing(
        &mut self,
        index: usize,
        cell: &FacetCell,
        plot: &mut PlotDescription,
    ) -> Result<()> {
        let Some(edit) = self.retained.edits.remove(cell) else {
            return Ok(());
        };
        let owner = self.edits.entry(index).or_default();
        if let Some(theme) = edit.theme {
            owner.root.set_theme(plot, Some(theme));
        }
        for note in edit.notes {
            owner.annotation_slots.push(plot.payload.next_added_slot);
            plot.push_panel_annotation(note.declaration()?.facet(cell.try_copy()?));
        }
        Ok(())
    }

    pub(super) fn validate_axes(&self, index: usize, plot: &PlotDescription) -> Result<()> {
        if let Some(edits) = self.edits.get(&index) {
            if edits.root.axes > 0
                || plot
                    .added_layers_spec()
                    .iter()
                    .any(|entry| edits.owns_annotation(entry.slot) && entry.guide().is_some())
            {
                self.require_axes(index, plot)?;
            }
            edits
                .validate_controls(plot)
                .map_err(|e| e.with_prefix(&format!("facet {:?}", self.cells[index].cell)))?;
        }
        Ok(())
    }

    fn require_axes(&self, index: usize, plot: &PlotDescription) -> Result<()> {
        if !super::ranges::has_range_pair(plot) {
            let detail = match plot.kind() {
                crate::plots::PlotKind::Matrix => {
                    "Matrix has no unique axis pair; address a matrix(x, y) region".to_owned()
                }
                kind => format!("{} has no scientific axes", kind.name()),
            };
            return Err(Error::Data(
                format!("facet {:?}: {detail}", self.cells[index].cell).into(),
            ));
        }
        Ok(())
    }

    pub(super) fn validate_targets(&self) -> Result<()> {
        if let Some(message) = &self.guide_error {
            return Err(Error::Data(message.clone().into()));
        }
        Ok(())
    }
}

/// Ownership boundaries, not copies of the installed declarations. Native
/// element edits and removals therefore participate in later replacement.
#[derive(Clone, Default)]
pub(super) struct PanelEdits {
    // Slots grow monotonically, but replacing a drawing's primary also
    // allocates a new slot. Only the exact slots we installed belong here.
    annotation_slots: Vec<usize>,
    root: Controls,
    elements: Option<Box<crate::builder::mount::MountEdits>>,
    regions: HashMap<PanelPath, controls::RegionEdits>,
}

impl PanelEdits {
    fn owns_annotation(&self, slot: usize) -> bool {
        self.annotation_slots.binary_search(&slot).is_ok()
    }

    fn snapshot(&self, mut plot: PlotDescription) -> Result<PlotDescription> {
        self.strip_axes(&mut plot)?;
        if !self.annotation_slots.is_empty() {
            strip_layers(&mut plot, |slot| self.owns_annotation(slot));
        }
        Ok(plot)
    }

    fn reattach(
        &mut self,
        old: &PlotDescription,
        new: &mut PlotDescription,
        cell: &FacetCell,
    ) -> Result<()> {
        self.elements = None;
        self.retire_region_elements();
        self.reattach_controls(old, new)?;
        if !self.annotation_slots.is_empty() {
            let mut slots = Vec::new();
            let mut births = HashMap::new();
            for entry in old
                .added_layers_spec()
                .iter()
                .filter(|e| self.owns_annotation(e.slot))
            {
                crate::operation::check()?;
                let mut content = entry.content.clone();
                if let crate::builder::AddedLayerContent::Authored(layer) = &mut content {
                    layer.refresh_identity(|from, to| {
                        births.insert(from, to);
                    });
                } else {
                    content.refresh_identity();
                }
                slots.push(new.push_mounted_content(content, Some(cell))?);
            }
            self.annotation_slots = slots;
            for (key, record) in &old.payload.element_overrides {
                if let Some(instance) = births.get(&key.instance) {
                    let mut new_key = key.clone();
                    new_key.instance.clone_from(instance);
                    new.payload_mut()
                        .element_overrides
                        .insert(new_key, record.clone());
                }
            }
        }
        Ok(())
    }
}

fn dimension_index(indices: &mut HashMap<FacetKey, usize>, key: &FacetKey) -> Result<usize> {
    let next = indices.len();
    super::reserve_canvas_range_map(indices, 1, "facet dimension")?;
    Ok(*indices.entry(key.clone()).or_insert(next))
}

fn child_plot(cell: &FacetCell, source: impl FacetPlotSource) -> Result<PlotDescription> {
    let plot = source.into_facet_plot()?.into_description();
    if plot.has_facets() {
        return Err(Error::Data(
            format!("facet {cell:?} cannot nest a row-faceted plot").into(),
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
        Self::collect_facets(panels.into_iter().map(Ok), layout)
    }

    fn collect_facets<K: Into<FacetCell>, S: FacetPlotSource>(
        panels: impl Iterator<Item = Result<(K, S)>>,
        layout: FacetLayout,
    ) -> Result<Faceted> {
        let mut rows = HashMap::new();
        let mut columns = HashMap::new();
        let mut positions = FacetPositions {
            layout,
            mapping: None,
            scales: FacetScales::Fixed,
            row_order: None,
            column_order: None,
            axes: crate::layout::FacetAxes::default(),
            space: FacetSpace::default(),
            retained: empty::Retained::default(),
            slots: HashMap::new(),
            cells: Vec::new(),
            authored: Vec::new(),
            guide_error: None,
            edits: HashMap::new(),
        };
        let mut panels = collect_source(panels.enumerate().map(|(i, item)| {
            let (key, source) = item?;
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
        // Keep the old physical row-major occurrence order, without materializing
        // the Cartesian product. Track coordinates live only on the footprint.
        if layout == FacetLayout::Grid {
            panels.sort_unstable_by_key(|(_, row, column, _)| (*row, *column));
        }
        positions.authored = collect_source((0..count).map(Ok))?;
        positions.cells =
            collect_source(panels.iter().enumerate().map(|(slot, (cell, _, _, _))| {
                let index = positions.slots.get_mut(cell).expect("collected cell");
                let ordinal = *index;
                positions.authored[ordinal] = slot;
                *index = slot;
                Ok(Arc::new(super::strip::FacetSlot::new(
                    cell.clone(),
                    ordinal,
                )))
            }))?;
        let plots = panels.into_iter().map(|(_, row, column, plot)| {
            (
                Footprint {
                    row,
                    column,
                    row_span: 1,
                    column_span: 1,
                },
                plot,
            )
        });
        let canvas = Canvas::from_placements(Placements::faceted(height, width, positions, plots)?);
        Faceted { canvas }.facet_scales(FacetScales::Fixed)
    }
}

impl Placements {
    // A Canvas edit at a facet address belongs to this occurrence too.
    // For a mapped member, the next build generates a new child.
    pub(super) fn set_facet_axis(
        &mut self,
        index: usize,
        axis: AxisRef,
        edit: AxisOptions,
    ) -> Result<()> {
        let plot = self.plot(index).expect("occupied facet");
        self.facets
            .as_ref()
            .expect("facet root")
            .require_axes(index, plot)?;
        crate::builder::validate_axis_in_entry(plot, &ViewTarget::Each, &axis, &edit)
            .map_err(|err| err.with_prefix(&self.owner_label(index)))?;
        let (plot, edits) = self.facet_edit(index);
        edits.root.axis(plot, axis, edit)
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
    /// Choose per-plot, shared or hidden scientific guides for the whole grid.
    /// Shared contributions must be compatible at preparation time.
    #[must_use]
    pub fn legend_policy(mut self, policy: CanvasLegendPolicy) -> Self {
        self.canvas = self.canvas.legend_policy(policy);
        self
    }

    /// Combine compatible keys or keep separate sections in the shared legend.
    #[must_use]
    pub fn legend_composition(mut self, composition: LegendComposition) -> Self {
        self.canvas = self.canvas.legend_composition(composition);
        self
    }

    /// Control primary tick marks and labels without changing shared domains.
    #[must_use]
    pub fn facet_axes(mut self, axes: crate::layout::FacetAxes) -> Self {
        self.positions_mut().axes = axes;
        self
    }

    /// Current primary tick display policy.
    pub fn get_facet_axes(&self) -> crate::layout::FacetAxes {
        self.positions().axes
    }

    /// Size physical tracks by visible scientific spans, independently of domain sharing.
    #[must_use]
    pub fn facet_space(mut self, space: FacetSpace) -> Self {
        self.positions_mut().space = space;
        self
    }

    /// Current track sizing policy (default: [`FacetSpace::Equal`]).
    pub fn get_facet_space(&self) -> FacetSpace {
        self.positions().space
    }

    /// Share only the selected raw domains. Child formatting and direction remain local.
    pub fn facet_scales(mut self, scales: FacetScales) -> Result<Self> {
        self.positions_mut().scales = scales;
        self.canvas.clear_range_groups_in_place();
        // Store dense candidate slots, so reordering or replacing a child does
        // not stale the group. Registration resolves the actual axis owners.
        let [x, y] = scales.shared();
        let count = self.positions().cells.len();
        let candidates = || collect_source((0..count).map(Ok));
        if x {
            self.canvas
                .commit_x_range_group(crate::scales::RangeShare::Domain, candidates()?)?;
        }
        if y {
            self.canvas.commit_extra_range_group(
                AxisRef::Y,
                crate::scales::RangeShare::Domain,
                candidates()?,
            )?;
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
    /// Parent-owned guides, text annotations and axis overrides stay on the composite.
    pub fn get_panel(&self, path: &PanelPath) -> Result<Plot> {
        let index = self.index(path)?;
        let source = self.canvas.placements.plot(index).expect("resolved plot");
        let Some(edits) = self.positions().edits.get(&index) else {
            return Ok(Plot::from_recipe_description(source.clone()));
        };
        let mut plot = Plot::from_recipe_description(edits.snapshot(source.clone())?);
        // A snapshot keeps the effective explicit theme. It no longer has a
        // facet owner to reapply that theme when the Plot itself is exported.
        for (path, region) in &edits.regions {
            if region.controls.theme {
                let theme = plot.get_theme_in(path)?.cloned();
                plot = plot.theme_in(path.clone(), theme)?;
            }
        }
        Ok(plot)
    }

    /// Replace one plot with a fresh occurrence at the same address.
    pub fn replace_panel(mut self, path: &PanelPath, source: impl FacetPlotSource) -> Result<Self> {
        let index = self.index(path)?;
        let positions = self.positions_mut();
        if let Some(mapping) = &mut positions.mapping {
            Arc::make_mut(mapping).detach(positions.cells[index].ordinal);
        }
        self.replace_child(index, source)?;
        Ok(self)
    }

    fn replace_child(&mut self, index: usize, source: impl FacetPlotSource) -> Result<()> {
        let placements = Arc::make_mut(&mut self.canvas.placements);
        let cell = placements.facet_cell(index).expect("resolved facet");
        let mut plot = child_plot(cell, source)?;
        if placements
            .facets
            .as_ref()
            .is_some_and(|f| f.edits.contains_key(&index))
        {
            let cell = cell.clone();
            let (old, edits) = placements.facet_edit(index);
            edits
                .reattach(old, &mut plot, &cell)
                .map_err(|e| e.with_prefix(&format!("facet {cell:?}")))?;
        }
        placements.replace_facet(index, plot)
    }

    fn positions_mut(&mut self) -> &mut FacetPositions {
        let placements = Arc::make_mut(&mut self.canvas.placements);
        Arc::make_mut(placements.facets.as_mut().expect("facet root"))
    }

    fn positions(&self) -> &FacetPositions {
        self.canvas
            .placements
            .facets
            .as_deref()
            .expect("facet root")
    }

    /// Resolve a reusable original-key filter to the current occupied paths.
    pub fn select_panels(&self, selection: &crate::layout::PanelSelection) -> Result<ViewTarget> {
        let positions = self.positions();
        selection
            .resolve(
                matches!(positions.layout, FacetLayout::Row | FacetLayout::Grid),
                !matches!(positions.layout, FacetLayout::Row),
                positions.cells.iter().map(|entry| entry.cell.as_ref()),
            )
            .map(ViewTarget::Members)
    }

    fn targets(&self, target: ViewTarget) -> Result<Vec<usize>> {
        let indices = match target {
            ViewTarget::Facet(cell) => vec![self.index(&PanelPath::root().facet(cell))?],
            ViewTarget::Each => collect_source((0..self.positions().cells.len()).map(Ok))?,
            ViewTarget::Members(paths) => {
                let mut result = collect_source(paths.iter().map(|path| self.index(path)))?;
                if result.is_empty() {
                    return Err(Error::Data("empty facet target".into()));
                }
                result.sort_unstable();
                result.dedup();
                result
            }
        };
        Ok(indices)
    }

    fn edit_at(&mut self, index: usize, edit: impl FnOnce(&mut PlotDescription, &mut PanelEdits)) {
        let placements = Arc::make_mut(&mut self.canvas.placements);
        let (plot, edits) = placements.facet_edit(index);
        edit(plot, edits);
    }

    /// Place a measured x difference on the selected panels. Each panel
    /// captures its own current reference before any installation.
    pub fn scale_bar_with(
        mut self,
        length: impl Into<crate::coordinates::AxisBound>,
        options: crate::elements::ScaleBarOptions,
    ) -> Result<Self> {
        self.install_guide(GuideSpec::scale_bar(length, options)?)?;
        Ok(self)
    }

    /// Install a native guide in the addressed scientific occurrences.
    #[must_use]
    pub fn guide(mut self, guide: GuideSpec) -> Self {
        if let Err(error) = self.install_guide(guide) {
            let placements = Arc::make_mut(&mut self.canvas.placements);
            Arc::make_mut(placements.facets.as_mut().expect("facet root"))
                .guide_error
                .get_or_insert_with(|| format!("guide: {error}"));
        }
        self
    }

    /// Stage a guide for an owner that must reject invalid targets on mutation.
    /// Resolve the entire selection before changing any panel.
    #[doc(hidden)]
    pub fn install_guide(&mut self, mut guide: GuideSpec) -> Result<()> {
        let indices = self.annotation_targets(guide.take_target())?;
        let mut guides = Vec::new();
        for &index in &indices {
            let plot = self.canvas.placements.plot(index).expect("occupied facet");
            self.positions().require_axes(index, plot)?;
            let mut local = guide.clone();
            plot.bind_scale_bar(&mut local)?;
            guides.push(local);
        }
        for (index, guide) in indices.into_iter().zip(guides) {
            let cell = self.positions().cells[index].cell.as_ref().clone();
            self.edit_at(index, |plot, edits| {
                edits.annotation_slots.push(plot.payload.next_added_slot);
                plot.push_guide(guide.facet(cell));
            });
        }
        Ok(())
    }

    fn annotation_targets(&self, target: Option<ViewTarget>) -> Result<Vec<usize>> {
        self.targets(target.ok_or_else(|| {
            Error::Data("faceted annotation requires a facet or explicit target".into())
        })?)
    }

    /// Attach a parent-owned note to each selected plot. Each installation
    /// has its own identity and keeps the exact destination when read back.
    /// Replacing a child preserves the note and its local edits.
    pub fn text_annotation(mut self, mut note: PlotTextAnnotation) -> Result<Self> {
        let target = note.take_target().ok_or_else(|| {
            Error::Data("faceted annotation requires a facet or explicit target".into())
        })?;
        let (occupied, empty) = self.layout_targets(target)?;
        for key in empty {
            crate::spec::validate_empty_note(&key, note.position(), note.get_text())?;
            self.edit_empty(key, |edit| edit.add(note.clone()))?;
        }
        for index in occupied {
            crate::operation::check()?;
            let cell = self.positions().cells[index].cell.as_ref().clone();
            self.edit_at(index, |plot, edits| {
                edits.annotation_slots.push(plot.payload.next_added_slot);
                plot.push_panel_annotation(note.clone().facet(cell));
            });
        }
        Ok(self)
    }

    /// Override the selected occurrences' axes, before shared domains are trained.
    /// An explicit Matrix cell or Marginal strip must own a mounted drawing.
    pub fn axis_in(
        mut self,
        target: impl Into<ViewTarget>,
        axis: AxisRef,
        edit: AxisOptions,
    ) -> Result<Self> {
        let mut target = target.into();
        if self.edit_regions(&mut target, |plot, controls| {
            crate::builder::validate_axis_in_entry(plot, &ViewTarget::Each, &axis, &edit)?;
            controls.axis(plot, axis.clone(), edit.clone())
        })? {
            return Ok(self);
        }
        let targets = self.targets(target)?;
        let (&last, others) = targets.split_last().expect("nonempty facet target");
        let placements = Arc::make_mut(&mut self.canvas.placements);
        for &index in others {
            placements.set_facet_axis(index, axis.clone(), edit.clone())?;
        }
        placements.set_facet_axis(last, axis, edit)?;
        Ok(self)
    }

    /// Set or clear the actual child's explicit theme, retaining its construction default.
    /// A region suffix selects only that mounted drawing.
    pub fn theme_in(
        mut self,
        target: impl Into<ViewTarget>,
        theme: impl Into<Option<Theme>>,
    ) -> Result<Self> {
        let theme = theme.into().map(Arc::new);
        let mut target = target.into();
        if self.edit_regions(&mut target, |plot, controls| {
            controls.set_theme(plot, theme.clone());
            Ok(())
        })? {
            return Ok(self);
        }
        let (occupied, empty) = self.layout_targets(target)?;
        for key in empty {
            self.edit_empty(key, |edit| {
                edit.theme.clone_from(&theme);
                Ok(())
            })?;
        }
        for index in occupied {
            self.edit_at(index, |plot, edits| {
                edits.root.set_theme(plot, theme.clone());
            });
        }
        Ok(self)
    }

    /// Set the outer CSS width and measure height.
    #[must_use]
    pub fn width(mut self, width: u32) -> Self {
        self.canvas = self.canvas.width(width);
        self
    }

    /// Set the outer CSS height at natural width.
    #[must_use]
    pub fn height(mut self, height: u32) -> Self {
        self.canvas = self.canvas.height(height);
        self
    }

    /// Cap the natural outer CSS width and measure height.
    #[must_use]
    pub fn max_width(mut self, maximum: u32) -> Self {
        self.canvas = self.canvas.max_width(maximum);
        self
    }

    /// Restore natural width and measured height.
    #[must_use]
    pub fn clear_size(mut self) -> Self {
        self.canvas = self.canvas.clear_size();
        self
    }

    /// Read the root request before layout, or None for natural sizing.
    #[must_use]
    pub fn get_size(&self) -> Option<crate::layout::SizeRequest> {
        self.canvas.get_size()
    }

    /// Request an exact physical page for the complete set of panels.
    pub fn size_with_unit(
        mut self,
        width: f64,
        height: f64,
        unit: crate::layout::SizeUnit,
    ) -> Result<Self> {
        self.canvas = self.canvas.size_with_unit(width, height, unit)?;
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

    /// Validate this configuration without publishing it using this call's operation options.
    pub fn preflight_with_operation(&self, operation: &OperationOptions) -> Result<()> {
        self.canvas.preflight_with_operation(operation)
    }

    /// Measure the native panel tree and decorations.
    pub fn layout_report(&self) -> Result<crate::layout::LayoutReport> {
        self.canvas.layout_report()
    }

    /// Measure the native panel tree and decorations using this call's operation options.
    pub fn layout_report_with_operation(
        &self,
        operation: &OperationOptions,
    ) -> Result<crate::layout::LayoutReport> {
        self.canvas.layout_report_with_operation(operation)
    }

    /// Prepare and freeze this composite.
    pub fn render(&self) -> Result<Output> {
        self.canvas.render()
    }

    /// Prepare and freeze this composite using this call's operation options.
    pub fn render_with_operation(&self, operation: &OperationOptions) -> Result<Output> {
        self.canvas.render_with_operation(operation)
    }

    /// Prepare output and its picking index together.
    pub fn render_for_picking(&self) -> Result<PickFrame> {
        self.canvas.render_for_picking()
    }

    /// Prepare output and its picking index together using this call's operation options.
    pub fn render_for_picking_with_operation(
        &self,
        operation: &OperationOptions,
    ) -> Result<PickFrame> {
        self.canvas.render_for_picking_with_operation(operation)
    }

    /// Freeze the output with its scientific results.
    pub fn render_with_results(&self) -> Result<crate::stats::RenderWithResults> {
        self.canvas.render_with_results()
    }

    /// Freeze the output with its scientific results using this call's operation options.
    pub fn render_with_results_with_operation(
        &self,
        operation: &OperationOptions,
    ) -> Result<crate::stats::RenderWithResults> {
        self.canvas.render_with_results_with_operation(operation)
    }

    /// Publish the composed SVG.
    pub fn svg(&self, path: impl AsRef<Path>) -> Result<Output> {
        self.canvas.svg(path)
    }

    /// Publish the composed SVG using this call's operation options.
    pub fn svg_with_operation(
        &self,
        path: impl AsRef<Path>,
        operation: &OperationOptions,
    ) -> Result<Output> {
        self.canvas.svg_with_operation(path, operation)
    }

    /// Publish SVG with selectable text.
    pub fn svg_preserve_text(&self, path: impl AsRef<Path>) -> Result<Output> {
        self.canvas.svg_preserve_text(path)
    }

    /// Publish SVG with selectable text using this call's operation options.
    pub fn svg_preserve_text_with_operation(
        &self,
        path: impl AsRef<Path>,
        operation: &OperationOptions,
    ) -> Result<Output> {
        self.canvas
            .svg_preserve_text_with_operation(path, operation)
    }

    /// Publish the composed PNG.
    pub fn png(&self, path: impl AsRef<Path>) -> Result<Output> {
        self.canvas.png(path)
    }

    /// Publish the composed PNG using this call's operation options.
    pub fn png_with_operation(
        &self,
        path: impl AsRef<Path>,
        operation: &OperationOptions,
    ) -> Result<Output> {
        self.canvas.png_with_operation(path, operation)
    }

    /// Publish a source-sized PNG preview.
    pub fn png_preview(&self, path: impl AsRef<Path>) -> Result<Output> {
        self.canvas.png_preview(path)
    }

    /// Publish a source-sized PNG preview using this call's operation options.
    pub fn png_preview_with_operation(
        &self,
        path: impl AsRef<Path>,
        operation: &OperationOptions,
    ) -> Result<Output> {
        self.canvas.png_preview_with_operation(path, operation)
    }

    /// Publish PNG with explicit device options.
    pub fn png_with_options(&self, path: impl AsRef<Path>, options: PngOptions) -> Result<Output> {
        self.canvas.png_with_options(path, options)
    }

    /// Publish PNG with explicit device options using this call's operation options.
    pub fn png_with_options_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: PngOptions,
        operation: &OperationOptions,
    ) -> Result<Output> {
        self.canvas
            .png_with_options_with_operation(path, options, operation)
    }

    /// Borrow the original floating placement at a panel or nested inset.
    #[doc(hidden)]
    pub fn component_placement(
        &self,
        panel: &PanelPath,
        order: usize,
    ) -> Result<Option<&crate::composition::Placement>> {
        self.canvas.component_placement(panel, order)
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
