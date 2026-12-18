//! A cell edit remembers its destination, independently of its value source.
//! No shadow copy of a value or of its presentation is kept here.

use super::{Body, Cell, CellSource, Position, TableData};
use crate::{
    data::{MemberAddress, SourceRows},
    Error, Result,
};
use std::sync::Arc;

/// The selectors captured when an actual body cell was edited.
#[derive(Debug, Clone)]
pub struct CellEdit {
    row: MemberAddress,
    column: MemberAddress,
    replaces_value: bool,
}

impl CellEdit {
    /// Explicit `RowId` if known at edit time, otherwise a positional `Slot`.
    pub fn row(&self) -> &MemberAddress {
        &self.row
    }

    /// Original column `Key` for bound columns, positional `Slot` for hand-authored rows.
    pub fn column(&self) -> &MemberAddress {
        &self.column
    }

    /// Whether reapplying the edit requires the cell's own value source.
    pub const fn replaces_value(&self) -> bool {
        self.replaces_value
    }

    fn resolve(&self, table: &TableData, rows: Option<&SourceRows>) -> Result<Position> {
        let row = table.resolve_row(&self.row, rows)?;
        let column = table.resolve_column(&self.column)?;
        Ok((row, column))
    }
}

impl CellSource {
    // A copied cell keeps its actual capture. Comparing rendered text or
    // scalar equality here would misclassify NaNs and same-value replacements.
    fn same_observation(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Rows(a, i), Self::Rows(b, j)) => i == j && a.reference() == b.reference(),
            (Self::Scalar(a), Self::Scalar(b)) => a.reference() == b.reference(),
            (Self::Column(a, i), Self::Column(b, j)) => i == j && Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl TableData {
    pub(crate) fn column_address(&self, slot: usize) -> MemberAddress {
        self.field(slot).map_or(MemberAddress::Slot(slot), |field| {
            MemberAddress::Key(field.key().clone())
        })
    }

    pub(crate) fn resolve_row(
        &self,
        address: &MemberAddress,
        rows: Option<&SourceRows>,
    ) -> Result<usize> {
        match *address {
            MemberAddress::RowId(id) => rows
                .and_then(|rows| rows.slot(id))
                .ok_or_else(|| Error::Data(format!("missing table row ID {id} for edit").into())),
            MemberAddress::Slot(slot) if slot < self.shape.0 => Ok(slot),
            MemberAddress::Slot(slot) => Err(Error::Data(
                format!("table row {slot} outside {} rows", self.shape.0).into(),
            )),
            _ => unreachable!("table row selector"),
        }
    }

    pub(crate) fn resolve_column(&self, address: &MemberAddress) -> Result<usize> {
        match address {
            MemberAddress::Key(key) => {
                if matches!(self.body, Body::Rows(_)) {
                    return Err(Error::Data(
                        "keyed table edit requires bound columns".into(),
                    ));
                }
                self.column_slot(key)
            }
            MemberAddress::Slot(slot) if *slot < self.shape.1 => Ok(*slot),
            MemberAddress::Slot(slot) => Err(Error::Data(
                format!("table column {slot} outside {} columns", self.shape.1).into(),
            )),
            _ => unreachable!("table column selector"),
        }
    }

    pub(crate) fn edit_cell(
        &mut self,
        at: Position,
        row_id: Option<usize>,
        cell: Cell,
    ) -> Result<()> {
        let row = row_id.map_or(MemberAddress::Slot(at.0), MemberAddress::RowId);
        self.check_position(at)?;
        self.edit_at(at, row, self.column_address(at.1), cell, None)
    }

    pub(crate) fn edit_at(
        &mut self,
        at: Position,
        row: MemberAddress,
        column: MemberAddress,
        mut cell: Cell,
        order: Option<u64>,
    ) -> Result<()> {
        let previous = match &self.body {
            Body::Rows(cells) => cells.anchors.get(&at),
            Body::Columns(columns) => Some(&columns.fields[at.1].cells[at.0]),
        };
        let replaces_value = previous.is_none_or(|old| {
            old.edit().is_some_and(CellEdit::replaces_value)
                || !old.source.same_observation(&cell.source)
        });
        if let Some(old) = previous.filter(|old| order.is_none() && old.same_edges(&cell)) {
            cell.style_order = old.style_order;
        } else {
            cell = self.styles.stamp_at(cell, order)?;
        }
        cell.edit = Some(Arc::new(CellEdit {
            row,
            column,
            replaces_value,
        }));
        self.set_cell(at, cell)
    }

    pub(crate) fn apply_edits(&mut self, previous: &Self, rows: Option<&SourceRows>) -> Result<()> {
        self.apply_styles(&previous.styles, rows)?;
        let mut targets = std::collections::BTreeSet::new();
        for (_, cell) in previous.body_cells() {
            crate::operation::check()?;
            let Some(edit) = cell.edit() else { continue };
            let at = edit.resolve(self, rows)?;
            if !targets.insert(at) {
                return Err(Error::Data(
                    format!("multiple cell edits resolve to {at:?}").into(),
                ));
            }
            // Require a real anchor even for a complete replacement. The
            // receiving table owns the data for a presentation-only edit.
            let mut target = self.cell(at)?;
            if edit.replaces_value {
                target = cell.clone();
            } else {
                target.display.clone_from(&cell.display);
                target.style.clone_from(&cell.style);
                target.style_order = cell.style_order;
                target.span = cell.span;
                if !target.edit().is_some_and(CellEdit::replaces_value) {
                    target.edit.clone_from(&cell.edit);
                }
            }
            self.set_cell(at, target)?;
        }
        Ok(())
    }
}
