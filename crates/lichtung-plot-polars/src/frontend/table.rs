//! Ordered exact table columns and native table configuration forwarding.
use super::PlotAdapter;
use crate::capture::Capture;
use crate::error::BindingResult;
use crate::{
    binding::ColumnsInput,
    coordinates::{AxisBound, AxisRef, AxisValue},
    data::{Date, Duration, ExactInteger, LocalTimestamp, RawKey, SourceRows, Timestamp},
    kind,
    layout::{PanelPath, TrackSize},
    plots::{Cell, CellValue, TableColumn, TableField},
    AdapterError, NumericFormat, Plot,
};
use polars_core::prelude::{Column, DataFrame, DataType, TimeUnit};

fn native_row(column: &Column, row: usize, error: &lichtung_plot::Error) -> AdapterError {
    crate::error::native(
        column,
        "table values",
        lichtung_plot::Error::Data(format!("row {row}: {error}").into()),
    )
}

fn native_message(column: &Column, message: impl Into<String>) -> AdapterError {
    crate::error::native(
        column,
        "table values",
        lichtung_plot::Error::Data(message.into().into()),
    )
}

fn multiplier(unit: TimeUnit) -> i128 {
    match unit {
        TimeUnit::Nanoseconds => 1,
        TimeUnit::Microseconds => 1_000,
        TimeUnit::Milliseconds => 1_000_000,
    }
}

fn local_timestamp(ns: i128, column: &Column, row: usize) -> BindingResult<LocalTimestamp> {
    const DAY_NS: i128 = 86_400_000_000_000;
    let days = i64::try_from(ns.div_euclid(DAY_NS))
        .map_err(|_| native_message(column, format!("row {row}: local timestamp date overflow")))?;
    let date =
        Date::from_days_since_epoch(days).map_err(|error| native_row(column, row, &error))?;
    let of_day = u64::try_from(ns.rem_euclid(DAY_NS))
        .map_err(|_| native_message(column, format!("row {row}: local timestamp overflow")))?;
    let nanos = u32::try_from(of_day % 1_000_000_000).map_err(|_| {
        native_message(column, format!("row {row}: timestamp nanoseconds overflow"))
    })?;
    let seconds = of_day / 1_000_000_000;
    let hour = u8::try_from(seconds / 3_600)
        .map_err(|_| native_message(column, format!("row {row}: timestamp hour overflow")))?;
    let minute = u8::try_from((seconds / 60) % 60)
        .map_err(|_| native_message(column, format!("row {row}: timestamp minute overflow")))?;
    let second = u8::try_from(seconds % 60)
        .map_err(|_| native_message(column, format!("row {row}: timestamp second overflow")))?;
    LocalTimestamp::new(date, hour, minute, second, nanos)
        .map_err(|error| native_row(column, row, &error))
}

fn integer_values<T: Into<ExactInteger>>(
    column: &Column,
    values: impl IntoIterator<Item = Option<T>>,
) -> BindingResult<Vec<CellValue>> {
    let mut out = crate::snapshot::buffer(column, "table values")?;
    for value in values {
        out.push(value.map_or(CellValue::Missing, |value| CellValue::Integer(value.into())));
    }
    Ok(out)
}

fn float_values<T: Into<f64>>(
    column: &Column,
    values: impl IntoIterator<Item = Option<T>>,
) -> BindingResult<Vec<CellValue>> {
    let mut out = crate::snapshot::buffer(column, "table values")?;
    for value in values {
        out.push(value.map_or(CellValue::Missing, |value| CellValue::Float(value.into())));
    }
    Ok(out)
}

macro_rules! table_integer_column {
    ($column:expr, $accessor:ident) => {{
        let values = $column
            .$accessor()
            .map_err(|source| crate::error::polars($column, source))?;
        integer_values($column, values.iter())
    }};
}

macro_rules! table_float_column {
    ($column:expr, $accessor:ident) => {{
        let values = $column
            .$accessor()
            .map_err(|source| crate::error::polars($column, source))?;
        float_values($column, values.iter())
    }};
}

fn boolean_column(column: &Column) -> BindingResult<Vec<CellValue>> {
    let values = column
        .bool()
        .map_err(|source| crate::error::polars(column, source))?;
    let mut out = crate::snapshot::buffer(column, "table values")?;
    for value in values.iter() {
        out.push(value.map_or(CellValue::Missing, CellValue::Boolean));
    }
    Ok(out)
}

fn text_column(column: &Column) -> BindingResult<Vec<CellValue>> {
    let values = column
        .str()
        .map_err(|source| crate::error::polars(column, source))?;
    let mut out = crate::snapshot::buffer(column, "table values")?;
    for value in values.iter() {
        out.push(value.map_or(CellValue::Missing, |value| {
            CellValue::Text(value.to_owned())
        }));
    }
    Ok(out)
}

fn categorical_column(column: &Column) -> BindingResult<Vec<CellValue>> {
    let decoded = crate::category::values(column)?;
    let mut out = crate::snapshot::buffer(column, "table values")?;
    for value in decoded {
        out.push(value.map_or(CellValue::Missing, |value| {
            CellValue::Category(RawKey::from(value.as_str()))
        }));
    }
    Ok(out)
}

fn date_column(column: &Column) -> BindingResult<Vec<CellValue>> {
    let chunked = column
        .date()
        .map_err(|source| crate::error::polars(column, source))?;
    let mut out = crate::snapshot::buffer(column, "table values")?;
    for (row, value) in chunked.physical().iter().enumerate() {
        out.push(match value {
            None => CellValue::Missing,
            Some(days) => CellValue::Date(
                Date::from_days_since_epoch(i64::from(days))
                    .map_err(|error| native_row(column, row, &error))?,
            ),
        });
    }
    Ok(out)
}

fn datetime_column(
    column: &Column,
    unit: TimeUnit,
    tz: Option<&polars_core::prelude::TimeZone>,
) -> BindingResult<Vec<CellValue>> {
    let chunked = column
        .datetime()
        .map_err(|source| crate::error::polars(column, source))?;
    let scale = multiplier(unit);
    let zone = tz
        .map(|zone| {
            crate::input::parse_polars_tz(zone.as_str(), "table values").map_err(|error| {
                crate::error::binding(
                    "table values",
                    format!("column {:?}: {error}", column.name()),
                )
            })
        })
        .transpose()?;
    let mut out = crate::snapshot::buffer(column, "table values")?;
    for (row, value) in chunked.physical().iter().enumerate() {
        out.push(match value {
            None => CellValue::Missing,
            Some(raw) => {
                let ns = i128::from(raw).checked_mul(scale).ok_or_else(|| {
                    native_message(column, format!("row {row}: timestamp overflow"))
                })?;
                match &zone {
                    Some(zone) => {
                        let instant = Timestamp::from_unix_ns(ns)
                            .and_then(|value| value.with_zone(Some(zone.clone())))
                            .map_err(|error| native_row(column, row, &error))?;
                        CellValue::Instant(instant)
                    }
                    None => CellValue::LocalTimestamp(local_timestamp(ns, column, row)?),
                }
            }
        });
    }
    Ok(out)
}

fn duration_column(column: &Column, unit: TimeUnit) -> BindingResult<Vec<CellValue>> {
    let chunked = column
        .duration()
        .map_err(|source| crate::error::polars(column, source))?;
    let scale = multiplier(unit);
    let mut out = crate::snapshot::buffer(column, "table values")?;
    for (row, value) in chunked.physical().iter().enumerate() {
        out.push(match value {
            None => CellValue::Missing,
            Some(raw) => {
                let ns = i128::from(raw).checked_mul(scale).ok_or_else(|| {
                    native_message(column, format!("row {row}: duration overflow"))
                })?;
                CellValue::Duration(Duration::from_nanos(ns))
            }
        });
    }
    Ok(out)
}

fn table_values(column: &Column) -> BindingResult<Vec<CellValue>> {
    match column.dtype() {
        DataType::Boolean => boolean_column(column),
        DataType::Int8 => table_integer_column!(column, i8),
        DataType::Int16 => table_integer_column!(column, i16),
        DataType::Int32 => table_integer_column!(column, i32),
        DataType::Int64 => table_integer_column!(column, i64),
        DataType::Int128 => table_integer_column!(column, i128),
        DataType::UInt8 => table_integer_column!(column, u8),
        DataType::UInt16 => table_integer_column!(column, u16),
        DataType::UInt32 => table_integer_column!(column, u32),
        DataType::UInt64 => table_integer_column!(column, u64),
        DataType::UInt128 => table_integer_column!(column, u128),
        DataType::Float16 => table_float_column!(column, f16),
        DataType::Float32 => table_float_column!(column, f32),
        DataType::Float64 => table_float_column!(column, f64),
        DataType::String => text_column(column),
        DataType::Categorical(..) | DataType::Enum(..) => categorical_column(column),
        DataType::Null => {
            let mut out = crate::snapshot::buffer(column, "table values")?;
            out.extend(std::iter::repeat_n(CellValue::Missing, column.len()));
            Ok(out)
        }
        DataType::Date => date_column(column),
        DataType::Datetime(unit, tz) => datetime_column(column, *unit, tz.as_ref()),
        DataType::Duration(unit) => duration_column(column, *unit),
        _ => Err(crate::error::unsupported(column, "table values")),
    }
}

fn metadata(column: &Column) -> (String, Option<String>) {
    let unit = match column.dtype() {
        DataType::Datetime(unit, _) | DataType::Duration(unit) => Some(unit.to_ascii().to_owned()),
        _ => None,
    };
    (format!("{:?}", column.dtype()), unit)
}

pub(crate) fn table_column(
    column: &Column,
    origin: Option<(&crate::data::DataSourceInfo, usize)>,
) -> BindingResult<TableColumn> {
    let values = table_values(column)?;
    let (dtype, unit) = metadata(column);
    let mut table = TableColumn::new(column.name().as_str(), values)?.with_dtype(dtype);
    if let Some(unit) = unit {
        table = table.with_unit(unit);
    }
    if let Some((origin, ordinal)) = origin {
        table = table.with_source_field(origin.clone(), ordinal)?;
    }
    Ok(table)
}

fn build_table(
    columns: &[Column],
    origin: &crate::data::DataSourceInfo,
    shared: bool,
) -> BindingResult<(Vec<TableColumn>, usize)> {
    let rows = columns.first().map_or(0, Column::len);
    let mut table_columns = crate::snapshot::allocate(columns.len(), "table columns")?;
    for (ordinal, column) in columns.iter().enumerate() {
        crate::error::length("table", column.name().as_str(), rows, column.len())?;
        let source = shared.then_some((origin, ordinal));
        table_columns.push(table_column(column, source)?);
    }
    Ok((table_columns, rows))
}

impl<'source> PlotAdapter<'source, kind::Table> {
    /// Bind an ordered collection of independent Series/Column values or a frame.
    ///
    /// Direct vectors retain their own names and independent source captures;
    /// selected projections retain their shared original rectangle identity.
    pub fn new(columns: impl ColumnsInput) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::new(None);
        let (columns, origin, _) = capture.columns(columns)?;
        let shared = origin.selected_indices().is_some();
        let (table_columns, rows) = build_table(&columns, &origin, shared)?;
        let plot = Plot::table_columns(table_columns)?;
        Ok(Self::bound(plot, None, Some(rows), None))
    }

    /// Select ordered logical columns from a DataFrame and retain lookup.
    ///
    /// Original names, order, exact logical dtypes and the shared selection
    /// capture survive after the table is handed off.
    pub fn from_data(
        source: &'source DataFrame,
        columns: impl ColumnsInput,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::new(Some(source));
        let (columns, origin, _) = capture.columns(columns)?;
        let shared = origin.selector().is_some() || origin.selected_indices().is_some();
        let (table_columns, rows) = build_table(&columns, &origin, shared)?;
        let plot = Plot::table_columns(table_columns)?;
        let reference = capture.reference();
        Ok(Self::bound(plot, Some(source), Some(rows), reference))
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
