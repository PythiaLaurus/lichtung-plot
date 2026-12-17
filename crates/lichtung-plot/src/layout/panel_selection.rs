//! Reusable original-key queries, distinct from a fixed list of destinations.

use super::{FacetCell, FacetKey, PanelPath};
use crate::{Error, Result};

/// A filter for the original keys of scientific panels. Resolve it on each
/// receiver with `select_panels`; the returned paths are a fixed selection.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct PanelSelection {
    row: Option<FacetKey>,
    column: Option<FacetKey>,
    margins: bool,
}

impl Default for PanelSelection {
    fn default() -> Self {
        Self::new()
    }
}

impl PanelSelection {
    /// Include all observed panels, including totals.
    pub const fn new() -> Self {
        Self {
            row: None,
            column: None,
            margins: true,
        }
    }

    /// Restrict the row side to one original level.
    pub fn row(mut self, level: impl Into<FacetKey>) -> Self {
        self.row = Some(level.into());
        self
    }

    /// Restrict the column (or wrapped) side to one original level.
    pub fn column(mut self, level: impl Into<FacetKey>) -> Self {
        self.column = Some(level.into());
        self
    }

    /// With `false`, exclude totals and subtotals on either side.
    pub const fn margins(mut self, include: bool) -> Self {
        self.margins = include;
        self
    }

    pub(crate) fn resolve<'a>(
        &self,
        rows: bool,
        columns: bool,
        cells: impl IntoIterator<Item = &'a FacetCell>,
    ) -> Result<Vec<PanelPath>> {
        if (!rows && self.row.is_some()) || (!columns && self.column.is_some()) {
            return Err(Error::Data(
                "select_panels: requested side is absent from this facet layout".into(),
            ));
        }
        let mut paths = Vec::new();
        let mut found = [false; 2];
        for cell in cells {
            crate::operation::check()?;
            let (row, column) = if let Some((r, c)) = cell.grid_levels() {
                (Some(r), Some(c))
            } else if rows {
                (cell.single_level(), None)
            } else {
                (None, cell.single_level())
            };
            let matches = [
                self.row.as_ref().is_none_or(|r| Some(r) == row),
                self.column.as_ref().is_none_or(|c| Some(c) == column),
            ];
            found[0] |= matches[0];
            found[1] |= matches[1];
            if matches == [true, true]
                && (self.margins || ![row, column].into_iter().flatten().any(is_margin))
            {
                paths
                    .try_reserve(1)
                    .map_err(|e| Error::Data(format!("select_panels: {e}").into()))?;
                paths.push(PanelPath::root().facet(cell.try_copy()?));
            }
        }
        if paths.is_empty() {
            for (index, (side, key)) in [("row", &self.row), ("column", &self.column)]
                .into_iter()
                .enumerate()
            {
                if let Some(key) = key.as_ref().filter(|_| !found[index]) {
                    if let Some(raw) = key.get_raw() {
                        return Err(crate::elements::overlay::unknown_facet_key_error(
                            "select_panels",
                            raw,
                            side,
                        ));
                    }
                    return Err(Error::Data(
                        format!("select_panels: unknown {side} key {key:?}").into(),
                    ));
                }
            }
            return Err(Error::Data(
                format!("select_panels: no matching panel for {self:?}").into(),
            ));
        }
        Ok(paths)
    }
}

fn is_margin(key: &FacetKey) -> bool {
    key.is_total()
        || key
            .get_nested()
            .is_some_and(|levels| levels.iter().any(FacetKey::is_total))
}
