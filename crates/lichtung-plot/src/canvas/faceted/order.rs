//! Resolve exact side keys before changing any occupied slot.
use std::{collections::HashMap, sync::Arc};

use super::{FacetLayout, Faceted};
use crate::{
    data::source::{collect_source, source_arc},
    layout::{FacetCell, FacetKey},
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

/// Ranks are transient and indexed by acquisition ordinal, never by
/// a physical slot that another side's ordering can invalidate.
pub(super) struct Order {
    keys: Arc<Vec<FacetKey>>,
    ranks: Vec<usize>,
}

impl Order {
    pub(super) fn resolve<'a>(
        layout: FacetLayout,
        side: Side,
        cells: impl Iterator<Item = &'a FacetCell> + Clone,
        keys: impl Iterator<Item = Result<FacetKey>>,
    ) -> Result<Self> {
        let name = match side {
            Side::Row => "row_order",
            Side::Column => "column_order",
        };
        if matches!(
            (layout, side),
            (FacetLayout::Row, Side::Column)
                | (FacetLayout::Column | FacetLayout::Wrap(_), Side::Row)
        ) {
            return Err(Error::Data(
                format!("{name} is not available for {layout:?}").into(),
            ));
        }
        let mut ranks = HashMap::new();
        super::super::reserve_canvas_range_map(&mut ranks, cells.size_hint().0, name)?;
        for cell in cells.clone() {
            crate::operation::check()?;
            ranks.insert(side.level(cell), None);
        }
        let keys = collect_source(keys.enumerate().map(|(rank, key)| {
            let key = key?;
            let entry = ranks
                .get_mut(&key)
                .ok_or_else(|| Error::Data(format!("unknown facet key {key:?}").into()))?;
            if entry.replace(rank).is_some() {
                return Err(Error::Data(format!("duplicate facet key {key:?}").into()));
            }
            Ok(key)
        }))
        .map_err(|e| e.with_prefix(name))?;
        let ranks = collect_source(cells.map(|cell| {
            let key = side.level(cell);
            ranks[key]
                .ok_or_else(|| Error::Data(format!("{name}: missing facet key {key:?}").into()))
        }))?;
        Ok(Self {
            keys: source_arc(keys)?,
            ranks,
        })
    }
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

    fn resolve_order(
        &self,
        side: Side,
        keys: impl IntoIterator<Item = impl Into<FacetKey>>,
    ) -> Result<Order> {
        let positions = self.positions();
        Order::resolve(
            self.layout,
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
        rows: Option<Order>,
        columns: Option<Order>,
    ) -> Result<Self> {
        if rows.is_none() && columns.is_none() {
            return Ok(self);
        }
        // Faceted range groups cover every occupied slot in physical order
        // or none. Their dense membership is invariant under this permutation.
        Arc::make_mut(&mut self.canvas.placements).reorder_facets(|ordinal, footprint| {
            if let Some(rows) = &rows {
                footprint.row = rows.ranks[ordinal];
            }
            if let Some(columns) = &columns {
                let rank = columns.ranks[ordinal];
                if let FacetLayout::Wrap(width) = self.layout {
                    footprint.row = rank / width.get();
                    footprint.column = rank % width.get();
                } else {
                    footprint.column = rank;
                }
            }
        })?;
        if let Some(rows) = rows {
            self.row_order = Some(rows.keys);
        }
        if let Some(columns) = columns {
            self.column_order = Some(columns.keys);
        }
        Ok(self)
    }
}
