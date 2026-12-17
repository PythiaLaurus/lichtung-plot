//! Resolve panel edits from occupied slots without preparing a scientific plot.

use std::collections::HashSet;

use super::{Plot, PlotDescription};
use crate::{
    data::source::sort_source_by,
    elements::{overlay::validate_facet_cell_exists, ViewTarget},
    layout::{FacetCell, PanelPath, PanelSelection, PanelStep},
    Error, Result,
};

impl<K: crate::kind::Marker> Plot<K> {
    /// Resolve a reusable query to fixed local paths in physical display order.
    pub fn select_panels(&self, selection: &PanelSelection) -> Result<ViewTarget> {
        self.description
            .select_panels(selection)
            .map(ViewTarget::Members)
    }
}

impl PlotDescription {
    pub(super) fn select_panels(&self, selection: &PanelSelection) -> Result<Vec<PanelPath>> {
        let spec = self
            .facet_spec()
            .ok_or_else(|| Error::Data("select_panels requires a faceted plot".into()))?;
        let row = spec.row_values();
        let column = spec.column_values().or_else(|| spec.wrap_values());
        let [rows, columns] = spec.display_ranks();
        let mut seen = HashSet::new();
        let mut cells = Vec::new();
        for slot in 0..self.row_count() {
            crate::operation::check()?;
            let rank = |values: Option<&crate::CategoryValues>,
                        order: Option<&[usize]>|
             -> Result<_> {
                let Some(values) = values else { return Ok(0) };
                let code = values.level_index(slot).ok_or_else(|| {
                    Error::Data(format!("select_panels: missing facet key at slot {slot}").into())
                })?;
                Ok(order.map_or(code, |ranks| ranks[code]))
            };
            let pos = (rank(row, rows)?, rank(column, columns)?);
            seen.try_reserve(1)
                .map_err(|e| Error::Data(format!("select_panels: {e}").into()))?;
            if seen.insert(pos) {
                cells
                    .try_reserve(1)
                    .map_err(|e| Error::Data(format!("select_panels: {e}").into()))?;
                cells.push((
                    pos,
                    spec.original_cell_at(slot).ok_or_else(|| {
                        Error::Data(
                            format!("select_panels: missing original facet key at slot {slot}")
                                .into(),
                        )
                    })?,
                ));
            }
        }
        sort_source_by(&mut cells, |a, b| a.0.cmp(&b.0))?;
        selection.resolve(
            row.is_some(),
            column.is_some(),
            cells.iter().map(|(_, cell)| cell),
        )
    }

    /// A whole path batch is checked together. In particular, two individually
    /// known keys need not form an occupied intersection.
    pub(super) fn validate_panel_paths(&self, paths: &[PanelPath], context: &str) -> Result<()> {
        fn cell<'a>(path: &'a PanelPath, context: &str) -> Result<&'a FacetCell> {
            match path.steps() {
                [PanelStep::Facet(cell)] => Ok(cell),
                _ => Err(Error::Data(
                    format!("{context}: expected a local facet path, got {path:?}").into(),
                )),
            }
        }
        let spec = self
            .facet_spec()
            .ok_or_else(|| Error::Data(format!("{context} requires a faceted plot").into()))?;
        if paths.is_empty() {
            return Err(Error::Data(
                format!("{context} requires at least one panel").into(),
            ));
        }
        if let [path] = paths {
            return validate_facet_cell_exists(spec, cell(path, context)?, context);
        }
        let mut pending = HashSet::<&FacetCell>::new();
        pending
            .try_reserve(paths.len())
            .map_err(|e| Error::Data(format!("{context}: {e}").into()))?;
        for path in paths {
            pending.insert(cell(path, context)?);
        }
        for slot in 0..self.row_count() {
            crate::operation::check()?;
            if let Some(key) = spec.original_cell_at(slot) {
                pending.remove(&key);
                if pending.is_empty() {
                    return Ok(());
                }
            }
        }
        for path in paths {
            let key = cell(path, context)?;
            if pending.contains(key) {
                validate_facet_cell_exists(spec, key, context)?;
            }
        }
        Ok(())
    }

    pub(crate) fn validate_axis_target(&self, target: &ViewTarget) -> Result<()> {
        if self.has_facets() {
            if let ViewTarget::Members(paths) = target {
                return self.validate_panel_paths(paths, "axis_in");
            }
        }
        crate::elements::overlay::validate_view_target_against_host_plot(self, target, "axis_in")
    }
}
