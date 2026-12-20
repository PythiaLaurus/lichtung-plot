//! Ordered column declarations and their original, independently captured fields.

use std::{collections::HashMap, sync::Arc};

use crate::{
    data::{source::collect_source, CfTimeReference, DataSourceInfo, RawKey},
    labels::{format_raw_key_display, format_raw_key_identity},
    units::Unit,
    Error, Result,
};

use super::{Body, Cell, CellSource, CellValue, Cells, TableData};

#[derive(Debug, Clone)]
enum FieldUnit {
    Label(String),
    Measurement(Unit),
    Time(CfTimeReference),
}

/// Original column metadata. This survives header changes and edits to
/// individual observations, even when every observation has been replaced.
#[derive(Debug, Clone)]
pub struct TableField {
    key: RawKey,
    name: Option<String>,
    dtype: Option<String>,
    unit: Option<FieldUnit>,
    source: DataSourceInfo,
    field: Option<usize>,
}

impl TableField {
    /// Original column key, including the original index of an unnamed array column.
    pub fn key(&self) -> &RawKey {
        &self.key
    }

    /// Original name, absent for an unnamed column.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Original external logical dtype, when supplied (including nullable fields).
    pub fn dtype(&self) -> Option<&str> {
        self.dtype.as_deref()
    }

    /// Original scientific or temporal unit, if supplied.
    pub fn unit(&self) -> Option<&str> {
        Some(match self.unit.as_ref()? {
            FieldUnit::Label(text) => text,
            FieldUnit::Measurement(unit) => unit.expression(),
            FieldUnit::Time(reference) => reference.units(),
        })
    }

    /// Resolved scientific unit, including all required local definitions.
    pub fn measurement_unit(&self) -> Option<&Unit> {
        match self.unit.as_ref()? {
            FieldUnit::Measurement(unit) => Some(unit),
            _ => None,
        }
    }

    /// Original CF epoch declaration for instant cells, when supplied.
    pub fn cf_reference(&self) -> Option<&CfTimeReference> {
        match self.unit.as_ref()? {
            FieldUnit::Time(reference) => Some(reference),
            _ => None,
        }
    }

    /// Original vector or selected rectangle.
    pub fn source(&self) -> &DataSourceInfo {
        &self.source
    }

    /// Column within the selected rectangle, or `None` for a vector.
    pub fn source_field(&self) -> Option<usize> {
        self.field
    }

    pub(super) fn source_slot(&self, row: usize) -> usize {
        self.field
            .map_or(row, |column| row * self.source.selected_shape()[1] + column)
    }
}

/// One native column for [`crate::Plot::table_columns`]. Supply `Option<T>`
/// or `CellValue::Missing` for nulls. No other scalar is treated as null.
#[derive(Debug, Clone)]
pub struct TableColumn {
    pub(crate) field: TableField,
    pub(crate) values: Vec<CellValue>,
}

impl TableColumn {
    pub(crate) fn set_identity(&mut self, key: RawKey, name: Option<&str>) -> Result<()> {
        validate_key(&key)?;
        self.field.key = key;
        self.field.name = name.map(str::to_owned);
        Ok(())
    }
    /// Capture a named column as an independent vector. Its key supplies
    /// the default header unless an original field name is supplied.
    pub fn new(
        key: impl Into<RawKey>,
        values: impl IntoIterator<Item = impl Into<CellValue>>,
    ) -> Result<Self> {
        let key = key.into();
        validate_key(&key)?;
        let name = Some(format_raw_key_display(&key));
        Self::capture(key, name, values)
    }

    /// Capture an unnamed matrix column by original index, without a header.
    pub fn unnamed(
        index: usize,
        values: impl IntoIterator<Item = impl Into<CellValue>>,
    ) -> Result<Self> {
        Self::capture(index.into(), None, values)
    }

    fn capture(
        key: RawKey,
        name: Option<String>,
        values: impl IntoIterator<Item = impl Into<CellValue>>,
    ) -> Result<Self> {
        let values = collect_source(values.into_iter().map(|v| Ok(v.into())))?;
        Ok(Self {
            field: TableField {
                key,
                name,
                dtype: None,
                unit: None,
                source: DataSourceInfo::direct(vec![values.len()]),
                field: None,
            },
            values,
        })
    }

    /// Set the source's field name without replacing its key.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.field.name = Some(name.into());
        self
    }

    /// Retain an adapter's original logical dtype, even for all-null columns.
    #[must_use]
    pub fn with_dtype(mut self, dtype: impl Into<String>) -> Self {
        self.field.dtype = Some(dtype.into());
        self
    }

    /// Retain a source label without interpreting it as a scientific unit.
    /// For resolved measurements use [`Self::with_measurement_unit`].
    #[must_use]
    pub fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.field.unit = Some(FieldUnit::Label(unit.into()));
        self
    }

    /// Retain a resolved source unit without projecting integer or decimal
    /// cells into floating point. A declaration may complete an unknown
    /// temperature role but cannot change the scale of stored values.
    pub fn with_measurement_unit(mut self, unit: Unit) -> Result<Self> {
        if let Some(original) = self.field.measurement_unit() {
            if !original.accepts_declaration(&unit)? {
                return Err(self.error(format_args!(
                    "conflicting source units {} and {}",
                    original.expression(),
                    unit.expression()
                )));
            }
            if original.same_representation(&unit) {
                return Ok(self);
            }
        } else if self.field.unit.is_some() {
            return Err(self.error(format_args!("column already has a source unit")));
        }
        for value in &self.values {
            crate::operation::check()?;
            if !matches!(
                value,
                CellValue::Missing
                    | CellValue::Integer(_)
                    | CellValue::Float(_)
                    | CellValue::Decimal { .. }
            ) {
                return Err(self.error(format_args!("measurements require numeric cells")));
            }
        }
        self.field.unit = Some(FieldUnit::Measurement(unit));
        Ok(self)
    }

    /// Record the CF declaration used to decode these instant cells.
    pub fn with_cf_reference(mut self, reference: CfTimeReference) -> Result<Self> {
        if self.field.unit.is_some() {
            return Err(self.error(format_args!("column already has a source unit")));
        }
        for value in &self.values {
            crate::operation::check()?;
            if !matches!(value, CellValue::Missing | CellValue::Instant(_)) {
                return Err(self.error(format_args!("CF epoch requires instant cells")));
            }
        }
        self.field.unit = Some(FieldUnit::Time(reference));
        Ok(self)
    }

    /// Apply a separate, equally long validity vector. Invalid observations
    /// are real missing cells. A valid bit cannot recreate an absent value.
    pub fn with_validity(mut self, validity: impl IntoIterator<Item = bool>) -> Result<Self> {
        let mut bits = validity.into_iter();
        let expected = self.values.len();
        for (row, value) in self.values.iter_mut().enumerate() {
            crate::operation::check()?;
            match bits.next() {
                Some(false) => *value = CellValue::Missing,
                Some(true) if *value != CellValue::Missing => (),
                Some(true) => {
                    return Err(self.error(format_args!("row {row} marked valid without a value")))
                }
                None => {
                    return Err(self.error(format_args!(
                        "validity ends at row {row}, expected {expected} bits"
                    )))
                }
            }
        }
        if bits.next().is_some() {
            return Err(self.error(format_args!(
                "extra validity bit at row {expected}, expected {expected} bits"
            )));
        }
        Ok(self)
    }

    /// Associate the exact capture of a selected or independently supplied vector.
    pub fn with_source(self, source: DataSourceInfo) -> Result<Self> {
        self.bind(source, None)
    }

    /// Associate one field of a shared ordered rectangle. `field` is the
    /// position in the selection, not the original column index.
    pub fn with_source_field(self, source: DataSourceInfo, field: usize) -> Result<Self> {
        self.bind(source, Some(field))
    }

    fn bind(mut self, source: DataSourceInfo, field: Option<usize>) -> Result<Self> {
        let shape = source.selected_shape();
        let len = self.values.len();
        let (index, width) = match (shape, field) {
            ([rows], None) if *rows == len => (0, 1),
            ([rows, width], Some(i))
                if *rows == len && i < *width && rows.checked_mul(*width).is_some() =>
            {
                (i, *width)
            }
            _ => {
                return Err(self.error(format_args!(
                    "source shape {shape:?}, field {field:?} incompatible with {len} rows"
                )))
            }
        };
        if let Some(keys) = source.selected_keys() {
            if keys.len() != width || keys[index] != self.field.key {
                return Err(self.error(format_args!(
                    "source field {index} does not match the column key"
                )));
            }
        }
        if let Some(indices) = source.selected_indices() {
            let [source_rows, source_width] = source.source_shape() else {
                return Err(self.error(format_args!(
                    "expected a rectangular source for selected field {index}"
                )));
            };
            if indices.len() != width
                || indices[index] >= *source_width
                || *source_rows != len
                || (source.selected_keys().is_none()
                    && self.field.key != RawKey::from(indices[index]))
            {
                return Err(self.error(format_args!(
                    "source field {index} does not match the column selection"
                )));
            }
        }
        if let Some(names) = source.selected_names() {
            self.field.name = Some(names[index].clone());
        }
        self.field.source = source;
        self.field.field = field;
        Ok(self)
    }

    fn error(&self, detail: std::fmt::Arguments<'_>) -> Error {
        Error::Data(
            format!(
                "table column {}: {detail}",
                format_raw_key_identity(&self.field.key)
            )
            .into(),
        )
    }

    /// Diagnose an unsupported input at the conversion boundary instead of
    /// coercing it to text or a binary float.
    pub fn unsupported_type(key: &RawKey, dtype: &str) -> Error {
        Error::Data(
            format!(
                "table column {}: unsupported dtype {dtype}",
                format_raw_key_identity(key)
            )
            .into(),
        )
    }
}

pub(super) fn validate_key(key: &RawKey) -> Result<()> {
    match key {
        RawKey::Unavailable(reason) => Err(Error::Data(
            format!("unavailable table key: {}", reason.reason()).into(),
        )),
        RawKey::Tuple(items) => items.iter().try_for_each(validate_key),
        RawKey::Interval(range) => {
            validate_key(range.left())?;
            validate_key(range.right())
        }
        _ => Ok(()),
    }
}

#[derive(Debug, Clone)]
pub(super) struct Columns {
    pub(super) fields: Vec<BoundColumn>,
    pub(super) slots: HashMap<RawKey, usize>,
}

#[derive(Debug, Clone)]
pub(super) struct BoundColumn {
    pub(super) field: Arc<TableField>,
    pub(super) cells: Arc<Vec<Cell>>,
}

impl TableData {
    pub(crate) fn from_columns(columns: impl IntoIterator<Item = TableColumn>) -> Result<Self> {
        let columns = collect_source(columns.into_iter().map(Ok))?;
        let width = columns.len();
        let rows = columns.first().map_or(0, |column| column.values.len());
        let mut table = Self::empty(rows, width)?;
        let mut slots = HashMap::new();
        slots
            .try_reserve(width)
            .map_err(|e| Error::Data(format!("table column index: {e}").into()))?;
        let mut headers = Cells::default();
        let fields = collect_source(columns.into_iter().enumerate().map(|(slot, column)| {
            if column.values.len() != rows {
                return Err(column.error(format_args!(
                    "slot {slot} has {} rows, expected {rows}",
                    column.values.len()
                )));
            }
            if let Some(other) = slots.insert(column.field.key.clone(), slot) {
                return Err(column.error(format_args!("duplicate key at slots {other} and {slot}")));
            }
            let field = Arc::new(column.field);
            if let Some(name) = &field.name {
                let mut header = Cell::new(name.clone());
                header.default_header = true;
                headers.set((0, slot), header, (1, width), "column header")?;
            }
            let cells =
                collect_source(column.values.into_iter().enumerate().map(|(row, value)| {
                    let mut cell = Cell::from_source(value, CellSource::Column(field.clone(), row));
                    cell.validate_for_table(row, slot)?;
                    cell.row_slot = Some(row);
                    Ok(cell)
                }))?;
            Ok(BoundColumn {
                field,
                cells: Arc::new(cells),
            })
        }))?;
        table.body = Body::Columns(Arc::new(Columns { fields, slots }));
        table.column_headers = Arc::new(headers);
        Ok(table)
    }
}
