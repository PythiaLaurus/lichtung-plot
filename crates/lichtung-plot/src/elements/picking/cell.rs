//! Cell ownership is independent of scientific declarations and guide ticks.

use crate::{data::RawKey, plots::Cell};

/// Which part of a table supplied the painted cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CellRole {
    /// Body cell, including an explicitly present missing value.
    Body,
    /// Header of one or more rows.
    RowHeader,
    /// Header of one or more columns.
    ColumnHeader,
}

/// An actual cell from the preparation that produced this [`super::Hit`].
/// The owning occurrence is identified by [`super::Hit::panel`] and
/// [`super::Hit::placement_index`]. Slots and keys describe the destination,
/// even if the value was copied from a different field or replaced.
#[derive(Debug, Clone)]
pub struct CellHit {
    pub(crate) role: CellRole,
    pub(crate) row_slot: Option<usize>,
    pub(crate) column_slot: Option<usize>,
    pub(crate) row_id: Option<usize>,
    pub(crate) column_key: Option<RawKey>,
    pub(crate) cell: Cell,
}

impl CellHit {
    /// Body or header role of the anchor.
    #[must_use]
    pub const fn role(&self) -> CellRole {
        self.role
    }

    /// Zero-based body row of the anchor, absent for column headers.
    #[must_use]
    pub const fn row_slot(&self) -> Option<usize> {
        self.row_slot
    }

    /// Zero-based body column of the anchor, absent for row headers.
    #[must_use]
    pub const fn column_slot(&self) -> Option<usize> {
        self.column_slot
    }

    /// Explicitly bound row identity, never inferred from a heading or slot.
    #[must_use]
    pub const fn row_id(&self) -> Option<usize> {
        self.row_id
    }

    /// Original column key, or the positional key for hand-authored rows.
    #[must_use]
    pub const fn column_key(&self) -> Option<&RawKey> {
        self.column_key.as_ref()
    }

    /// Original cell snapshot with its exact value, source and span.
    #[must_use]
    pub const fn cell(&self) -> &Cell {
        &self.cell
    }
}
