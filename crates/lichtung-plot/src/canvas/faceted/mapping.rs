//! Mount generated plots once. Only a member change or a new effective draw
//! executes an author function. Axis sharing and layout consume native plots.

pub(super) mod recipe;

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use super::{child_plot, dimension_index, FacetLayout, Faceted, Footprint};
use crate::{
    data::{
        source::{collect_source, source_arc},
        IntoPanelDraw, IntoPanelInputs, PanelDraw, PanelInputs, RawKey, SourceRows,
    },
    elements::ViewTarget,
    layout::{
        fit::reserve_growth, FacetDimension, FacetKey, FacetMarginMode, FacetSpec, PanelPath,
    },
    spec::{FacetDimensions, FacetMembers},
    Error, Plot, Result,
};

/// What a draw contributes to each addressed data facet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FacetMapMode {
    /// Install a new child, retiring its previous drawing and appended layers.
    Replace,
    /// Append the returned scientific layers, preserving the mounted child.
    Overlay,
}

#[derive(Clone)]
pub(super) struct Mapping {
    dimensions: Arc<FacetDimensions>,
    draw: Arc<BoundDraw>,
    shrink: Option<bool>,
    inputs: PanelInputs,
    // Indexed by the immutable acquisition ordinal, not a physical grid slot.
    members: Vec<Member>,
    // Each request here introduced at least one new family of pooled cells.
    // Keep its selection rather than the row sets from the original table.
    margins: Vec<Margin>,
}

#[derive(Clone)]
struct Margin {
    over: Arc<Vec<RawKey>>,
    mode: FacetMarginMode,
    draw: Arc<BoundDraw>,
    start: usize,
}

// One validated field set per attachment, shared by its actual members.
// Rows and ID changes are projected from the current parent at execution.
struct BoundDraw {
    draw: PanelDraw,
    fields: PanelInputs,
}

impl BoundDraw {
    fn bind(draw: PanelDraw, base: &PanelInputs) -> Result<Arc<Self>> {
        let fields = draw.bind_inputs(base)?;
        source_arc(Self { draw, fields })
    }
}

#[derive(Clone)]
struct Member {
    group: Arc<FacetMembers>,
    // A manually replaced child has independent rows. Later overlay draws
    // still use this original group's slots.
    primary: Option<Arc<BoundDraw>>,
    overlays: Vec<Append>,
}

#[derive(Clone)]
struct Append {
    draw: Arc<BoundDraw>,
    slots: Vec<usize>,
}

impl Member {
    fn new(group: FacetMembers, draw: &Arc<BoundDraw>) -> Result<Self> {
        Ok(Self {
            group: source_arc(group)?,
            primary: Some(draw.clone()),
            overlays: Vec::new(),
        })
    }

    fn append(
        &mut self,
        host: &mut crate::builder::PlotDescription,
        draw: &Arc<BoundDraw>,
        plot: Plot,
    ) -> Result<()> {
        let source = child_plot(&self.group.cell, plot)?;
        let options = crate::elements::Overlay::default();
        let slots = (|| {
            let entries = crate::elements::overlay::build_overlay_entries(
                host,
                &source,
                &options,
                host.added_layers_spec().len(),
            )?;
            host.apply_overlay_and_push_contents(entries, &options, None, None)
        })()
        .map_err(|error: Error| error.with_prefix(&format!("overlay at {:?}", self.group.cell)))?;
        reserve_growth(&mut self.overlays, 1, "mapped overlays")?;
        self.overlays.push(Append {
            draw: draw.clone(),
            slots,
        });
        Ok(())
    }
}

impl Mapping {
    pub(super) fn detach(&mut self, ordinal: usize) {
        let member = &mut self.members[ordinal];
        member.primary = None;
        member.overlays.clear();
    }

    fn draw(&self, group: &FacetMembers, bound: &BoundDraw) -> Result<Plot> {
        let path = PanelPath::root().facet(group.cell.try_copy()?);
        let panel = bound.fields.project_on(&self.inputs, path, &group.slots)?;
        let plot = bound.draw.generate(&panel)?;
        let shrink = self.shrink.or(plot.get_facet_shrink()).unwrap_or(true);
        Ok(plot.facet_shrink(shrink))
    }
}

impl Plot {
    /// Draw each occupied combination of actual input rows once. A numeric
    /// iterator binds aliases by name; use [PanelInputs] for mixed columns,
    /// explicit roles or observation identities known at construction.
    pub fn facet_map<R: FacetDimension, C: FacetDimension>(
        spec: FacetSpec<R, C>,
        inputs: impl IntoPanelInputs,
        draw: impl IntoPanelDraw,
    ) -> Result<Faceted> {
        let dimensions = source_arc(FacetDimensions::bind(&spec)?)?;
        let inputs = inputs.into_panel_inputs()?;
        let mut root = Self::mapped_root(dimensions, inputs, draw.into_panel_draw())?
            .facet_axes(spec.get_axes())
            .facet_space(spec.get_space())
            .facet_empty(spec.get_empty())?;
        if spec.scale_policy() != root.scales {
            root = root.facet_scales(spec.scale_policy())?;
        }
        // Initial grid coordinates are first-observation dictionary ordinals.
        // The shared mover takes one rank per occupied cell in acquisition order.
        let mut orders = spec.into_orders();
        if root.layout == FacetLayout::Grid {
            for (side, order) in orders.iter_mut().enumerate() {
                if let Some(order) = order {
                    order.ranks = collect_source(root.positions().authored.iter().map(|&slot| {
                        let (r, c) = root
                            .canvas
                            .placements
                            .grid_coord(slot)
                            .expect("occupied facet");
                        Ok(order.ranks[[r, c][side]])
                    }))?;
                }
            }
        }
        let [rows, columns] = orders;
        root.apply_orders(rows, columns)
    }

    fn mapped_root(
        dimensions: Arc<FacetDimensions>,
        inputs: PanelInputs,
        draw: PanelDraw,
    ) -> Result<Faceted> {
        let count = inputs.len();
        if count != dimensions.len() {
            return Err(Error::Data(
                format!(
                    "facet_map: {count} input rows for {} facet rows",
                    dimensions.len()
                )
                .into(),
            ));
        }
        let draw = BoundDraw::bind(draw, &inputs)?;
        let members = collect_source(
            dimensions
                .ordinary()?
                .into_iter()
                .map(|g| Member::new(g, &draw)),
        )?;
        let mapping = Mapping {
            dimensions,
            draw,
            shrink: None,
            margins: Vec::new(),
            members,
            inputs,
        };
        // Validate each returned owner before asking for the next one.
        let plots = mapping.members.iter().map(|m| {
            Ok((
                m.group.cell.try_copy()?,
                mapping.draw(&m.group, &mapping.draw)?,
            ))
        });
        let mut root = Plot::collect_facets(plots, mapping.dimensions.layout)?;
        root.mapping = Some(source_arc(mapping)?);
        Ok(root)
    }
}

impl Faceted {
    /// Original role inventory for resolving new draw declarations.
    #[doc(hidden)]
    pub fn mapped_inputs(&self) -> Option<&PanelInputs> {
        self.mapping.as_ref().map(|m| &m.inputs)
    }

    fn mapped_member(&self, path: &PanelPath) -> Result<&Member> {
        let ordinal = self.positions().cells[self.index(path)?].ordinal;
        let mapping = self
            .mapping
            .as_ref()
            .ok_or_else(|| Error::Data("not a data facet".into()))?;
        Ok(&mapping.members[ordinal])
    }

    /// Owner of the mapped primary, absent after an independent replacement.
    #[doc(hidden)]
    pub fn mapped_primary_draw(&self, path: &PanelPath) -> Result<Option<&PanelDraw>> {
        Ok(self.mapped_member(path)?.primary.as_ref().map(|b| &b.draw))
    }

    /// Overlay draws and original slot groups, including slots removed since
    /// installation. Language bindings pin callbacks only for live layers.
    #[doc(hidden)]
    pub fn mapped_overlay_draws(
        &self,
        path: &PanelPath,
    ) -> Result<impl DoubleEndedIterator<Item = (&PanelDraw, &[usize])>> {
        Ok(self
            .mapped_member(path)?
            .overlays
            .iter()
            .map(|entry| (&entry.draw.draw, entry.slots.as_slice())))
    }

    fn take_mapping(&mut self, operation: &str) -> Result<Arc<Mapping>> {
        self.mapping.take().ok_or_else(|| {
            let message = format!(
                "{operation} requires a data facet; facet_series plots own independent row domains"
            );
            Error::Data(message.into())
        })
    }

    /// Select statistical-output training (`true`) or include the raw
    /// same-quantity observations (`false`) on every data-derived panel.
    /// This changes the training request without redrawing any member.
    pub fn facet_shrink(mut self, shrink: bool) -> Result<Self> {
        let mut mapping = self.take_mapping("facet_shrink")?;
        if mapping.shrink != Some(shrink) {
            Arc::make_mut(&mut mapping).shrink = Some(shrink);
            let placements = Arc::make_mut(&mut self.canvas.placements);
            for index in 0..placements.grid_len() {
                crate::operation::check()?;
                let ordinal = placements.facets.as_ref().expect("facet root").cells[index].ordinal;
                if mapping.members[ordinal].primary.is_some() {
                    placements
                        .plot_mut(index)
                        .expect("mapped plot")
                        .facet_shrink = Some(shrink);
                }
            }
        }
        self.mapping = Some(mapping);
        Ok(self)
    }

    /// The data facet's default policy, or `None` for independent plots.
    /// Individual draws may specify their own policy until explicitly overridden.
    #[must_use]
    pub fn get_facet_shrink(&self) -> Option<bool> {
        self.mapping
            .as_ref()
            .map(|mapping| mapping.shrink.unwrap_or(true))
    }

    /// Apply one drawing declaration to a fixed set of data facets.
    /// All addresses are resolved before the first call. Repeated addresses
    /// are drawn once in display order. On error a retained clone is unchanged.
    pub fn map_facets(
        mut self,
        draw: impl IntoPanelDraw,
        target: impl Into<ViewTarget>,
        mode: FacetMapMode,
    ) -> Result<Self> {
        let mut mapping = self.take_mapping("map_facets")?;
        let indices = self.targets(target.into())?;
        let draw = BoundDraw::bind(draw.into_panel_draw(), &mapping.inputs)?;
        let data = Arc::make_mut(&mut mapping);
        for index in indices {
            let ordinal = self.positions().cells[index].ordinal;
            let plot = data.draw(&data.members[ordinal].group, &draw)?;
            let member = &mut data.members[ordinal];
            match mode {
                FacetMapMode::Replace => {
                    self.replace_child(index, plot)?;
                    member.primary = Some(draw.clone());
                    member.overlays.clear();
                }
                FacetMapMode::Overlay => {
                    member.append(self.mapped_plot_mut(index), &draw, plot)?;
                }
            }
        }
        self.mapping = Some(mapping);
        Ok(self)
    }

    fn mapped_plot_mut(&mut self, index: usize) -> &mut crate::builder::PlotDescription {
        Arc::make_mut(&mut self.canvas.placements)
            .plot_mut(index)
            .expect("mapped plot")
    }

    /// Rebind exact observation identities on the parent input. Explicit
    /// `replace_panel` children keep their independent data and identities.
    pub fn source_rows(mut self, rows: SourceRows) -> Result<Self> {
        let mut mapping = self.take_mapping("source_rows")?;
        if rows.len() != mapping.dimensions.len() {
            return Err(Error::Data(
                format!(
                    "facet source_rows: {} identities for {} observations",
                    rows.len(),
                    mapping.dimensions.len()
                )
                .into(),
            ));
        }
        if mapping
            .inputs
            .get_source_rows()
            .is_some_and(|bound| bound.get_source() == rows.get_source() && bound == &rows)
        {
            self.mapping = Some(mapping);
            return Ok(self);
        }
        let inputs = mapping.inputs.clone().source_rows(rows)?;
        let data = Arc::make_mut(&mut mapping);
        data.inputs = inputs;
        for ordinal in 0..data.members.len() {
            crate::operation::check()?;
            let slot = self.positions().authored[ordinal];
            let group = data.members[ordinal].group.clone();
            let mut overlays = std::mem::take(&mut data.members[ordinal].overlays);
            let mut installed = HashSet::new();
            if !overlays.is_empty() {
                let host = self.canvas.placements.plot(slot).expect("mapped plot");
                installed
                    .try_reserve(host.added_layers_spec().len())
                    .map_err(|e| Error::Data(format!("mapped layer indices: {e}").into()))?;
                installed.extend(host.added_layers_spec().iter().map(|entry| entry.slot));
                // A deleted occurrence must not return on a later rebind.
                overlays.retain(|o| o.slots.iter().any(|id| installed.contains(id)));
                if data.members[ordinal].primary.is_none() && !overlays.is_empty() {
                    // Keep the independently mounted primary and its edits.
                    let mut mapped = HashSet::new();
                    for overlay in &overlays {
                        mapped.try_reserve(overlay.slots.len()).map_err(|e| {
                            Error::Data(format!("mapped overlay slots: {e}").into())
                        })?;
                        mapped.extend(overlay.slots.iter().copied());
                    }
                    super::strip_layers(self.mapped_plot_mut(slot), |id| mapped.contains(&id));
                }
            }
            if let Some(draw) = &data.members[ordinal].primary {
                self.replace_child(slot, data.draw(&group, draw)?)?;
            }
            // A draw may contribute multiple layers. Replay deletions by
            // ordinal within that draw, never by an old host slot number.
            let mut removed = HashSet::new();
            for overlay in overlays {
                let plot = data.draw(&group, &overlay.draw)?;
                let member = &mut data.members[ordinal];
                member.append(self.mapped_plot_mut(slot), &overlay.draw, plot)?;
                let next = &member.overlays.last().expect("just appended").slots;
                for (i, old) in overlay.slots.iter().enumerate() {
                    if !installed.contains(old) {
                        if next.len() != overlay.slots.len() {
                            return Err(Error::Data(
                                format!(
                                    "overlay at {:?} changed layer count after a partial removal",
                                    group.cell
                                )
                                .into(),
                            ));
                        }
                        removed.try_reserve(1).map_err(|e| {
                            Error::Data(format!("removed overlay slots: {e}").into())
                        })?;
                        removed.insert(next[i]);
                    }
                }
            }
            if !removed.is_empty() {
                super::strip_layers(self.mapped_plot_mut(slot), |id| removed.contains(&id));
            }
        }
        self.mapping = Some(mapping);
        Ok(self)
    }

    /// Add data subtotals, pooling each requested field with its inner fields.
    pub fn facet_margins(self, over: impl IntoIterator<Item = impl Into<RawKey>>) -> Result<Self> {
        self.facet_margins_with(over, FacetMarginMode::Nested)
    }

    /// Add only missing subtotals under the specified pooling rule. Repeating
    /// a request leaves already installed panels and their edits alive.
    pub fn facet_margins_with(
        self,
        over: impl IntoIterator<Item = impl Into<RawKey>>,
        mode: FacetMarginMode,
    ) -> Result<Self> {
        self.add_margins(over, mode, None)
    }

    /// Choose a different drawing for newly created subtotals. Use
    /// `map_facets` to change a subtotal that is already installed.
    pub fn facet_margins_draw(
        self,
        over: impl IntoIterator<Item = impl Into<RawKey>>,
        mode: FacetMarginMode,
        draw: impl IntoPanelDraw,
    ) -> Result<Self> {
        self.add_margins(over, mode, Some(draw.into_panel_draw()))
    }

    fn add_margins(
        mut self,
        over: impl IntoIterator<Item = impl Into<RawKey>>,
        mode: FacetMarginMode,
        draw: Option<PanelDraw>,
    ) -> Result<Self> {
        let mut mapping = self.take_mapping("facet_margins")?;
        let (over, mut groups) = mapping.dimensions.margins(over, mode)?;
        groups.retain(|group| !self.positions().slots.contains_key(&group.cell));
        if !groups.is_empty() {
            let draw = match draw {
                Some(draw) => BoundDraw::bind(draw, &mapping.inputs)?,
                None => mapping.draw.clone(),
            };
            let data = Arc::make_mut(&mut mapping);
            reserve_growth(&mut data.margins, 1, "facet margins")?;
            data.margins.push(Margin {
                over: source_arc(over)?,
                mode,
                draw: draw.clone(),
                start: data.members.len(),
            });
            self.extend_members(data, groups, &draw)?;
            let scales = self.scales;
            self = self.facet_scales(scales)?;
        }
        self.mapping = Some(mapping);
        Ok(self)
    }

    fn extend_members(
        &mut self,
        mapping: &mut Mapping,
        groups: Vec<FacetMembers>,
        draw: &Arc<BoundDraw>,
    ) -> Result<()> {
        // Existing physical coordinates, including explicit reorders, remain
        // fixed. A new side key starts one track, never a dense set of holes.
        let mut rows = HashMap::new();
        let mut columns = HashMap::new();
        if self.layout == FacetLayout::Grid {
            let old = self.positions();
            super::super::reserve_canvas_range_map(&mut rows, self.canvas.rows, "facet rows")?;
            super::super::reserve_canvas_range_map(
                &mut columns,
                self.canvas.columns,
                "facet columns",
            )?;
            for (index, entry) in old.cells.iter().enumerate() {
                crate::operation::check()?;
                let (r, c) = entry.cell.grid_levels().expect("crossed key");
                let (i, j) = self
                    .canvas
                    .placements
                    .grid_coord(index)
                    .expect("occupied facet");
                rows.insert(r.clone(), i);
                columns.insert(c.clone(), j);
            }
        }
        let placements = Arc::make_mut(&mut self.canvas.placements);
        reserve_growth(&mut mapping.members, groups.len(), "mapped membership")?;
        for group in groups {
            let plot = child_plot(&group.cell, mapping.draw(&group, draw)?)?;
            let index = placements.grid_len();
            let (row, column) = match self.layout {
                FacetLayout::Grid => {
                    let (r, c) = group.cell.grid_levels().expect("crossed key");
                    (
                        next_track(&mut rows, &mut self.row_order, r)?,
                        next_track(&mut columns, &mut self.column_order, c)?,
                    )
                }
                FacetLayout::Row => {
                    append_order(
                        &mut self.row_order,
                        group.cell.single_level().expect("single key"),
                    )?;
                    (index, 0)
                }
                FacetLayout::Column | FacetLayout::Wrap(_) => {
                    append_order(
                        &mut self.column_order,
                        group.cell.single_level().expect("single key"),
                    )?;
                    if let FacetLayout::Wrap(width) = self.layout {
                        (index / width.get(), index % width.get())
                    } else {
                        (0, index)
                    }
                }
            };
            placements.append_facet(
                source_arc(group.cell.try_copy()?)?,
                Footprint {
                    row,
                    column,
                    row_span: 1,
                    column_span: 1,
                },
                plot,
            )?;
            mapping.members.push(Member::new(group, draw)?);
        }
        if self.layout == FacetLayout::Grid {
            placements.reorder_facets(|_, _| {})?;
        }
        (self.canvas.rows, self.canvas.columns) = placements.shape();
        Ok(())
    }
}

fn next_track(
    indices: &mut HashMap<FacetKey, usize>,
    order: &mut Option<Arc<Vec<FacetKey>>>,
    key: &FacetKey,
) -> Result<usize> {
    let count = indices.len();
    let index = dimension_index(indices, key)?;
    if index == count {
        append_order(order, key)?;
    }
    Ok(index)
}

fn append_order(order: &mut Option<Arc<Vec<FacetKey>>>, key: &FacetKey) -> Result<()> {
    if let Some(keys) = order {
        let keys = Arc::make_mut(keys);
        reserve_growth(keys, 1, "facet order")?;
        keys.push(key.clone());
    }
    Ok(())
}
