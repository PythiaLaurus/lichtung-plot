//! The Cartesian complement is a layout input, never an owner or a producer.
use super::{FacetCell, FacetKey, FacetLayout, Faceted, PanelPath, Placements, ViewTarget};
use crate::{
    canvas::{strip, tracks::CanvasGridAssignment, CanvasScope},
    data::{
        source::{collect_source, reserve_source},
        InstanceId,
    },
    elements::OccurrenceIdentity,
    layout::{
        fit::{self, FitScope, PlanError},
        AddressRole, ComponentAddress, FacetEmpty, PanelStep, PreparedTextRequirement,
        PreparedTextRole,
    },
    orchestrator::{
        elements_draw::empty_notes::{Destination, Note},
        facets::{check_capacity, MeasuredCell},
        root::GridSlot,
    },
    text::TextRequestContext,
    theme::ResolvedTheme,
    Error, Result, Theme,
};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Default)]
pub(super) struct Retained {
    pub(super) mode: FacetEmpty,
    // Only explicitly addressed crossings need persistent state.
    pub(super) edits: HashMap<FacetCell, Edit>,
}

#[derive(Clone)]
pub(super) struct Edit {
    placement: InstanceId,
    pub(super) theme: Option<Arc<Theme>>,
    pub(super) notes: Vec<Note>,
}

fn capacity(placements: &Placements) -> Result<usize> {
    let (rows, columns) = placements.shape();
    let n = rows
        .checked_mul(columns)
        .ok_or_else(|| Error::Data("facet grid overflow".into()))?;
    check_capacity(n)?;
    Ok(n)
}

impl Faceted {
    /// Retain unobserved grid crossings as layout-only panels. Wrap padding is never a panel.
    pub fn facet_empty(mut self, mode: FacetEmpty) -> Result<Self> {
        if mode == FacetEmpty::Drop {
            if let Some(cell) = self.positions().retained.edits.keys().next() {
                return Err(Error::Data(
                    format!("FacetEmpty::Drop would invalidate the empty facet target {cell:?}")
                        .into(),
                ));
            }
        } else if self.positions().layout == FacetLayout::Grid {
            capacity(&self.canvas.placements)?;
        }
        self.retained_mut().mode = mode;
        Ok(self)
    }

    /// Current policy for unobserved intersections (default: [`FacetEmpty::Drop`]).
    pub fn get_facet_empty(&self) -> FacetEmpty {
        self.positions().retained.mode
    }

    fn retained_mut(&mut self) -> &mut Retained {
        &mut self.positions_mut().retained
    }

    pub(super) fn edit_empty(
        &mut self,
        key: FacetCell,
        edit: impl FnOnce(&mut Edit) -> Result<()>,
    ) -> Result<()> {
        self.retained_mut().edit(key, edit)
    }

    // Each and all scientific edits intentionally bypass this extension.
    pub(super) fn layout_targets(
        &self,
        target: ViewTarget,
    ) -> Result<(Vec<usize>, Vec<FacetCell>)> {
        if self.get_facet_empty() != FacetEmpty::Keep
            || self.positions().layout != FacetLayout::Grid
            || matches!(target, ViewTarget::Each)
        {
            return Ok((self.targets(target)?, Vec::new()));
        }
        let paths = match target {
            ViewTarget::Facet(cell) => vec![PanelPath::root().facet(cell)],
            ViewTarget::Members(paths) if !paths.is_empty() => paths,
            _ => return Err(Error::Data("empty facet target".into())),
        };
        let positions = self.positions();
        let mut occupied = Vec::new();
        let mut empty = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut levels = None;
        for path in paths {
            crate::operation::check()?;
            if let [PanelStep::Facet(key)] = path.steps() {
                if !positions.slots.contains_key(key) {
                    if levels.is_none() {
                        levels = Some(Levels::new(&self.canvas.placements)?);
                    }
                    if let Some(slot) = levels.as_ref().unwrap().slot(key) {
                        seen.try_reserve(1)
                            .map_err(|e| Error::Data(format!("empty facet targets: {e}").into()))?;
                        if seen.insert(slot) {
                            fit::reserve_growth(&mut empty, 1, "empty facet targets")?;
                            empty.push(key.try_copy()?);
                        }
                        continue;
                    }
                }
            }
            fit::reserve_growth(&mut occupied, 1, "occupied facet targets")?;
            occupied.push(self.index(&path)?);
        }
        occupied.sort_unstable();
        occupied.dedup();
        Ok((occupied, empty))
    }
}

impl Retained {
    pub(super) fn edit(
        &mut self,
        key: FacetCell,
        edit: impl FnOnce(&mut Edit) -> Result<()>,
    ) -> Result<()> {
        let edits = &mut self.edits;
        crate::canvas::reserve_canvas_range_map(edits, 1, "empty facet declarations")?;
        let mut entry = match edits.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => entry,
            std::collections::hash_map::Entry::Vacant(entry) => entry.insert_entry(Edit {
                placement: InstanceId::new(),
                theme: None,
                notes: Vec::new(),
            }),
        };
        edit(entry.get_mut())?;
        if entry.get().theme.is_none() && entry.get().notes.is_empty() {
            entry.remove();
        }
        Ok(())
    }
}

impl Edit {
    pub(super) fn add(&mut self, note: crate::spec::PlotTextAnnotation) -> Result<()> {
        fit::reserve_growth(&mut self.notes, 1, "empty facet notes")?;
        self.notes.push(Note::independent(self.notes.len(), note)?);
        Ok(())
    }
}

// Side identities are reconstructed from the current occupied footprints,
// including any new subtotal levels, never from compact slot arithmetic.
pub(super) struct Levels<'a> {
    rows: HashMap<&'a FacetKey, usize>,
    columns: HashMap<&'a FacetKey, usize>,
}

impl<'a> Levels<'a> {
    pub(super) fn new(placements: &'a Placements) -> Result<Self> {
        let (height, width) = placements.shape();
        let mut rows = HashMap::new();
        let mut columns = HashMap::new();
        crate::canvas::reserve_canvas_range_map(&mut rows, height, "facet rows")?;
        crate::canvas::reserve_canvas_range_map(&mut columns, width, "facet columns")?;
        for (i, strip) in placements
            .facets
            .as_ref()
            .expect("facet grid")
            .cells
            .iter()
            .enumerate()
        {
            crate::operation::check()?;
            let (r, c) = strip.cell.grid_levels().expect("grid key");
            let (row, column) = placements.grid_coord(i).expect("occupied facet");
            rows.insert(r, row);
            columns.insert(c, column);
        }
        Ok(Self { rows, columns })
    }

    pub(super) fn slot(&self, cell: &FacetCell) -> Option<usize> {
        let (r, c) = cell.grid_levels()?;
        Some(self.rows.get(r)? * self.columns.len() + self.columns.get(c)?)
    }

    fn ordered(levels: HashMap<&'a FacetKey, usize>) -> Result<Vec<&'a FacetKey>> {
        let mut keys = collect_source(levels.keys().map(|&key| Ok(key)))?;
        for (key, rank) in levels {
            crate::operation::check()?;
            keys[rank] = key;
        }
        Ok(keys)
    }
}

#[derive(Default)]
pub(crate) struct Crossings {
    cells: Vec<Crossing>,
    pub(in crate::canvas) floors: [Vec<f64>; 2],
}

struct Crossing {
    slot: usize,
    key: FacetCell,
    title: crate::Text,
    address: ComponentAddress,
    unwrapped_width: f64,
    appearance: Option<Box<ResolvedTheme>>,
}

impl Crossings {
    pub(in crate::canvas) fn census(
        placements: &Placements,
        prefix: &ComponentAddress,
        theme: &ResolvedTheme,
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> Result<Self> {
        let mut result = Self::default();
        let Some(positions) = placements.facets.as_ref().filter(|p| {
            p.retained.mode == FacetEmpty::Keep && p.cells[0].cell.grid_levels().is_some()
        }) else {
            return Ok(result);
        };
        let count = capacity(placements)?;
        if count == positions.cells.len() {
            return Ok(result);
        }
        reserve_source(&mut result.cells, count - positions.cells.len())?;
        let levels = Levels::new(placements)?;
        let rows = Levels::ordered(levels.rows)?;
        let columns = Levels::ordered(levels.columns)?;
        let mut occupied = 0;
        for slot in 0..count {
            if slot.is_multiple_of(1024) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            let coord = (slot / columns.len(), slot % columns.len());
            if occupied < positions.cells.len() && placements.grid_coord(occupied) == Some(coord) {
                occupied += 1;
                continue;
            }
            let (row, column) = (rows[coord.0], columns[coord.1]);
            let key = FacetCell::grid(row.clone(), column.clone());
            let title = strip::crossing_label(row, column).into();
            let address = prefix.child(
                AddressRole::FacetCell,
                u32::try_from(slot).expect("checked grid capacity"),
            )?;
            let edit = positions.retained.edits.get(&key);
            let appearance = edit
                .and_then(|e| e.theme.as_ref())
                .map(|t| {
                    let mut resolved = t.resolve()?;
                    resolved.canvas_surface_override = Some(theme.surfaces.canvas_root);
                    Ok::<_, Error>(Box::new(resolved))
                })
                .transpose()?;
            let local = appearance.as_deref().unwrap_or(theme);
            PreparedTextRequirement::push_authored(
                requirements,
                address.child(AddressRole::FacetHeader, 0)?,
                PreparedTextRole::Header,
                Some(&title),
                &local.typography.composition.facet_header,
                false,
                Some(stage),
            )?;
            if let Some(edit) = edit {
                for note in &edit.notes {
                    note.census(&address, local, requirements, stage)?;
                }
            }
            result.cells.push(Crossing {
                slot,
                key,
                title,
                unwrapped_width: 0.,
                address,
                appearance,
            });
        }
        Ok(result)
    }

    pub(in crate::canvas) fn minima(
        &mut self,
        placements: &Placements,
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<()> {
        if self.cells.is_empty() {
            return Ok(());
        }
        let (rows, columns) = placements.shape();
        for (axis, count) in self.floors.iter_mut().zip([columns, rows]) {
            reserve_source(axis, count)?;
            axis.resize(count, 0.);
        }
        for cell in &mut self.cells {
            crate::operation::check()?;
            let local = TextRequestContext::new(
                cell.appearance.as_deref().unwrap_or(theme.theme),
                theme.text,
            );
            let mut size = (0., 1. / 1024.);
            cell.unwrapped_width = strip::add_minimum(&mut size, &cell.title, &local)?;
            let w = &mut self.floors[0][cell.slot % columns];
            *w = w.max(size.0);
            let h = &mut self.floors[1][cell.slot / columns];
            *h = h.max(size.1);
        }
        Ok(())
    }

    // A multi-word strip can grow taller once its physical column is fixed.
    // The occupied owner in the same column may have additional edge trims.
    pub(in crate::canvas) fn wrap_rows(
        &self,
        theme: &TextRequestContext<'_, '_>,
        columns: &[i64],
        mut reserve: impl FnMut(usize, f64) -> Result<()>,
    ) -> Result<()> {
        for cell in &self.cells {
            crate::operation::check()?;
            let width = crate::canvas::tracks::pixels(columns[cell.slot % columns.len()]);
            if width < cell.unwrapped_width {
                let local = TextRequestContext::new(
                    cell.appearance.as_deref().unwrap_or(theme.theme),
                    theme.text,
                );
                let height = strip::preferred_height(&cell.title, &local, width)?;
                reserve(cell.slot / columns.len(), height + 1. / 1024.)?;
            }
        }
        Ok(())
    }

    pub(in crate::canvas) fn measure(
        &self,
        root: CanvasScope<'_, '_>,
        grid: &CanvasGridAssignment,
        size: (f64, f64),
    ) -> std::result::Result<Vec<MeasuredCell>, PlanError> {
        let mut measured = Vec::new();
        reserve_source(&mut measured, self.cells.len())?;
        for cell in &self.cells {
            crate::operation::check()?;
            let canvas = root.canvas();
            let rect = grid
                .tracks
                .as_ref()
                .expect("facet grid")
                .cell(cell.slot / canvas.columns, cell.slot % canvas.columns);
            let local = TextRequestContext::new(
                cell.appearance.as_deref().unwrap_or(root.theme()),
                root.request().text,
            );
            let scope = FitScope::new(&cell.address, 0);
            let (strip, _) = strip::measure(&cell.title, &local, rect, &scope)?;
            let path = root.prefix_path().facet(cell.key.try_copy()?);
            let edit = canvas
                .placements
                .facets
                .as_ref()
                .expect("facet grid")
                .retained
                .edits
                .get(&cell.key);
            let annotations = if let Some(edit) = edit.filter(|e| !e.notes.is_empty()) {
                let occurrence = OccurrenceIdentity {
                    root: root.canvas_root_id().clone(),
                    ancestors: root.ancestors().clone(),
                    placement: edit.placement.clone(),
                    declaring_panel: path.clone(),
                };
                Destination {
                    source: None,
                    occurrence: &occurrence,
                    operation: root.operation(),
                    size,
                }
                .measure(&edit.notes, &cell.key, &path, rect, &local, &scope)?
            } else {
                None
            };
            measured.push(MeasuredCell {
                slot: GridSlot(cell.slot),
                path,
                rect,
                surface: local.surfaces.plot_panel,
                strips: vec![strip],
                layer: format!("facet-strip-{}", cell.slot),
                annotations,
            });
        }
        Ok(measured)
    }
}
