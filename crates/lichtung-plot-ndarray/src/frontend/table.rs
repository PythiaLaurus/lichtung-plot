//! Ordered exact table columns and native table configuration forwarding.
use super::{context, Context, PlotAdapter};
use crate::capture::Capture;
use crate::error::{binding, BindingResult};
use crate::{
    binding::{ArrayElement, ArraySource, ColumnsInput},
    coordinates::{AxisBound, AxisRef, AxisValue},
    data::{DataSourceInfo, RawKey, SourceRows},
    kind,
    layout::{PanelPath, TrackSize},
    plots::{Cell, CellValue, TableColumn, TableField},
    AdapterError, NumericFormat, Plot,
};
use ndarray::ArrayView1;

fn column_with_dtype(
    index: usize,
    key: Option<RawKey>,
    values: Vec<CellValue>,
    dtype: &str,
) -> BindingResult<TableColumn> {
    let column = match key {
        Some(key) => TableColumn::new(key, values)?,
        None => TableColumn::unnamed(index, values)?,
    };
    Ok(column.with_dtype(dtype))
}

pub(crate) fn column_from_source(
    source: &dyn ArraySource,
    index: usize,
    key: Option<RawKey>,
    role: &'static str,
) -> BindingResult<TableColumn> {
    let values = source.table_column(index, role)?;
    let dtype = source.table_dtype(index, role)?;
    column_with_dtype(index, key, values, dtype)
}

pub(crate) fn column_from_view<T: ArrayElement>(
    view: ArrayView1<'_, T>,
    validity: Option<ArrayView1<'_, bool>>,
) -> BindingResult<TableColumn> {
    let values = crate::snapshot::table_values(view, validity, "table values")?;
    column_with_dtype(0, None, values, T::table_dtype())
}

impl<'source> PlotAdapter<'source, kind::Table> {
    /// Bind every logical column of a direct matrix, validity pair or projection.
    ///
    /// Plain matrices keep zero-based original column indices and create no
    /// headers. A projection with exact identities retains those keys and names.
    pub fn new(source: impl ArraySource) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let shape = source.shape();
        let indices = source.table_columns()?;
        let identities = crate::input::sealed::Sealed::column_identities(&source);
        let keys = identities
            .map(|identities| {
                indices
                    .iter()
                    .map(|&index| {
                        identities
                            .iter()
                            .find(|(column, _)| *column == index)
                            .map(|(_, identity)| RawKey::from(*identity))
                            .ok_or_else(|| {
                                binding(
                                    "table source",
                                    format!("no raw identity supplied for logical column {index}"),
                                )
                            })
                    })
                    .collect::<BindingResult<Vec<_>>>()
            })
            .transpose()?;
        let origin = DataSourceInfo::direct_fields(vec![shape.0, indices.len()], keys.clone());
        let mut columns = crate::snapshot::allocate(indices.len(), "table columns")?;
        for (ordinal, &index) in indices.iter().enumerate() {
            let column = column_from_source(
                &source,
                index,
                keys.as_ref().and_then(|keys| keys.get(ordinal)).cloned(),
                "table source",
            )?
            .with_source_field(origin.clone(), ordinal)?;
            columns.push(column);
        }
        let plot = Plot::table_columns(columns)?;
        Ok(Self::bound(plot, None, Some(shape.0), None))
    }

    /// Select ordered logical columns from an array source and retain lookup.
    ///
    /// Selection preserves the original logical indices, column order, negative
    /// or noncontiguous strides and exact validity. Unnamed sources create no
    /// synthetic headers.
    pub fn from_data(
        source: impl ArraySource + 'source,
        columns: impl ColumnsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::table_input(context(source)?, columns)
    }

    fn table_input(source: Context<'source>, columns: impl ColumnsInput) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let (rows, indices, selector) = columns.table_selection(source.as_deref())?;
        let origin = capture.table_origin(selector, indices.clone())?;
        let array_source = source
            .as_deref()
            .ok_or_else(|| binding("table source", "missing array source"))?;
        let keys = origin.selected_keys().map(<[RawKey]>::to_vec);
        let mut table_columns = crate::snapshot::allocate(indices.len(), "table columns")?;
        for (ordinal, &index) in indices.iter().enumerate() {
            let column = column_from_source(
                array_source,
                index,
                keys.as_ref().and_then(|keys| keys.get(ordinal)).cloned(),
                "table source",
            )?
            .with_source_field(origin.clone(), ordinal)?;
            table_columns.push(column);
        }
        let plot = Plot::table_columns(table_columns)?;
        let reference = capture.reference();
        Ok(Self::bound(plot, source, Some(rows), reference))
    }

    /// Anchor body columns to one primary horizontal scientific axis in the
    /// enclosing Canvas grid, preserving lookup and source metadata.
    pub fn align_columns(
        mut self,
        panel: impl Into<PanelPath>,
        axis: AxisRef,
        positions: impl IntoIterator<Item = impl Into<AxisBound>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.align_columns(panel, axis, positions)?;
        Ok(self)
    }

    /// Authored panel, axis and column positions before projection.
    pub fn get_column_alignment(&self) -> Option<(&PanelPath, &AxisRef, &[AxisValue])> {
        self.plot.get_column_alignment()
    }

    /// Give bare numeric table positions a physical reference independent of the X target.
    pub fn column_position_reference(
        mut self,
        unit: impl lichtung_plot::units::IntoUnit,
    ) -> crate::Result<Self> {
        self.plot = self.plot.column_position_reference(unit)?;
        Ok(self)
    }

    /// Original physical units in body column order.
    pub fn get_column_position_references(&self) -> Option<&[lichtung_plot::units::Unit]> {
        self.plot.get_column_position_references()
    }

    /// Declare the literal unit of numeric column alignment positions.
    pub fn column_position_unit(mut self, unit: impl Into<String>) -> crate::Result<Self> {
        self.plot = self.plot.column_position_unit(unit)?;
        Ok(self)
    }

    /// Literal unit supplied for the column positions.
    pub fn get_column_position_unit(&self) -> Option<&str> {
        self.plot.get_column_position_unit()
    }

    /// Format the finite numeric values of one original column.
    pub fn table_value_format(
        mut self,
        column: impl Into<RawKey>,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.table_value_format(column, format)?;
        Ok(self)
    }

    /// Number of body rows and columns, including holes.
    pub fn table_shape(&self) -> (usize, usize) {
        self.plot.table_shape()
    }

    /// Read an independent snapshot at a zero-based body anchor.
    pub fn cell(&self, row: usize, column: usize) -> crate::Result<Cell> {
        self.plot.cell(row, column)
    }

    /// Original identities aligned to body rows, if explicitly declared.
    pub fn get_source_rows(&self) -> crate::Result<Option<&SourceRows>> {
        self.plot.get_source_rows()
    }

    /// Resolve a stable row ID, never treating it as a positional index.
    pub fn row_slot(&self, row_id: usize) -> crate::Result<usize> {
        self.plot.row_slot(row_id)
    }

    /// Original column identity or a zero-based integer for hand-authored tables.
    pub fn column_key(&self, slot: usize) -> crate::Result<RawKey> {
        self.plot.column_key(slot)
    }

    /// Read the original column declaration at a body slot.
    pub fn table_field(&self, slot: usize) -> crate::Result<Option<&TableField>> {
        self.plot.table_field(slot)
    }

    /// Read an actual body anchor by explicit row ID and original column key.
    pub fn cell_by_key(&self, row_id: usize, column_key: impl Into<RawKey>) -> crate::Result<Cell> {
        self.plot.cell_by_key(row_id, column_key)
    }

    /// Insert or replace one body anchor without overwriting any other cell.
    pub fn set_cell(
        mut self,
        row: usize,
        column: usize,
        cell: impl Into<Cell>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.set_cell(row, column, cell)?;
        Ok(self)
    }

    /// Change only an existing anchor's scalar and value source.
    pub fn set_cell_value(
        mut self,
        row: usize,
        column: usize,
        value: impl Into<CellValue>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.set_cell_value(row, column, value)?;
        Ok(self)
    }

    /// Apply explicit body edits by captured original row and column selectors.
    pub fn apply_cell_edits(mut self, previous: &Self) -> crate::Result<Self> {
        self.plot = self.plot.apply_cell_edits(&previous.plot)?;
        Ok(self)
    }

    /// Set all column headers, one per body column.
    pub fn column_headers(
        mut self,
        values: impl IntoIterator<Item = impl Into<Cell>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.column_headers(values)?;
        Ok(self)
    }

    /// Set all row headers, one per body row.
    pub fn row_headers(
        mut self,
        values: impl IntoIterator<Item = impl Into<Cell>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.row_headers(values)?;
        Ok(self)
    }

    /// Read a column header at its anchor.
    pub fn column_header(&self, column: usize) -> crate::Result<Cell> {
        self.plot.column_header(column)
    }

    /// Read a row header at its anchor.
    pub fn row_header(&self, row: usize) -> crate::Result<Cell> {
        self.plot.row_header(row)
    }

    /// Insert or replace a column header.
    pub fn set_column_header(
        mut self,
        column: usize,
        cell: impl Into<Cell>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.set_column_header(column, cell)?;
        Ok(self)
    }

    /// Insert or replace a row header.
    pub fn set_row_header(mut self, row: usize, cell: impl Into<Cell>) -> crate::Result<Self> {
        self.plot = self.plot.set_row_header(row, cell)?;
        Ok(self)
    }

    /// Set a body column's Grid policy, shared with column headers.
    pub fn column_track(mut self, column: usize, size: TrackSize) -> crate::Result<Self> {
        self.plot = self.plot.column_track(column, size)?;
        Ok(self)
    }

    /// Explicit sizing policy for the given column.
    pub fn get_column_track(&self, column: usize) -> Option<TrackSize> {
        self.plot.get_column_track(column)
    }

    /// Set a body row's Grid policy, shared with row headers.
    pub fn row_track(mut self, row: usize, size: TrackSize) -> crate::Result<Self> {
        self.plot = self.plot.row_track(row, size)?;
        Ok(self)
    }

    /// Explicit sizing policy for the given row.
    pub fn get_row_track(&self, row: usize) -> Option<TrackSize> {
        self.plot.get_row_track(row)
    }
}

impl TryFrom<PlotAdapter<'_, kind::Table>> for crate::layout::PlotComponent {
    type Error = lichtung_plot::Error;

    fn try_from(table: PlotAdapter<'_, kind::Table>) -> crate::Result<Self> {
        table.plot.try_into()
    }
}

impl TryFrom<&PlotAdapter<'_, kind::Table>> for crate::layout::PlotComponent {
    type Error = lichtung_plot::Error;

    fn try_from(table: &PlotAdapter<'_, kind::Table>) -> crate::Result<Self> {
        (&table.plot).try_into()
    }
}
