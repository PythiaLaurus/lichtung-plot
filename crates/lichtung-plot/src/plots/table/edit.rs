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
        let row = match self.row {
            MemberAddress::RowId(id) => rows.and_then(|rows| rows.slot(id)).ok_or_else(|| {
                Error::Data(format!("missing table row ID {id} for cell edit").into())
            })?,
            MemberAddress::Slot(slot) => slot,
            _ => unreachable!("table row selector"),
        };
        let column = match &self.column {
            MemberAddress::Key(key) => {
                if matches!(table.body, Body::Rows(_)) {
                    return Err(Error::Data("keyed cell edit requires bound columns".into()));
                }
                table.column_slot(key)?
            }
            MemberAddress::Slot(slot) => *slot,
            _ => unreachable!("table column selector"),
        };
        Ok((row, column))
    }
}

impl CellSource {
    // A copied cell keeps its actual capture. Comparing rendered text or
    // scalar equality here would misclassify NaNs and same-value replacements.
    fn same_observation(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Scalar(a), Self::Scalar(b)) => a.reference() == b.reference(),
            (Self::Column(a, i), Self::Column(b, j)) => i == j && Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl TableData {
    pub(crate) fn edit_cell(
        &mut self,
        at: Position,
        row_id: Option<usize>,
        mut cell: Cell,
    ) -> Result<()> {
        self.check_position(at)?;
        let previous = match &self.body {
            Body::Rows(cells) => cells.anchors.get(&at),
            Body::Columns(columns) => Some(&columns.fields[at.1].cells[at.0]),
        };
        let replaces_value = previous.is_none_or(|old| {
            old.edit().is_some_and(CellEdit::replaces_value)
                || !old.source.same_observation(&cell.source)
        });
        let row = row_id.map_or(MemberAddress::Slot(at.0), MemberAddress::RowId);
        let column = self.field(at.1).map_or(MemberAddress::Slot(at.1), |field| {
            MemberAddress::Key(field.key().clone())
        });
        cell.edit = Some(Arc::new(CellEdit {
            row,
            column,
            replaces_value,
        }));
        self.set_cell(at, cell)
    }

    pub(crate) fn apply_edits(&mut self, previous: &Self, rows: Option<&SourceRows>) -> Result<()> {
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
                target.padding.clone_from(&cell.padding);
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
