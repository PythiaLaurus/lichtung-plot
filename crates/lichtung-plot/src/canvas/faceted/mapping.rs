//! Mount generated plots once. Only a member change or a new effective draw
//! executes an author function. Axis sharing and layout consume native plots.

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
    layout::{
        fit::reserve_growth, FacetCell, FacetDimension, FacetEmpty, FacetKey, FacetMarginMode,
        FacetSpace, FacetSpec, PanelPath,
    },
    spec::{FacetDimensions, FacetMembers},
    Error, Plot, Result,
};

#[derive(Clone)]
pub(super) struct Mapping {
    dimensions: Arc<FacetDimensions>,
    draw: PanelDraw,
    shrink: Option<bool>,
    inputs: PanelInputs,
    members: Vec<Arc<FacetMembers>>,
    detached: HashSet<FacetCell>,
}

impl Mapping {
    pub(super) fn detach(&mut self, cell: &FacetCell) -> Result<()> {
        self.detached
            .try_reserve(1)
            .map_err(|e| Error::Data(format!("independent replacements: {e}").into()))?;
        self.detached.insert(cell.try_copy()?);
        Ok(())
    }

    fn draw(&self, group: &FacetMembers) -> Result<Plot> {
        let path = PanelPath::root().facet(group.cell.try_copy()?);
        let panel = self.inputs.project(path, &group.slots)?;
        let plot = self.draw.generate(&panel)?;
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
        if spec.get_empty() != FacetEmpty::Drop || spec.get_space() != FacetSpace::Equal {
            return Err(Error::Data(
                "facet_map: generated panels require occupied cells and equal space".into(),
            ));
        }
        let members = collect_source(dimensions.ordinary()?.into_iter().map(source_arc))?;
        let mapping = Mapping {
            dimensions,
            draw: draw.into_panel_draw(),
            shrink: None,
            members,
            inputs,
            detached: HashSet::new(),
        };
        // Validate each returned owner before asking for the next one.
        let plots = mapping
            .members
            .iter()
            .map(|group| Ok((group.cell.try_copy()?, mapping.draw(group)?)));
        let mut root =
            Plot::collect_facets(plots, mapping.dimensions.layout)?.facet_axes(spec.get_axes());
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
        root = root.apply_orders(rows, columns)?;
        root.mapping = Some(source_arc(mapping)?);
        Ok(root)
    }
}

impl Faceted {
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
                if !mapping
                    .detached
                    .contains(placements.facet_cell(index).expect("occupied facet"))
                {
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
        Arc::make_mut(&mut mapping).inputs = inputs;
        for group in &mapping.members {
            if !mapping.detached.contains(&group.cell) {
                let slot = self.positions().slots[&group.cell];
                self.replace_child(slot, mapping.draw(group)?)?;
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
        mut self,
        over: impl IntoIterator<Item = impl Into<RawKey>>,
        mode: FacetMarginMode,
    ) -> Result<Self> {
        let mut mapping = self.take_mapping("facet_margins")?;
        let mut groups = mapping.dimensions.margins(over, mode)?;
        groups.retain(|group| !self.positions().slots.contains_key(&group.cell));
        if !groups.is_empty() {
            self.extend_members(Arc::make_mut(&mut mapping), groups)?;
            let scales = self.scales;
            self = self.facet_scales(scales)?;
        }
        self.mapping = Some(mapping);
        Ok(self)
    }

    fn extend_members(&mut self, mapping: &mut Mapping, groups: Vec<FacetMembers>) -> Result<()> {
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
            let plot = child_plot(&group.cell, mapping.draw(&group)?)?;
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
            mapping.members.push(source_arc(group)?);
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
