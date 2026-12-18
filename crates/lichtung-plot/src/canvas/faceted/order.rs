//! Resolve exact side keys before changing any occupied slot.
use std::sync::Arc;

use super::{FacetLayout, Faceted};
use crate::{
    data::source::source_arc,
    layout::{FacetCell, FacetKey, FacetOrder},
    Error, Result,
};

#[derive(Clone, Copy)]
pub(super) enum Side {
    Row,
    Column,
}

impl Side {
    fn level(self, cell: &FacetCell) -> &FacetKey {
        match cell.grid_levels() {
            Some((row, column)) => match self {
                Self::Row => row,
                Self::Column => column,
            },
            None => cell.single_level().expect("single facet"),
        }
    }
}

pub(super) fn resolve<'a>(
    layout: FacetLayout,
    side: Side,
    cells: impl Iterator<Item = &'a FacetCell> + Clone,
    keys: impl Iterator<Item = Result<FacetKey>>,
) -> Result<FacetOrder> {
    let name = match side {
        Side::Row => "row_order",
        Side::Column => "column_order",
    };
    if matches!(
        (layout, side),
        (FacetLayout::Row, Side::Column) | (FacetLayout::Column | FacetLayout::Wrap(_), Side::Row)
    ) {
        return Err(Error::Data(
            format!("{name} is not available for {layout:?}").into(),
        ));
    }
    FacetOrder::resolve(name, cells.map(|cell| side.level(cell)), keys)
}

impl Faceted {
    /// Display every row key exactly once, in the requested order (Row or Grid).
    pub fn row_order(self, keys: impl IntoIterator<Item = impl Into<FacetKey>>) -> Result<Self> {
        let order = self.resolve_order(Side::Row, keys)?;
        self.apply_orders(Some(order), None)
    }

    /// Display every column key exactly once (Column or Grid). For Wrap,
    /// order all single keys before folding them into the requested width.
    pub fn column_order(self, keys: impl IntoIterator<Item = impl Into<FacetKey>>) -> Result<Self> {
        let order = self.resolve_order(Side::Column, keys)?;
        self.apply_orders(None, Some(order))
    }

    pub(super) fn resolve_order(
        &self,
        side: Side,
        keys: impl IntoIterator<Item = impl Into<FacetKey>>,
    ) -> Result<FacetOrder> {
        let positions = self.positions();
        resolve(
            positions.layout,
            side,
            positions
                .authored
                .iter()
                .map(|&slot| positions.cells[slot].cell.as_ref()),
            keys.into_iter().map(|key| Ok(key.into())),
        )
    }

    pub(super) fn apply_orders(
        mut self,
        rows: Option<FacetOrder>,
        columns: Option<FacetOrder>,
    ) -> Result<Self> {
        if rows.is_none() && columns.is_none() {
            return Ok(self);
        }
        // Faceted range groups cover every occupied slot in physical order
        // or none. Their dense membership is invariant under this permutation.
        let layout = self.positions().layout;
        Arc::make_mut(&mut self.canvas.placements).reorder_facets(|ordinal, footprint| {
            if let Some(rows) = &rows {
                footprint.row = rows.ranks[ordinal];
            }
            if let Some(columns) = &columns {
                let rank = columns.ranks[ordinal];
                if let FacetLayout::Wrap(width) = layout {
                    footprint.row = rank / width.get();
                    footprint.column = rank % width.get();
                } else {
                    footprint.column = rank;
                }
            }
        })?;
        if let Some(rows) = rows {
            self.positions_mut().row_order = Some(source_arc(rows.keys)?);
        }
        if let Some(columns) = columns {
            self.positions_mut().column_order = Some(source_arc(columns.keys)?);
        }
        Ok(self)
    }
}
