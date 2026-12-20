//! Native table declarations. Header coordinates never enter the body domain.

use std::{collections::BTreeMap, sync::Arc};

use crate::{
    canvas::TrackDeclarations,
    data::{DataSourceInfo, RawKey},
    Error, Result, Text,
};

mod column;
mod edit;
mod style;
pub(crate) use style::Styles;
pub use style::{CellSide, CellStyle};
mod value;
pub use column::{TableColumn, TableField};
pub use edit::CellEdit;
pub use value::{CellValue, TimeOfDay};

#[derive(Debug, Clone)]
enum CellSource {
    Scalar(DataSourceInfo),
    Rows(DataSourceInfo, usize),
    Column(Arc<TableField>, usize),
}

/// An independent snapshot of a table cell. The scalar's source travels
/// with it; a change to its presentation does not create a new observation.
#[derive(Debug, Clone)]
pub struct Cell {
    value: CellValue,
    source: CellSource,
    row_slot: Option<usize>,
    edit: Option<Arc<CellEdit>>,
    display: Option<Text>,
    pub(crate) span: [usize; 2],
    style: Option<Arc<CellStyle>>,
    pub(crate) style_order: u64,
    pub(crate) default_header: bool,
}

impl<T: Into<CellValue>> From<T> for Cell {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl Cell {
    /// Capture a direct scalar.
    pub fn new(value: impl Into<CellValue>) -> Self {
        Self::from_source(
            value.into(),
            CellSource::Scalar(DataSourceInfo::direct(vec![])),
        )
    }

    pub(crate) fn bound(value: CellValue, source: DataSourceInfo, slot: Option<usize>) -> Self {
        let source = match slot {
            Some(i) => CellSource::Rows(source, i),
            None => CellSource::Scalar(source),
        };
        Self::from_source(value, source)
    }

    fn from_source(value: CellValue, source: CellSource) -> Self {
        Self {
            value,
            source,
            row_slot: None,
            edit: None,
            display: None,
            span: [1, 1],
            style: None,
            style_order: 0,
            default_header: false,
        }
    }

    pub(crate) fn placed(mut self, row: Option<usize>) -> Self {
        self.row_slot = row;
        self.edit = None;
        self.style_order = 0;
        self.default_header = false;
        self
    }

    /// Explicit edit on this anchor, absent for an unedited declaration.
    pub fn edit(&self) -> Option<&CellEdit> {
        self.edit.as_deref()
    }

    /// A real missing observation, blank unless given display text.
    pub fn missing() -> Self {
        Self::new(CellValue::Missing)
    }

    /// The original scalar, independent of its presentation.
    pub fn value(&self) -> &CellValue {
        &self.value
    }

    /// The value's source, independent of the destination cell address.
    pub fn source(&self) -> &DataSourceInfo {
        match &self.source {
            CellSource::Scalar(source) | CellSource::Rows(source, _) => source,
            CellSource::Column(field, _) => field.source(),
        }
    }

    /// Aligned body row at the destination, independently of source or ID.
    pub const fn row_slot(&self) -> Option<usize> {
        self.row_slot
    }

    /// Row-major slot in the captured selection. Direct scalars have no slot.
    pub fn source_slot(&self) -> Option<usize> {
        match &self.source {
            CellSource::Scalar(_) => None,
            CellSource::Rows(_, slot) => Some(*slot),
            CellSource::Column(field, row) => Some(field.source_slot(*row)),
        }
    }

    /// Field that supplied the current value, even if moved to another table.
    pub fn source_field(&self) -> Option<&TableField> {
        match &self.source {
            CellSource::Scalar(_) | CellSource::Rows(..) => None,
            CellSource::Column(field, _) => Some(field),
        }
    }

    /// A null is a real cell. Empty text and present NaNs are valid.
    pub fn is_valid(&self) -> bool {
        !matches!(self.value, CellValue::Missing)
    }

    fn validate_for_table(&self, row: usize, column: usize) -> Result<()> {
        if let CellValue::Category(key) = &self.value {
            column::validate_key(key)
                .map_err(|e| Error::Data(format!("table cell ({row}, {column}): {e}").into()))?;
        }
        if let Some(style) = self.get_style() {
            style.validate()?;
        }
        Ok(())
    }

    /// Supply a new scalar while retaining the presentation and footprint.
    #[must_use]
    pub fn with_value(self, value: impl Into<CellValue>) -> Self {
        Self {
            value: value.into(),
            source: CellSource::Scalar(DataSourceInfo::direct(vec![])),
            edit: None,
            ..self
        }
    }

    /// Override displayed text without changing the underlying value.
    #[must_use]
    pub fn display(mut self, text: impl Into<Text>) -> Self {
        self.display = Some(text.into());
        self
    }

    /// Remove an explicit display override while retaining the value, value
    /// source, span, style and edit identity.
    #[must_use]
    pub fn clear_display(mut self) -> Self {
        self.display = None;
        self
    }

    /// Explicit display override, if any.
    pub fn get_display(&self) -> Option<&Text> {
        self.display.as_ref()
    }

    /// Display text in isolation, before any column-level formatting.
    pub fn display_text(&self) -> Text {
        self.display
            .clone()
            .unwrap_or_else(|| Text::new(self.value.default_text()))
    }

    /// Set the positive row and column spans starting at this anchor.
    pub fn span(mut self, rows: usize, columns: usize) -> Result<Self> {
        if rows == 0 || columns == 0 {
            return Err(Error::Data("table cell spans must be positive".into()));
        }
        self.span = [rows, columns];
        Ok(self)
    }

    /// Row and column extent, including the anchor.
    pub const fn get_span(&self) -> (usize, usize) {
        (self.span[0], self.span[1])
    }
}

type Position = (usize, usize);

/// Storage scales with the anchors, never with the area covered by spans.
/// The span index contains geometry only; there is one owner of each value.
#[derive(Debug, Clone, Default)]
pub(crate) struct Cells {
    pub(crate) anchors: BTreeMap<Position, Cell>,
    spans: BTreeMap<Position, [usize; 2]>,
}

impl Cells {
    fn covering(&self, (row, column): Position) -> Option<Position> {
        self.spans
            .range(..=(row, column))
            .find_map(|(&(r, c), &[h, w])| {
                (row < r + h && c <= column && column < c + w).then_some((r, c))
            })
    }

    pub(crate) fn get(&self, at: Position, owner: &str) -> Result<Cell> {
        if let Some(value) = self.anchors.get(&at) {
            return Ok(value.clone());
        }
        if let Some(anchor) = self.covering(at) {
            return Err(Error::Data(
                format!("{owner} {at:?} is covered by anchor {anchor:?}").into(),
            ));
        }
        Err(Error::Data(format!("{owner} {at:?} has no cell").into()))
    }

    pub(crate) fn set(
        &mut self,
        at: Position,
        cell: Cell,
        shape: Position,
        owner: &str,
    ) -> Result<()> {
        let (row, column) = at;
        let [height, width] = cell.span;
        if height > shape.0.saturating_sub(row) || width > shape.1.saturating_sub(column) {
            return Err(Error::Data(
                format!("{owner} {at:?} span {height}x{width} exceeds shape {shape:?}").into(),
            ));
        }
        cell.validate_for_table(row, column)?;
        let end = (row + height, column + width);
        let collision = if cell.span == [1, 1] {
            self.covering(at).filter(|&other| other != at)
        } else {
            // A crossing span may start outside the proposed rectangle.
            self.spans
                .iter()
                .find_map(|(&other @ (r, c), &[h, w])| {
                    (at != other && row < r + h && r < end.0 && column < c + w && c < end.1)
                        .then_some(other)
                })
                .or_else(|| {
                    self.anchors.range(at..(end.0, 0)).find_map(|(&other, _)| {
                        (other != at && (column..end.1).contains(&other.1)).then_some(other)
                    })
                })
        };
        if let Some(other) = collision {
            return Err(Error::Data(
                format!("{owner} {at:?} overlaps anchor {other:?}").into(),
            ));
        }
        if cell.span == [1, 1] {
            self.spans.remove(&at);
        } else {
            self.spans.insert(at, cell.span);
        }
        self.anchors.insert(at, cell);
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ColumnAlignment {
    pub(crate) panel: crate::layout::PanelPath,
    pub(crate) axis: crate::coordinates::AxisRef,
    pub(crate) positions: Vec<crate::coordinates::AxisValue>,
    pub(crate) unit: Option<String>,
    pub(crate) references: Option<Vec<crate::units::Unit>>,
}

#[derive(Debug, Clone)]
pub(crate) struct TableData {
    /// A detached cell has no enclosing table paper or outer margin.
    pub(crate) standalone_cell: bool,
    pub(crate) alignment: Option<Arc<ColumnAlignment>>,
    pub(crate) shape: Position,
    body: Body,
    pub(crate) row_input: Option<DataSourceInfo>,
    pub(crate) styles: style::Styles,
    pub(crate) row_headers: Arc<Cells>,
    pub(crate) column_headers: Arc<Cells>,
    pub(crate) rows: TrackDeclarations,
    pub(crate) columns: TrackDeclarations,
    pub(crate) formats: std::collections::HashMap<crate::data::RawKey, Arc<crate::NumericFormat>>,
}

impl TableData {
    pub(crate) fn empty(rows: usize, columns: usize) -> Result<Self> {
        if rows == 0 || columns == 0 {
            return Err(Error::Data(
                "table requires positive row and column counts".into(),
            ));
        }
        Ok(Self {
            standalone_cell: false,
            alignment: None,
            shape: (rows, columns),
            body: Body::Rows(Arc::default()),
            row_input: None,
            styles: style::Styles::default(),
            row_headers: Arc::default(),
            column_headers: Arc::default(),
            rows: TrackDeclarations::default(),
            columns: TrackDeclarations::default(),
            formats: std::collections::HashMap::new(),
        })
    }
}

#[derive(Debug, Clone)]
enum Body {
    Rows(Arc<Cells>),
    Columns(Arc<column::Columns>),
}

impl TableData {
    pub(crate) fn from_rows(shape: Position, cells: Cells) -> Result<Self> {
        let mut table = Self::empty(shape.0, shape.1)?;
        table.body = Body::Rows(Arc::new(cells));
        table.row_input = Some(DataSourceInfo::direct(vec![shape.0, shape.1]));
        Ok(table)
    }

    pub(crate) fn field(&self, slot: usize) -> Option<&TableField> {
        match &self.body {
            Body::Rows(_) => None,
            Body::Columns(columns) => Some(&columns.fields.get(slot)?.field),
        }
    }

    /// Borrow the same column storage used for cell readback. Recipe capture
    /// compares overlapping selectors without copying the rectangle.
    pub(crate) fn column_cells(&self, slot: usize) -> Option<&Arc<Vec<Cell>>> {
        match &self.body {
            Body::Rows(_) => None,
            Body::Columns(columns) => Some(&columns.fields.get(slot)?.cells),
        }
    }

    pub(crate) fn column_key(&self, slot: usize) -> RawKey {
        self.field(slot)
            .map_or_else(|| slot.into(), |field| field.key().clone())
    }

    pub(crate) fn column_slot(&self, key: &RawKey) -> Result<usize> {
        let slot = match (&self.body, key) {
            (Body::Columns(columns), _) => columns.slots.get(key).copied(),
            (Body::Rows(_), RawKey::Integer(index)) => {
                index.to_usize().filter(|&i| i < self.shape.1)
            }
            (Body::Rows(_), _) => None,
        };
        slot.ok_or_else(|| {
            Error::Data(
                format!(
                    "unknown table column key {}",
                    crate::labels::format_raw_key_identity(key)
                )
                .into(),
            )
        })
    }

    pub(crate) fn cell(&self, (row, column): Position) -> Result<Cell> {
        self.check_position((row, column))?;
        match &self.body {
            Body::Rows(cells) => cells.get((row, column), "table body"),
            Body::Columns(columns) => Ok(columns.fields[column].cells[row].clone()),
        }
    }

    fn check_position(&self, at: Position) -> Result<()> {
        if at.0 >= self.shape.0 || at.1 >= self.shape.1 {
            return Err(Error::Data(
                format!("table body {at:?} outside shape {:?}", self.shape).into(),
            ));
        }
        Ok(())
    }

    fn set_cell(&mut self, at: Position, mut cell: Cell) -> Result<()> {
        self.check_position(at)?;
        cell.row_slot = Some(at.0);
        match &mut self.body {
            Body::Rows(cells) => Arc::make_mut(cells).set(at, cell, self.shape, "table body"),
            Body::Columns(columns) => {
                if cell.span != [1, 1] {
                    return Err(Error::Data(
                        format!("table body {at:?} cannot span dense columns").into(),
                    ));
                }
                cell.validate_for_table(at.0, at.1)?;
                let column = &mut Arc::make_mut(columns).fields[at.1];
                Arc::make_mut(&mut column.cells)[at.0] = cell;
                Ok(())
            }
        }
    }

    /// Iterate the actual cells without materializing a row-major copy.
    pub(crate) fn body_cells(&self) -> impl Iterator<Item = (Position, &Cell)> {
        let (rows, fields) = match &self.body {
            Body::Rows(cells) => (Some(cells), &[][..]),
            Body::Columns(columns) => (None, columns.fields.as_slice()),
        };
        let sparse = rows
            .into_iter()
            .flat_map(|cells| cells.anchors.iter().map(|(&at, cell)| (at, cell)));
        let dense = fields.iter().enumerate().flat_map(|(column, field)| {
            field
                .cells
                .iter()
                .enumerate()
                .map(move |(row, cell)| ((row, column), cell))
        });
        sparse.chain(dense)
    }

    pub(crate) fn anchor_count(&self) -> Result<usize> {
        let body = match &self.body {
            Body::Rows(cells) => Some(cells.anchors.len()),
            Body::Columns(_) => self.shape.0.checked_mul(self.shape.1),
        };
        body.and_then(|n| n.checked_add(self.column_headers.anchors.len()))
            .and_then(|n| n.checked_add(self.row_headers.anchors.len()))
            .ok_or_else(|| Error::Render("table anchor count overflow".into()))
    }
}
