//! Resolve panel edits from occupied slots without preparing a scientific plot.

use std::collections::HashSet;
use std::sync::Arc;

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

/// Retain declaration order (and repetitions) for readback. Only a batch of
/// local facet paths needs a separate lookup table for occurrence selection.
#[derive(Clone)]
pub(crate) struct PanelTarget {
    declaration: ViewTarget,
    members: Option<Arc<HashSet<FacetCell>>>,
}

impl PanelTarget {
    pub(super) fn new(
        host: &PlotDescription,
        declaration: ViewTarget,
        context: &'static str,
    ) -> Result<Self> {
        host.validate_component_target(&declaration, context)?;
        let members = match &declaration {
            ViewTarget::Members(paths) if host.has_facets() && paths.len() > 1 => {
                let mut members = HashSet::new();
                members
                    .try_reserve(paths.len())
                    .map_err(|e| Error::Render(format!("{context} target index: {e}").into()))?;
                for path in paths {
                    crate::operation::check()?;
                    let [PanelStep::Facet(cell)] = path.steps() else {
                        unreachable!("validated local facet path")
                    };
                    members.insert(cell.try_copy()?);
                }
                Some(crate::data::source::source_arc(members)?)
            }
            _ => None,
        };
        Ok(Self {
            declaration,
            members,
        })
    }

    pub(crate) fn declaration(&self) -> &ViewTarget {
        &self.declaration
    }

    pub(crate) fn matches_plot_panel(&self, cell: Option<&FacetCell>) -> bool {
        match &self.members {
            Some(members) => cell.is_some_and(|cell| members.contains(cell)),
            None => self.declaration.matches_plot_panel(cell),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum PanelEdit {
    Component(&'static str),
    Theme,
    Axis,
}

impl PlotDescription {
    pub(crate) fn validate_component_target(
        &self,
        target: &ViewTarget,
        context: &'static str,
    ) -> Result<()> {
        if self.has_facets() {
            if let ViewTarget::Members(paths) = target {
                return self.validate_panel_paths(paths, PanelEdit::Component(context));
            }
        }
        crate::elements::overlay::validate_plot_panel_target(self, target, context)
    }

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
    pub(super) fn validate_panel_paths(&self, paths: &[PanelPath], edit: PanelEdit) -> Result<()> {
        fn cell<'a>(path: &'a PanelPath, context: &str) -> Result<&'a FacetCell> {
            match path.steps() {
                [PanelStep::Facet(cell)] => Ok(cell),
                _ => Err(Error::Data(
                    format!("{context}: expected a local facet path, got {path:?}").into(),
                )),
            }
        }
        let context = match edit {
            PanelEdit::Component(context) => context,
            PanelEdit::Theme => "theme_in",
            PanelEdit::Axis => "axis_in",
        };
        let spec = self
            .facet_spec()
            .ok_or_else(|| Error::Data(format!("{context} requires a faceted plot").into()))?;
        let validate = |key: &FacetCell| {
            if matches!(edit, PanelEdit::Theme)
                && spec.get_empty() == crate::layout::FacetEmpty::Keep
                && spec.contains_panel(key)
            {
                Ok(())
            } else {
                validate_facet_cell_exists(spec, key, context)
            }
        };
        if paths.is_empty() {
            return Err(Error::Data(
                format!("{context} requires at least one panel").into(),
            ));
        }
        if let [path] = paths {
            return validate(cell(path, context)?);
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
                validate(key)?;
            }
        }
        Ok(())
    }

    pub(crate) fn validate_destination(
        &self,
        target: Option<&PanelTarget>,
        context: &'static str,
    ) -> Result<()> {
        match target {
            Some(target) => self.validate_component_target(target.declaration(), context),
            None => crate::elements::overlay::validate_annotation_target(self, None, None, context),
        }
    }

    pub(crate) fn validate_axis_target(&self, target: &ViewTarget) -> Result<()> {
        if self.has_facets() {
            if let ViewTarget::Members(paths) = target {
                return self.validate_panel_paths(paths, PanelEdit::Axis);
            }
        }
        crate::elements::overlay::validate_view_target_against_host_plot(self, target, "axis_in")
    }
}
