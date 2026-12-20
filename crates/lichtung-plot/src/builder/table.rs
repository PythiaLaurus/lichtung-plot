//! Positional table construction and consuming cell edits.

use super::Plot;
use crate::{
    coordinates::{AxisBound, AxisRef, AxisValue},
    data::{RawKey, SourceRows},
    input::PlotInput,
    kind::Table,
    layout::{PanelPath, TrackSize, TrackSizeKind},
    plots::{
        table::{Cells, ColumnAlignment, TableData},
        Cell, CellStyle, CellValue, TableColumn, TableField,
    },
    units::{IntoUnit, Unit},
    Error, Result,
};
use std::sync::Arc;

impl Plot {
    /// Construct a rectangular table in row order. Use `Cell` for mixed types.
    pub fn table<R, C>(rows: impl IntoIterator<Item = R>) -> Result<Plot<Table>>
    where
        R: IntoIterator<Item = C>,
        C: Into<Cell>,
    {
        let mut body = Cells::default();
        let mut width = None;
        let mut height = 0;
        for (row, values) in rows.into_iter().enumerate() {
            let mut count = 0;
            for (column, value) in values.into_iter().enumerate() {
                let cell = value.into();
                // Every slot of a rectangular input is a real cell, including nulls.
                if cell.get_span() != (1, 1) {
                    return Err(Error::Data(format!("table body ({row}, {column}) cannot span a dense input; use table_empty").into()));
                }
                body.set(
                    (row, column),
                    cell.placed(Some(row)),
                    (row + 1, column + 1),
                    "table body",
                )?;
                count += 1;
            }
            let expected = width.get_or_insert(count);
            if *expected != count {
                return Err(Error::Data(
                    format!("table row {row} contains {count} columns, expected {expected}").into(),
                ));
            }
            height += 1;
        }
        let data = TableData::from_rows((height, width.unwrap_or_default()), body)?;
        Ok(Self::new(PlotInput::Table(data)))
    }

    /// Bind independent columns in the supplied order, using names as headers.
    pub fn table_columns(columns: impl IntoIterator<Item = TableColumn>) -> Result<Plot<Table>> {
        Ok(Self::new(PlotInput::Table(TableData::from_columns(
            columns,
        )?)))
    }

    /// Declare an initially unoccupied body. Headers live outside this shape.
    pub fn table_empty(rows: usize, columns: usize) -> Result<Plot<Table>> {
        Ok(Self::new(PlotInput::Table(TableData::empty(
            rows, columns,
        )?)))
    }
}

impl Cell {
    /// Convert a cell into a standalone one-cell table for a component.
    /// Its old span belongs to
    /// the source grid, while the new cell fills exactly its own allocation.
    pub fn into_component_table(self) -> Result<Plot<Table>> {
        let fill = TrackSize::weight(1.)?;
        let mut table = Plot::table_empty(1, 1)?
            .set_cell(0, 0, self.span(1, 1)?.placed(Some(0)))?
            .column_track(0, fill)?
            .row_track(0, fill)?;
        table.table_mut().standalone_cell = true;
        Ok(table)
    }
}

impl ColumnAlignment {
    pub(crate) fn new(
        panel: PanelPath,
        axis: AxisRef,
        positions: Vec<AxisValue>,
        unit: Option<String>,
        references: Option<Vec<Unit>>,
    ) -> Result<Self> {
        if axis != AxisRef::X {
            return Err(Error::Data(format!("table column alignment requires the primary horizontal scientific axis X, got {axis:?}").into()));
        }
        if positions.is_empty() {
            return Err(Error::Data(
                "table alignment requires at least one position".into(),
            ));
        }
        if references.as_ref().is_some_and(|units| {
            units.len() != positions.len() || positions[0].as_numeric().is_none()
        }) {
            return Err(Error::Data(
                "table alignment needs one physical reference for every numeric position".into(),
            ));
        }
        let mut previous = None;
        for (i, position) in positions.iter().enumerate() {
            if position.value_type() != positions[0].value_type()
                || position.as_numeric().is_some_and(|n| !n.is_finite())
            {
                return Err(Error::Data(
                    format!(
                        "table column {i} requires a finite {} position",
                        positions[0].type_name()
                    )
                    .into(),
                ));
            }
            let increasing = if let Some(n) = position.as_numeric() {
                // Compare in a common reference without altering the authored magnitudes.
                let comparable = if let Some(units) = &references {
                    let first = &units[0];
                    if units[i].same_representation(first) {
                        n
                    } else {
                        units[i]
                            .converter_to(first)
                            .and_then(|c| c.convert(n))
                            .map_err(|e| e.with_prefix(&format!("table column {i} position")))?
                    }
                } else {
                    n
                };
                previous.replace(comparable).is_none_or(|v| v < comparable)
            } else {
                i == 0 || positions[i - 1].exact_temporal() < position.exact_temporal()
            };
            if !increasing {
                return Err(Error::Data(
                    format!("table positions must be strictly increasing at column {i}").into(),
                ));
            }
        }
        let mut alignment = Self {
            panel,
            axis,
            positions,
            references,
            unit: None,
        };
        if let Some(unit) = unit {
            alignment.set_unit(unit)?;
        }
        Ok(alignment)
    }

    fn set_unit(&mut self, unit: String) -> Result<()> {
        if self.positions[0].as_numeric().is_none() || unit.is_empty() {
            return Err(Error::Data(
                "a nonempty position unit requires numeric table positions".into(),
            ));
        }
        self.unit = Some(unit);
        Ok(())
    }
}

impl TableData {
    pub(crate) fn align_columns(&mut self, alignment: ColumnAlignment) -> Result<()> {
        if !self.columns.is_empty() {
            return Err(Error::Data(
                "table column tracks conflict with axis alignment".into(),
            ));
        }
        let expected = self.shape.1;
        let positions = &alignment.positions;
        if positions.len() != expected {
            return Err(Error::Data(
                format!(
                    "table has {expected} columns, got {} axis positions",
                    positions.len()
                )
                .into(),
            ));
        }
        self.alignment = Some(Arc::new(alignment));
        Ok(())
    }
}

impl Plot<Table> {
    fn table_data(&self) -> &TableData {
        let PlotInput::Table(data) = self.description.input_ref() else {
            unreachable!("exact Table marker")
        };
        data
    }

    fn table_mut(&mut self) -> &mut TableData {
        let PlotInput::Table(data) = Arc::make_mut(&mut self.description.payload_mut().input)
        else {
            unreachable!("exact Table marker")
        };
        data
    }

    /// Anchor body columns to strictly increasing positions on the primary
    /// horizontal axis of a plot in the same Canvas grid column(s), or use
    /// `PanelPath::root()` for the host of a top or bottom Plot component.
    /// Use exact date, timestamp or duration values on temporal axes. Supply
    /// a `Quantity` for every physical position, or declare a common reference
    /// with [`Self::column_position_reference`] after supplying bare numbers.
    /// Bare numbers alone use the supplier's numeric coordinates.
    pub fn align_columns(
        mut self,
        panel: impl Into<PanelPath>,
        axis: AxisRef,
        positions: impl IntoIterator<Item = impl Into<AxisBound>>,
    ) -> Result<Self> {
        let mut references = Vec::new();
        let positions =
            crate::data::source::collect_source(positions.into_iter().map(|position| {
                let AxisBound(value, unit) = position.into();
                if let Some(unit) = unit {
                    references.push(unit);
                }
                Ok(value)
            }))?;
        let references = (!references.is_empty()).then_some(references);
        let alignment = ColumnAlignment::new(panel.into(), axis, positions, None, references)?;
        self.table_mut().align_columns(alignment)?;
        Ok(self)
    }

    /// Borrow the authored panel, axis and column positions before projection.
    pub fn get_column_alignment(&self) -> Option<(&PanelPath, &AxisRef, &[AxisValue])> {
        self.table_data()
            .alignment
            .as_ref()
            .map(|a| (&a.panel, &a.axis, a.positions.as_slice()))
    }

    /// Interpret all bare numeric column positions in this physical unit.
    /// The table keeps these measurements when a supplier changes target.
    /// Existing quantities cannot be relabelled; use `align_columns` to replace them.
    pub fn column_position_reference(mut self, unit: impl IntoUnit) -> Result<Self> {
        let unit = unit.into_unit()?;
        let alignment = self.table_mut().alignment.as_mut().ok_or_else(|| {
            Error::Data("column_position_reference requires align_columns".into())
        })?;
        if alignment.positions[0].as_numeric().is_none() {
            return Err(Error::Data(
                "a physical reference requires numeric table positions".into(),
            ));
        }
        if let Some(units) = &alignment.references {
            if units.iter().any(|u| !u.same_representation(&unit)) {
                return Err(Error::Data(
                    "cannot relabel physical table positions; replace them with align_columns"
                        .into(),
                ));
            }
        } else {
            Arc::make_mut(alignment).references = Some(vec![unit; alignment.positions.len()]);
        }
        Ok(self)
    }

    /// Original physical units, one per body column in authored order.
    /// Bare positions and temporal coordinates have no physical references.
    pub fn get_column_position_references(&self) -> Option<&[Unit]> {
        self.table_data().alignment.as_ref()?.references.as_deref()
    }

    /// Declare a literal tick-unit constraint. This string never converts positions.
    pub fn column_position_unit(mut self, unit: impl Into<String>) -> Result<Self> {
        let alignment = self
            .table_mut()
            .alignment
            .as_mut()
            .ok_or_else(|| Error::Data("column_position_unit requires align_columns".into()))?;
        Arc::make_mut(alignment).set_unit(unit.into())?;
        Ok(self)
    }

    /// Literal unit supplied for the column positions.
    pub fn get_column_position_unit(&self) -> Option<&str> {
        self.table_data().alignment.as_ref()?.unit.as_deref()
    }

    /// Format the finite numeric values of one original column. Header
    /// text never selects a column. Pass `None` to restore its default.
    pub fn table_value_format(
        self,
        column: impl Into<crate::data::RawKey>,
        format: impl Into<Option<crate::NumericFormat>>,
    ) -> Result<Self> {
        self.numeric_format(
            format.into().as_ref(),
            crate::formatting::NumericTarget::table_value(column),
        )
    }

    /// Number of body rows and columns, including holes.
    pub fn table_shape(&self) -> (usize, usize) {
        self.table_data().shape
    }

    /// Read an independent snapshot at a zero-based body anchor.
    pub fn cell(&self, row: usize, column: usize) -> Result<Cell> {
        self.get_source_rows()?;
        self.table_data().cell((row, column))
    }

    /// Original identities aligned to body rows, if explicitly declared.
    pub fn get_source_rows(&self) -> Result<Option<&SourceRows>> {
        self.description.configured_source_rows()
    }

    /// Resolve a stable ID, never interpreting it as a positional index.
    pub fn row_slot(&self, row_id: usize) -> Result<usize> {
        let rows = self
            .get_source_rows()?
            .ok_or_else(|| Error::Data("table row ID requires SourceRows".into()))?;
        rows.slot(row_id)
            .ok_or_else(|| Error::Data(format!("unknown table row ID {row_id}").into()))
    }

    /// Original column identity, or a zero-based integer for hand-authored tables.
    pub fn column_key(&self, slot: usize) -> Result<RawKey> {
        self.table_field(slot)?;
        Ok(self.table_data().column_key(slot))
    }

    /// The original column binding, absent for hand-authored rows.
    pub fn table_field(&self, slot: usize) -> Result<Option<&TableField>> {
        if slot >= self.table_shape().1 {
            return Err(Error::Data(
                format!(
                    "table column {slot} outside {} columns",
                    self.table_shape().1
                )
                .into(),
            ));
        }
        Ok(self.table_data().field(slot))
    }

    /// Read an actual body anchor by explicit row ID and original column key.
    pub fn cell_by_key(&self, row_id: usize, column_key: impl Into<RawKey>) -> Result<Cell> {
        let row = self.row_slot(row_id)?;
        let column = self.table_data().column_slot(&column_key.into())?;
        self.cell(row, column)
    }

    /// Insert or replace one body anchor, without overwriting any other cell.
    pub fn set_cell(mut self, row: usize, column: usize, cell: impl Into<Cell>) -> Result<Self> {
        let row_id = self.get_source_rows()?.and_then(|rows| rows.get(row));
        self.table_mut()
            .edit_cell((row, column), row_id, cell.into())?;
        Ok(self)
    }

    /// Change only an existing anchor's scalar and value source.
    pub fn set_cell_value(
        self,
        row: usize,
        column: usize,
        value: impl Into<CellValue>,
    ) -> Result<Self> {
        let cell = self.cell(row, column)?.with_value(value);
        self.set_cell(row, column, cell)
    }

    /// Apply body edits and table, row and column styles by their captured keys
    /// or slots. A presentation-only edit retains the receiving observation.
    /// Missing IDs, keys, and anchors fail the whole operation.
    pub fn apply_cell_edits(mut self, previous: &Self) -> Result<Self> {
        previous.get_source_rows()?;
        let rows = self.get_source_rows()?.cloned();
        self.table_mut()
            .apply_edits(previous.table_data(), rows.as_ref())?;
        Ok(self)
    }

    /// Set all column headers, one per body column.
    pub fn column_headers(
        mut self,
        values: impl IntoIterator<Item = impl Into<Cell>>,
    ) -> Result<Self> {
        let data = self.table_mut();
        data.column_headers = headers(values, data.shape.1, true, &mut data.styles)?;
        Ok(self)
    }

    /// Set all row headers, one per body row.
    pub fn row_headers(
        mut self,
        values: impl IntoIterator<Item = impl Into<Cell>>,
    ) -> Result<Self> {
        let data = self.table_mut();
        data.row_headers = headers(values, data.shape.0, false, &mut data.styles)?;
        Ok(self)
    }

    /// Read a column header at its anchor.
    pub fn column_header(&self, column: usize) -> Result<Cell> {
        self.table_data()
            .column_headers
            .get((0, column), "column header")
    }

    /// Read a row header at its anchor.
    pub fn row_header(&self, row: usize) -> Result<Cell> {
        self.table_data().row_headers.get((row, 0), "row header")
    }

    /// Insert or replace a column header. It may span adjacent columns.
    pub fn set_column_header(mut self, column: usize, cell: impl Into<Cell>) -> Result<Self> {
        let data = self.table_mut();
        let cell = data.styles.stamp(cell.into().placed(None))?;
        Arc::make_mut(&mut data.column_headers).set(
            (0, column),
            cell,
            (1, data.shape.1),
            "column header",
        )?;
        Ok(self)
    }

    /// Insert or replace a row header. It may span adjacent rows.
    pub fn set_row_header(mut self, row: usize, cell: impl Into<Cell>) -> Result<Self> {
        let data = self.table_mut();
        let cell = data.styles.stamp(cell.into().placed(None))?;
        Arc::make_mut(&mut data.row_headers).set(
            (row, 0),
            cell,
            (data.shape.0, 1),
            "row header",
        )?;
        Ok(self)
    }

    /// Replace table-wide cell defaults, including headers.
    pub fn table_style(mut self, style: CellStyle) -> Result<Self> {
        self.table_mut().styles.set_table(style)?;
        Ok(self)
    }

    /// Explicit table-wide cell defaults.
    pub fn get_table_style(&self) -> Option<&CellStyle> {
        self.table_data().styles.table()
    }

    /// Style a body row and its row header. A spanning cell uses its anchor.
    pub fn row_style(mut self, row: usize, style: CellStyle) -> Result<Self> {
        if row >= self.table_shape().0 {
            return Err(Error::Data(
                format!("table row {row} outside {} rows", self.table_shape().0).into(),
            ));
        }
        let id = self.get_source_rows()?.and_then(|rows| rows.get(row));
        self.table_mut().styles.set_row(row, id, style)?;
        Ok(self)
    }

    /// Explicit row declaration.
    pub fn get_row_style(&self, row: usize) -> Option<&CellStyle> {
        self.table_data().styles.row(row)
    }

    /// Style a body column and its header by current slot. Preserve its original key.
    pub fn column_style(mut self, column: usize, style: CellStyle) -> Result<Self> {
        self.table_field(column)?;
        self.table_mut().set_column_style(column, style)?;
        Ok(self)
    }

    /// Explicit column declaration.
    pub fn get_column_style(&self, column: usize) -> Option<&CellStyle> {
        self.table_data().styles.column(column)
    }

    /// Set a body column's Grid policy, shared with column headers.
    pub fn column_track(mut self, column: usize, size: TrackSize) -> Result<Self> {
        if self.table_data().alignment.is_some() {
            return Err(Error::Data(
                "table column tracks conflict with axis alignment".into(),
            ));
        }
        check_track(column, self.table_shape().1, size, "table column")?;
        self.table_mut()
            .columns
            .declare(column, size, "table column")?;
        Ok(self)
    }

    /// Explicit sizing policy for the given column.
    pub fn get_column_track(&self, column: usize) -> Option<TrackSize> {
        self.table_data().columns.get(column)
    }

    /// Set a body row's Grid policy, shared with row headers.
    pub fn row_track(mut self, row: usize, size: TrackSize) -> Result<Self> {
        check_track(row, self.table_shape().0, size, "table row")?;
        self.table_mut().rows.declare(row, size, "table row")?;
        Ok(self)
    }

    /// Explicit sizing policy for the given row.
    pub fn get_row_track(&self, row: usize) -> Option<TrackSize> {
        self.table_data().rows.get(row)
    }
}

fn check_track(index: usize, count: usize, size: TrackSize, owner: &str) -> Result<()> {
    if index >= count {
        return Err(Error::Data(
            format!("{owner} {index} outside {count} tracks").into(),
        ));
    }
    if matches!(size.kind(), TrackSizeKind::Aspect { .. }) {
        return Err(Error::Data(
            format!("{owner} {index} cannot use an aspect track").into(),
        ));
    }
    Ok(())
}

fn headers(
    values: impl IntoIterator<Item = impl Into<Cell>>,
    expected: usize,
    columns: bool,
    styles: &mut crate::plots::table::Styles,
) -> Result<Arc<Cells>> {
    let mut cells = Cells::default();
    let mut count = 0;
    let owner = if columns {
        "column header"
    } else {
        "row header"
    };
    for (i, value) in values.into_iter().enumerate() {
        let (at, shape) = if columns {
            ((0, i), (1, expected))
        } else {
            ((i, 0), (expected, 1))
        };
        cells.set(at, styles.stamp(value.into().placed(None))?, shape, owner)?;
        count += 1;
    }
    if count != expected {
        return Err(Error::Data(
            format!("table has {count} {owner}s, expected {expected}").into(),
        ));
    }
    Ok(Arc::new(cells))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebound_columns_move_value_edits_but_keep_fresh_observations_under_labels() -> Result<()> {
        use crate::data::MemberAddress;
        let first = Plot::table_columns([
            TableColumn::new("A", [1, 2])?,
            TableColumn::new("B", [3, 4])?,
        ])?
        .source_rows(SourceRows::new([10, 20])?)
        .column_headers(["B", "A"])?;
        let start = CellStyle::new().alignment(crate::text::TextAlignment::Start);
        let label = first.cell(1, 0)?.display("pending").style(start.clone());
        let old = first.cell_by_key(10, "B")?;
        let edited = first
            .clone()
            .row_style(0, start.clone())?
            .column_style(1, start.clone())?
            .set_cell(1, 0, label)?
            .set_cell_value(0, 1, 3)?;
        let changed = edited.cell(0, 1)?;
        let edit = changed.edit().unwrap();
        assert_eq!(edit.row(), &MemberAddress::RowId(10));
        assert_eq!(edit.column(), &MemberAddress::Key("B".into()));
        assert_ne!(changed.source(), old.source());
        assert_eq!(first.cell(0, 1)?.source(), old.source());
        let next = Plot::table_columns([
            TableColumn::new("B", [40, 30])?,
            TableColumn::new("A", [20, 10])?,
        ])?
        .source_rows(SourceRows::new([20, 10])?);
        let applied = next.clone().apply_cell_edits(&edited)?;
        let moved = applied.cell(1, 0)?;
        assert_eq!(moved.value(), &3.into());
        assert_eq!(moved.source(), changed.source());
        assert_eq!(moved.row_slot(), Some(1));
        let labelled = applied.cell_by_key(20, "A")?;
        assert_eq!(applied.get_row_style(1), Some(&start));
        assert_eq!(applied.get_column_style(0), Some(&start));
        assert_eq!(labelled.get_style(), Some(&start));
        assert_eq!(labelled.value(), &20.into());
        assert_eq!(labelled.source(), next.cell(0, 1)?.source());
        assert_eq!(labelled.display_text().as_str(), "pending");
        assert!(next
            .source_rows(SourceRows::new([20, 11])?)
            .apply_cell_edits(&edited)
            .is_err());
        Ok(())
    }

    #[test]
    fn edits_preserve_anchor_and_presentation_but_replace_scalar_source() -> Result<()> {
        let original = Plot::table_empty(3, 3)?
            .set_cell(1, 0, Cell::missing().display("pending").span(1, 2)?)?
            .set_cell(0, 2, Cell::new("").span(3, 1)?)?;
        let old = original.cell(1, 0)?;
        let edited = original
            .clone()
            .set_cell_value(1, 0, 9_007_199_254_740_993_u64)?;
        let new = edited.cell(1, 0)?;
        assert_ne!(new.source(), old.source());
        assert_eq!(new.get_display(), old.get_display());
        assert_eq!(new.get_span(), (1, 2));
        assert_eq!(original.cell(1, 0)?.value(), &CellValue::Missing);
        assert_eq!(
            new.value(),
            &CellValue::Integer(9_007_199_254_740_993_u64.into())
        );
        assert!(original.clone().set_cell_value(0, 0, 0).is_err());
        assert!(original.clone().set_cell_value(1, 1, 0).is_err());
        assert!(original.set_cell(1, 0, Cell::new(0).span(1, 3)?).is_err());
        Ok(())
    }
}
