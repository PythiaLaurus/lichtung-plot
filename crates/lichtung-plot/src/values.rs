//! Immutable Rust-native values accepted by plot constructors.

use std::collections::HashMap;
use std::sync::Arc;

use crate::data::binding::repeat_source_values;
use crate::data::source::{collect_source, copy_source_string, reserve_source};
use crate::data::{binding::VectorSource, DataSourceInfo, RawKey, TextValues};
use crate::Error;

/// Original source-row identities attached once to a plot's aligned values.
#[derive(Debug, Clone)]
pub struct SourceRows {
    rows: Arc<[usize]>,
    slots: Arc<HashMap<usize, usize>>,
    source: VectorSource,
}

pub(crate) enum RowIndex {
    Unique(SourceRows),
    Duplicate(usize),
}

impl SourceRows {
    /// Construct unique source-row identities.
    pub fn new(rows: impl IntoIterator<Item = usize>) -> Result<Self, Error> {
        let rows = collect_source(rows.into_iter().map(Ok))?;
        match Self::index(rows)? {
            RowIndex::Unique(rows) => Ok(rows),
            RowIndex::Duplicate(row) => Err(Error::Data(
                format!("source-row identities must be unique; found duplicate {row}").into(),
            )),
        }
    }

    // An explicit ID column must be unique. A member relation may instead
    // contain repeated selections, for which there is no one-to-one index.
    pub(crate) fn index(rows: Vec<usize>) -> Result<RowIndex, Error> {
        let mut slots = HashMap::new();
        crate::operation::check()?;
        slots
            .try_reserve(rows.len())
            .map_err(|error| Error::Data(format!("source-row identity storage: {error}").into()))?;
        for (slot, &row) in rows.iter().enumerate() {
            crate::operation::check()?;
            if slots.insert(row, slot).is_some() {
                return Ok(RowIndex::Duplicate(row));
            }
        }
        crate::operation::check()?;
        Ok(RowIndex::Unique(Self {
            source: VectorSource::direct(rows.len()),
            rows: rows.into(),
            slots: Arc::new(slots),
        }))
    }

    pub(crate) fn slot(&self, id: usize) -> Option<usize> {
        self.slots.get(&id).copied()
    }

    /// Retain the real source of the exact identity column or rectangle.
    #[doc(hidden)]
    pub fn with_source(mut self, source: DataSourceInfo) -> crate::Result<Self> {
        self.source = VectorSource::repeated(source, 1, self.len())?;
        Ok(self)
    }

    /// Original captured identity source.
    #[doc(hidden)]
    pub fn get_source(&self) -> &DataSourceInfo {
        self.source.info()
    }

    pub(crate) fn vector_source(&self) -> &VectorSource {
        &self.source
    }

    /// Select unique logical rows in the requested order, retaining the ID source.
    pub fn select(&self, indices: &[usize]) -> crate::Result<Self> {
        let rows = collect_source(indices.iter().map(|&index| {
            self.get(index).ok_or_else(|| {
                Error::Data(format!("source-row selection index {index} is out of bounds").into())
            })
        }))?;
        let mut selected = Self::new(rows)?;
        selected.source = self.source.select(indices)?;
        Ok(selected)
    }

    /// Number of represented rows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether no rows are represented.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Borrow the original source identifiers in their supplied order.
    #[must_use]
    pub fn as_slice(&self) -> &[usize] {
        &self.rows
    }

    /// Read one source identifier by its logical slot.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<usize> {
        self.rows.get(index).copied()
    }

    /// Iterate the actual source identifiers, without substituting row positions.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.rows.iter().copied()
    }
}

impl PartialEq for SourceRows {
    fn eq(&self, other: &Self) -> bool {
        self.rows == other.rows
    }
}

impl Eq for SourceRows {}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Validity {
    All,
    // Numeric working columns only: values are packed in original-slot order
    // at the same indices as these sorted, unique rows. Present NaN, infinity
    // and signed zero remain values; only missing slots are omitted.
    Sparse(Arc<SparseSlots>),
    Bitmap(Arc<[u64]>),
}

#[derive(Debug, PartialEq, Eq)]
struct SparseSlots {
    len: usize,
    rows: Vec<usize>,
}

impl Validity {
    fn original_slot(&self, index: usize) -> Option<usize> {
        match self {
            Self::Sparse(slots) => slots.rows.get(index).copied(),
            Self::All | Self::Bitmap(_) => self.is_valid(index).then_some(index),
        }
    }

    fn expand_rows(&self, len: usize, copies: usize) -> crate::Result<Self> {
        if matches!(self, Self::All) {
            return Ok(Self::All);
        }
        let mut words = Vec::new();
        reserve_source(&mut words, len.div_ceil(64))?;
        words.resize(len.div_ceil(64), 0_u64);
        for index in 0..len {
            crate::operation::check()?;
            if self.is_valid(index / copies) {
                words[index / 64] |= 1_u64 << (index % 64);
            }
        }
        Ok(Self::Bitmap(words.into()))
    }

    fn from_flags(flags: &[bool]) -> Self {
        if flags.iter().all(|valid| *valid) {
            return Self::All;
        }
        Self::bitmap(flags, vec![0_u64; flags.len().div_ceil(64)])
    }

    fn try_from_flags(flags: &[bool]) -> crate::Result<Self> {
        crate::operation::check()?;
        if flags.iter().filter(|&&valid| valid).count() == flags.len() {
            return Ok(Self::All);
        }
        let count = flags.len().div_ceil(64);
        let mut words = Vec::new();
        reserve_source(&mut words, count)?;
        words.resize(count, 0);
        crate::operation::check()?;
        Ok(Self::bitmap(flags, words))
    }

    fn bitmap(flags: &[bool], mut words: Vec<u64>) -> Self {
        for (index, valid) in flags.iter().copied().enumerate() {
            if valid {
                words[index / 64] |= 1_u64 << (index % 64);
            }
        }
        Self::Bitmap(words.into())
    }

    fn is_valid(&self, index: usize) -> bool {
        match self {
            Self::All => true,
            Self::Sparse(slots) => slots.rows.binary_search(&index).is_ok(),
            Self::Bitmap(words) => words
                .get(index / 64)
                .is_some_and(|word| word & (1_u64 << (index % 64)) != 0),
        }
    }
}

/// Original-slot iteration without a sparse branch per dense value.
enum NumericIter<'a> {
    All {
        values: &'a [f64],
        row: usize,
    },
    Bitmap {
        values: &'a [f64],
        words: &'a [u64],
        row: usize,
        len: usize,
    },
    Sparse {
        slots: &'a SparseSlots,
        values: &'a [f64],
        row: usize,
        next_slot: usize,
    },
}

impl NumericIter<'_> {
    fn exhaust(&mut self) {
        match self {
            Self::All { values, row } => *row = values.len(),
            Self::Bitmap { row, len, .. } => *row = *len,
            Self::Sparse {
                slots,
                row,
                next_slot,
                ..
            } => {
                *row = slots.len;
                *next_slot = slots.rows.len();
            }
        }
    }
}

impl Iterator for NumericIter<'_> {
    type Item = Option<f64>;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::All { values, row } => {
                let value = *values.get(*row)?;
                *row += 1;
                Some(Some(value))
            }
            Self::Bitmap {
                values,
                words,
                row,
                len,
            } => {
                if *row >= *len {
                    return None;
                }
                let index = *row;
                *row += 1;
                let valid = words
                    .get(index / 64)
                    .is_some_and(|word| word & (1_u64 << (index % 64)) != 0);
                Some(valid.then_some(values[index]))
            }
            Self::Sparse {
                slots,
                values,
                row,
                next_slot,
            } => {
                if *row >= slots.len {
                    return None;
                }
                let current = *row;
                *row += 1;
                while slots
                    .rows
                    .get(*next_slot)
                    .is_some_and(|&slot| slot < current)
                {
                    *next_slot += 1;
                }
                if slots.rows.get(*next_slot) == Some(&current) {
                    let value = values[*next_slot];
                    *next_slot += 1;
                    Some(Some(value))
                } else {
                    Some(None)
                }
            }
        }
    }

    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        if n >= self.len() {
            self.exhaust();
            return None;
        }
        match self {
            Self::All { values, row } => {
                let index = *row + n;
                *row = index + 1;
                Some(Some(values[index]))
            }
            Self::Bitmap {
                values, words, row, ..
            } => {
                let index = *row + n;
                *row = index + 1;
                let valid = words
                    .get(index / 64)
                    .is_some_and(|word| word & (1_u64 << (index % 64)) != 0);
                Some(valid.then_some(values[index]))
            }
            Self::Sparse {
                slots,
                values,
                row,
                next_slot,
            } => {
                let target = *row + n;
                *row = target + 1;
                let advance = slots.rows[*next_slot..].partition_point(|&slot| slot < target);
                *next_slot += advance;
                if slots.rows.get(*next_slot) == Some(&target) {
                    let value = values[*next_slot];
                    *next_slot += 1;
                    Some(Some(value))
                } else {
                    Some(None)
                }
            }
        }
    }

    fn count(self) -> usize {
        self.len()
    }

    fn last(mut self) -> Option<Self::Item> {
        let len = self.len();
        (len > 0).then(|| self.nth(len - 1)).flatten()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.len();
        (len, Some(len))
    }
}

impl ExactSizeIterator for NumericIter<'_> {
    fn len(&self) -> usize {
        match self {
            Self::All { values, row } => values.len() - *row,
            Self::Bitmap { len, row, .. } => *len - *row,
            Self::Sparse { slots, row, .. } => slots.len - *row,
        }
    }
}

#[derive(Debug, Clone)]
enum Measurement {
    Single(crate::units::Unit),
    Columns(crate::data::VariableValues),
}

impl PartialEq for Measurement {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Single(a), Self::Single(b)) => a == b,
            (Self::Columns(a), Self::Columns(b)) => a
                .columns()
                .map(NumericValues::get_unit)
                .eq(b.columns().map(NumericValues::get_unit)),
            _ => false,
        }
    }
}

/// Named nullable numeric values stored as immutable native `f64` data.
#[derive(Debug, Clone)]
pub struct NumericValues {
    name: Arc<str>,
    unit: Option<Arc<Measurement>>,
    values: Arc<[f64]>,
    validity: Validity,
    field_key: Option<Arc<(RawKey, Arc<str>)>>,
    source: VectorSource,
}

impl NumericValues {
    /// Declare the measurement unit without rescaling the original values.
    /// For an unspecified temperature, explicitly choose points or differences
    /// in the original scale. Use [`Self::converted`] to change representation.
    pub fn unit(mut self, unit: impl crate::units::IntoUnit) -> crate::Result<Self> {
        let unit = unit.into_unit()?;
        if self.variable_units().is_some() {
            return Err(Error::Data(
                "cannot replace a collection of column units with one declaration".into(),
            ));
        }
        if let Some(original) = self.get_unit() {
            if !original.accepts_declaration(&unit) {
                return Err(Error::Data(
                    format!(
                        "{} already measures {}; cannot relabel as {}",
                        self.name(),
                        original.expression(),
                        unit.expression()
                    )
                    .into(),
                ));
            }
        }
        self.unit = Some(Arc::new(Measurement::Single(unit)));
        Ok(self)
    }

    /// Borrow the immutable source unit, if supplied.
    #[must_use]
    pub fn get_unit(&self) -> Option<&crate::units::Unit> {
        match self.unit.as_deref()? {
            Measurement::Single(unit) => Some(unit),
            Measurement::Columns(_) => None,
        }
    }

    /// A Matrix constructor is shared by cells with distinct physical roles.
    /// Its exemplar supplies the shape, keys and alignment, never a unit.
    pub(crate) fn matrix_role_template(&self) -> Self {
        Self {
            unit: None,
            ..self.clone()
        }
    }

    pub(crate) fn unspecified_temperature(&self) -> bool {
        self.get_unit()
            .is_some_and(|u| u.kind() == crate::units::QuantityKind::TemperatureUnspecified)
    }

    /// An explicit source can supply a missing temperature role on the
    /// original scale. Other measured fields keep their own representation.
    pub(crate) fn declared_source<'a>(
        &'a self,
        source: Option<&'a crate::units::Unit>,
    ) -> Option<&'a crate::units::Unit> {
        match (self.get_unit(), source) {
            (Some(unit), Some(source)) if unit.completes_temperature_with(source) => Some(source),
            (original, fallback) => original.or(fallback),
        }
    }

    pub(crate) fn with_default_unit(&self, unit: &crate::units::Unit) -> Self {
        let mut copy = self.clone();
        if copy.unit.is_none()
            || self
                .get_unit()
                .is_some_and(|u| u.completes_temperature_with(unit))
        {
            copy.unit = Some(Arc::new(Measurement::Single(unit.clone())));
        }
        copy
    }

    /// Record per-field metadata in the selection order of a row-major
    /// rectangle. Values remain in their original representation until the
    /// operation resolves a common display target.
    #[doc(hidden)]
    pub fn with_column_units(self, units: Vec<Option<crate::units::Unit>>) -> crate::Result<Self> {
        let info = self.get_source();
        let [rows, width] = info.selected_shape() else {
            return Err(Error::Data(
                "column units require a rectangular source".into(),
            ));
        };
        if units.len() != *width
            || rows.checked_mul(*width) != Some(self.len())
            || info.selected_indices().is_some_and(|v| v.len() != *width)
            || info.selected_keys().is_some_and(|v| v.len() != *width)
            || info.selected_names().is_some_and(|v| v.len() != *width)
            || !self.source.is_identity()
        {
            return Err(Error::Data(
                "column units must match the original selected rectangle".into(),
            ));
        }
        if units.iter().all(Option::is_none) {
            return Ok(self);
        }
        if let Some(Some(first)) = units.first() {
            if units
                .iter()
                .all(|unit| unit.as_ref().is_some_and(|v| v.same_representation(first)))
            {
                return self.unit(first.clone());
            }
        }
        if self.unit.is_some() {
            return Err(Error::Data(
                "cannot overwrite existing measurement units".into(),
            ));
        }
        let columns = collect_source(units.into_iter().enumerate().map(|(i, unit)| {
            let index = info.selected_indices().map_or(i, |indices| indices[i]);
            let name = info
                .field(i)
                .map_or_else(|| index.to_string(), |(_, name)| name);
            let values = collect_source(
                (0..*rows).map(|row| Ok(self.get(row * width + i).expect("checked rectangle"))),
            )?;
            let mut column = Self::nullable(name, values);
            if let Some(unit) = unit {
                column = column.unit(unit)?;
            }
            Ok(column)
        }))?;
        let columns = crate::recipe::collection::panel_columns(info.clone(), columns)?;
        self.with_measurement_columns(columns)
    }

    // A panel can be a non-contiguous projection of the original rectangle.
    // Its columns already own their original slots and observation relation.
    pub(crate) fn with_measurement_columns(mut self, columns: Vec<Self>) -> crate::Result<Self> {
        let variables = crate::data::VariableValues::from_columns(columns);
        variables.validate()?;
        self.unit = Some(Arc::new(Measurement::Columns(variables)));
        Ok(self)
    }

    pub(crate) fn variable_units(&self) -> Option<&crate::data::VariableValues> {
        match self.unit.as_deref()? {
            Measurement::Columns(columns) => Some(columns),
            Measurement::Single(_) => None,
        }
    }

    fn convert_columns(
        &self,
        fallback: Option<&crate::units::Unit>,
        target: &crate::units::Unit,
        columns: &crate::data::VariableValues,
        relation: Option<crate::units::Equivalency>,
    ) -> crate::Result<Self> {
        let converters = collect_source(columns.columns().map(|column| {
            let source = column.declared_source(fallback).ok_or_else(|| {
                Error::Data(format!("{} has no source unit", column.name()).into())
            })?;
            Ok((source, source.converter_in(target, relation)?))
        }))?;
        if converters.is_empty() && !self.is_empty() {
            return Err(Error::Data(
                "nonempty measurements require at least one source column".into(),
            ));
        }
        let values = collect_source(self.values.iter().enumerate().map(|(index, &value)| {
            let Some(row) = self.validity.original_slot(index) else {
                return Ok(value);
            };
            if !value.is_finite() {
                return Ok(value);
            }
            let i = self.source.slot(row) % converters.len();
            let (source, convert) = &converters[i];
            convert.convert(value).map_err(|error| {
                error.with_prefix(&format!(
                    "{} slot {row}: {value} {} to {}",
                    columns.variables()[i].values.name(),
                    source.expression(),
                    target.expression()
                ))
            })
        }))?;
        let mut result = self.clone();
        result.values = values.into();
        result.unit = Some(Arc::new(Measurement::Single(target.clone())));
        Ok(result)
    }

    /// Convert finite measurements into a new snapshot. Nulls, nonfinite values,
    /// source selections and field identities keep their original semantics.
    pub fn converted(&self, target: impl crate::units::IntoUnit) -> crate::Result<Self> {
        self.convert_to(&target.into_unit()?, None)
    }

    /// Apply an explicit physical equivalency to a snapshot of this column.
    pub fn converted_with(
        &self,
        target: impl crate::units::IntoUnit,
        relation: crate::units::Equivalency,
    ) -> crate::Result<Self> {
        self.convert_to(&target.into_unit()?, Some(relation))
    }

    fn convert_to(
        &self,
        target: &crate::units::Unit,
        relation: Option<crate::units::Equivalency>,
    ) -> crate::Result<Self> {
        if let Some(columns) = self.variable_units() {
            return self.convert_columns(None, target, columns, relation);
        }
        let source = self
            .get_unit()
            .ok_or_else(|| Error::Data(format!("{} has no source unit", self.name()).into()))?;
        if let Some(relation) = relation {
            source.converter_to_with(target, relation)?;
            self.convert_in(source, target, Some(relation))
        } else {
            self.convert_measurements(source, target)
        }
    }

    pub(crate) fn convert_measurements(
        &self,
        source: &crate::units::Unit,
        target: &crate::units::Unit,
    ) -> crate::Result<Self> {
        self.convert_in(source, target, None)
    }

    /// Keep original slots in a panel working copy, excluding observations
    /// outside this owner's domain before applying a partial physical relation.
    pub(crate) fn restrict_measurements(&mut self, rows: Option<&[usize]>) -> crate::Result<()> {
        let Some(rows) = rows else { return Ok(()) };
        self.retain_measurements(rows.iter().copied(), |_| true)
    }

    /// Retain rows that also satisfy a paired observation
    /// constraint. Selection slots can be repeated or out of order.
    ///
    /// Sparse selections keep only present slots and their values in original
    /// slot order, so later conversions never walk or allocate the full column.
    pub(crate) fn retain_measurements(
        &mut self,
        rows: impl Iterator<Item = usize>,
        include: impl Fn(usize) -> bool,
    ) -> crate::Result<()> {
        let len = self.len();
        let mut selected = Vec::new();
        for slot in rows {
            crate::operation::check()?;
            if slot < len && self.validity.is_valid(slot) && include(slot) {
                if selected.len() == selected.capacity() {
                    let additional = selected.len().max(1);
                    reserve_source(&mut selected, additional)?;
                }
                selected.push(slot);
            }
        }
        if !selected.is_sorted() {
            crate::data::source::sort_source_by(&mut selected, usize::cmp)?;
        }
        selected.dedup();
        if selected.len() == len {
            if matches!(self.validity, Validity::Sparse(_)) {
                let dense = self.dense_values()?;
                self.values = dense.into();
            }
            self.validity = Validity::All;
        } else if len > 0 && selected.len() <= len / 2 {
            // A slot and its value together cost at most one dense column.
            // Keep the logical row space so all other channels stay aligned.
            let mut compact = Vec::new();
            reserve_source(&mut compact, selected.len())?;
            if let Validity::Sparse(slots) = &self.validity {
                // Both row lists are sorted and unique; merge them once.
                let mut index = 0;
                for &slot in &selected {
                    crate::operation::check()?;
                    while slots.rows.get(index).is_some_and(|&row| row < slot) {
                        index += 1;
                    }
                    if slots.rows.get(index) != Some(&slot) {
                        return Err(Error::Render(
                            "sparse selection lost an original slot".into(),
                        ));
                    }
                    compact.push(self.values[index]);
                    index += 1;
                }
            } else {
                for &slot in &selected {
                    crate::operation::check()?;
                    compact.push(self.values[slot]);
                }
            }
            let slots = crate::data::source::source_arc(SparseSlots {
                len,
                rows: selected,
            })?;
            self.values = compact.into();
            self.validity = Validity::Sparse(slots);
        } else {
            let previous_sparse = matches!(self.validity, Validity::Sparse(_));
            let mut words = Vec::new();
            reserve_source(&mut words, len.div_ceil(64))?;
            words.resize(len.div_ceil(64), 0_u64);
            for &slot in &selected {
                crate::operation::check()?;
                words[slot / 64] |= 1_u64 << (slot % 64);
            }
            if previous_sparse {
                let dense = self.dense_values()?;
                self.values = dense.into();
            }
            self.validity = Validity::Bitmap(words.into());
        }
        Ok(())
    }

    fn dense_values(&self) -> crate::Result<Vec<f64>> {
        let mut dense = Vec::new();
        reserve_source(&mut dense, self.len())?;
        for value in self.iter() {
            crate::operation::check()?;
            dense.push(value.unwrap_or_default());
        }
        Ok(dense)
    }

    pub(crate) fn convert_in(
        &self,
        source: &crate::units::Unit,
        target: &crate::units::Unit,
        relation: Option<crate::units::Equivalency>,
    ) -> crate::Result<Self> {
        if let Some(columns) = self.variable_units() {
            return self.convert_columns(Some(source), target, columns, relation);
        }
        if source.same_representation(target) {
            let mut result = self.clone();
            result.unit = Some(Arc::new(Measurement::Single(target.clone())));
            return Ok(result);
        }
        let converter = source.converter_in(target, relation)?;
        self.map_measurements(target, |value| converter.convert(value))
    }

    /// Map a homogeneous numeric field without changing nulls or source slots.
    pub(crate) fn map_measurements(
        &self,
        target: &crate::units::Unit,
        mut map: impl FnMut(f64) -> crate::Result<f64>,
    ) -> crate::Result<Self> {
        let mut result = self.clone();
        let values = collect_source(self.values.iter().enumerate().map(|(index, &value)| {
            let Some(row) = self.validity.original_slot(index) else {
                return Ok(value);
            };
            if !value.is_finite() {
                return Ok(value);
            }
            map(value).map_err(|error| error.with_prefix(&format!("{} row {row}", self.name())))
        }))?;
        result.values = values.into();
        result.unit = Some(Arc::new(Measurement::Single(target.clone())));
        Ok(result)
    }

    /// Replace validated finite coordinates after a producer transformation,
    /// retaining the column's field key, source selection and slot identities.
    pub(crate) fn measured_result(
        &self,
        values: impl Iterator<Item = f64>,
        unit: &crate::units::Unit,
    ) -> crate::Result<Self> {
        let values = collect_source(values.map(Ok))?;
        if values.len() != self.len() || self.has_nulls() {
            return Err(Error::Render(
                "measured result does not align with its input".into(),
            ));
        }
        let mut result = self.clone();
        result.values = values.into();
        result.unit = Some(Arc::new(Measurement::Single(unit.clone())));
        Ok(result)
    }

    pub(crate) fn with_value_name(mut self, name: &str) -> Self {
        self.name = Arc::from(name);
        self.field_key = None;
        self
    }
    /// Construct complete numeric values.
    #[must_use]
    pub fn new(name: impl Into<String>, values: impl IntoIterator<Item = f64>) -> Self {
        let values = values.into_iter().collect::<Vec<_>>();
        Self {
            name: Arc::from(name.into()),
            source: VectorSource::direct(values.len()),
            values: values.into(),
            validity: Validity::All,
            unit: None,
            field_key: None,
        }
    }

    /// Construct nullable numeric values without conflating nulls with `NaN`.
    #[must_use]
    pub fn nullable(
        name: impl Into<String>,
        values: impl IntoIterator<Item = Option<f64>>,
    ) -> Self {
        let values = values.into_iter().collect::<Vec<_>>();
        let validity =
            Validity::from_flags(&values.iter().map(Option::is_some).collect::<Vec<_>>());
        let values = values
            .into_iter()
            .map(|value| value.unwrap_or(0.0))
            .collect::<Vec<_>>();
        Self {
            name: Arc::from(name.into()),
            source: VectorSource::direct_nullable(
                values.len(),
                !matches!(&validity, Validity::All),
            ),
            values: values.into(),
            validity,
            unit: None,
            field_key: None,
        }
    }

    /// Semantic value name used for inferred labels and diagnostics.
    #[must_use]
    pub fn name(&self) -> &str {
        self.field_key
            .as_deref()
            .map_or(&self.name, |(_, name)| name)
    }

    /// Restrict a working scale column to its facet without renumbering rows.
    /// Selection slots are original logical indices and may repeat or be
    /// unordered. Only the selected slots are inspected.
    pub(crate) fn select_scale_rows(&mut self, slots: &[usize]) -> crate::Result<()> {
        let len = self.len();
        for &slot in slots {
            crate::operation::check()?;
            if slot >= len {
                return Err(Error::Data("scale selection slot is out of bounds".into()));
            }
        }
        self.retain_measurements(slots.iter().copied(), |_| true)
    }

    pub(crate) fn retain_column_validity(&mut self, columns: &[Self]) -> crate::Result<()> {
        self.source.retain_column_validity(columns)
    }

    /// Renderer field name retained by the native binding.
    #[doc(hidden)]
    pub fn raw_name(&self) -> &str {
        &self.name
    }

    pub(crate) fn raw_field(&self) -> crate::data::category::RawField {
        let key = self
            .field_key()
            .cloned()
            .unwrap_or_else(|| RawKey::from(self.raw_name()));
        crate::data::category::RawField::from_key(Arc::clone(&self.name), key)
    }

    /// Attach the actual original field identity, independently of its renderer key.
    #[doc(hidden)]
    #[must_use]
    pub fn with_field_key(mut self, key: RawKey, name: impl Into<String>) -> Self {
        self.field_key = Some(Arc::new((key, Arc::from(name.into()))));
        self
    }

    /// Original field key, if this variable has one.
    #[doc(hidden)]
    pub fn field_key(&self) -> Option<&RawKey> {
        self.field_key.as_deref().map(|(key, _)| key)
    }

    /// Attach the actual source selection at the binding boundary.
    #[doc(hidden)]
    pub fn with_source(self, source: DataSourceInfo) -> crate::Result<Self> {
        self.with_repeated_source(source, 1)
    }

    /// Retain the original row relation for a row-major repeated binding.
    #[doc(hidden)]
    pub fn with_repeated_source(
        mut self,
        source: DataSourceInfo,
        copies: usize,
    ) -> crate::Result<Self> {
        self.source = VectorSource::repeated(source, copies, self.len())?.with_original_validity(
            self.len(),
            self.has_nulls(),
            |slot| self.validity.is_valid(slot),
        )?;
        Ok(self)
    }

    /// Attach a verified logical selection of original source slots.
    #[doc(hidden)]
    pub fn with_source_slots(
        mut self,
        source: DataSourceInfo,
        slots: Vec<usize>,
    ) -> crate::Result<Self> {
        self.source = VectorSource::gathered(source, slots, self.len())?.with_original_validity(
            self.len(),
            self.has_nulls(),
            |slot| self.validity.is_valid(slot),
        )?;
        Ok(self)
    }

    /// Borrow the original source selection.
    #[doc(hidden)]
    pub fn get_source(&self) -> &DataSourceInfo {
        self.source.info()
    }

    pub(crate) fn expand_rows(mut self, copies: usize) -> crate::Result<Self> {
        if copies == 0 {
            return Err(Error::Data(
                "row repetition requires at least one copy".into(),
            ));
        }
        if let Validity::Sparse(slots) = &self.validity {
            let len = slots.len.checked_mul(copies).ok_or_else(|| {
                Error::Data("repeated value count exceeds supported storage".into())
            })?;
            let count = slots.rows.len().checked_mul(copies).ok_or_else(|| {
                Error::Data("repeated value count exceeds supported storage".into())
            })?;
            let mut rows = Vec::new();
            reserve_source(&mut rows, count)?;
            for &slot in &slots.rows {
                let base = slot.checked_mul(copies).ok_or_else(|| {
                    Error::Data("repeated value count exceeds supported storage".into())
                })?;
                for offset in 0..copies {
                    crate::operation::check()?;
                    rows.push(base + offset);
                }
            }
            let mut values = Vec::new();
            reserve_source(&mut values, count)?;
            for &value in self.values.iter() {
                for _ in 0..copies {
                    crate::operation::check()?;
                    values.push(value);
                }
            }
            let slots = crate::data::source::source_arc(SparseSlots { len, rows })?;
            self.values = values.into();
            self.validity = Validity::Sparse(slots);
            return Ok(self);
        }
        self.values = repeat_source_values(&self.values, copies)?;
        self.validity = self.validity.expand_rows(self.values.len(), copies)?;
        Ok(self)
    }

    pub(crate) fn with_row_scope(mut self) -> Self {
        self.source.mark_rows();
        self
    }

    pub(crate) fn vector_source(&self) -> &VectorSource {
        &self.source
    }

    pub(crate) fn has_nulls(&self) -> bool {
        !matches!(self.validity, Validity::All)
    }

    /// Original source-row relation for an actual logical slot.
    #[doc(hidden)]
    pub fn source_slot(&self, index: usize) -> Option<usize> {
        (index < self.len()).then(|| self.source.slot(index))
    }

    /// Gather by logical slot. Repeating a slot preserves its column source but
    /// cannot carry a unique observation identity.
    pub fn select(&self, indices: &[usize]) -> crate::Result<Self> {
        let values = collect_source(indices.iter().map(|&index| {
            self.get(index)
                .map(Option::unwrap_or_default)
                .ok_or_else(|| {
                    Error::Data(format!("numeric selection index {index} is out of bounds").into())
                })
        }))?;
        let validity = if matches!(self.validity, Validity::All) {
            Validity::All
        } else {
            let flags = collect_source(
                indices
                    .iter()
                    .map(|&index| Ok(self.validity.is_valid(index))),
            )?;
            Validity::try_from_flags(&flags)?
        };
        crate::operation::check()?;
        Ok(Self {
            name: self.name.clone(),
            values: values.into(),
            validity,
            unit: self.unit.clone(),
            field_key: self.field_key.clone(),
            source: self.source.select(indices)?,
        })
    }

    /// Number of values, including nulls.
    #[must_use]
    pub fn len(&self) -> usize {
        match &self.validity {
            Validity::Sparse(slots) => slots.len,
            _ => self.values.len(),
        }
    }

    /// Whether no values are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Read one original numeric slot; outer None is out of bounds, and inner
    /// None is missing. Present NaN, infinity and signed zero are retained.
    #[must_use]
    pub fn get(&self, row: usize) -> Option<Option<f64>> {
        match &self.validity {
            Validity::All => self.values.get(row).copied().map(Some),
            Validity::Bitmap(_) => self
                .values
                .get(row)
                .map(|value| self.validity.is_valid(row).then_some(*value)),
            Validity::Sparse(slots) => (row < slots.len).then(|| {
                slots
                    .rows
                    .binary_search(&row)
                    .ok()
                    .map(|index| self.values[index])
            }),
        }
    }

    #[cfg(test)]
    pub(crate) fn stored_measurements(&self) -> usize {
        self.values.len()
    }

    /// Iterate the original slots, including missing entries.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<f64>> + '_ {
        match &self.validity {
            Validity::All => NumericIter::All {
                values: &self.values,
                row: 0,
            },
            Validity::Bitmap(words) => NumericIter::Bitmap {
                values: &self.values,
                words,
                row: 0,
                len: self.values.len(),
            },
            Validity::Sparse(slots) => NumericIter::Sparse {
                slots,
                values: &self.values,
                row: 0,
                next_slot: 0,
            },
        }
    }

    /// Query the actual validity bit independently of numerical finiteness.
    #[must_use]
    pub fn is_valid(&self, row: usize) -> Option<bool> {
        (row < self.len()).then(|| self.validity.is_valid(row))
    }
}

impl PartialEq for NumericValues {
    fn eq(&self, other: &Self) -> bool {
        self.unit == other.unit
            && self.name == other.name
            && self.field_key == other.field_key
            && self.len() == other.len()
            && self
                .iter()
                .map(|value| value.map(f64::to_bits))
                .eq(other.iter().map(|value| value.map(f64::to_bits)))
    }
}

impl Eq for NumericValues {}

/// Named nullable categorical values stored with stable dictionary encoding.
#[derive(Debug, Clone)]
pub struct CategoryValues {
    name: Arc<str>,
    levels: Arc<[String]>,
    codes: Arc<[u32]>,
    validity: Validity,
    original_keys: Option<Arc<crate::data::KeyValues>>,
    field_key: Option<Arc<(RawKey, Arc<str>)>>,
    source: VectorSource,
}

impl CategoryValues {
    /// Construct complete categorical values in first-observed level order.
    pub fn new<S>(
        name: impl Into<String>,
        values: impl IntoIterator<Item = S>,
    ) -> Result<Self, Error>
    where
        S: Into<String>,
    {
        Self::from_optional(
            name.into(),
            values.into_iter().map(|value| Ok(Some(value.into()))),
        )
    }

    /// Construct nullable categorical values in first-observed level order.
    pub fn nullable<S>(
        name: impl Into<String>,
        values: impl IntoIterator<Item = Option<S>>,
    ) -> Result<Self, Error>
    where
        S: Into<String>,
    {
        Self::from_optional(
            name.into(),
            values.into_iter().map(|value| Ok(value.map(Into::into))),
        )
    }

    fn from_optional(
        name: String,
        values: impl IntoIterator<Item = Result<Option<String>, Error>>,
    ) -> Result<Self, Error> {
        let values = collect_source(values.into_iter())?;
        let mut levels = Vec::new();
        let mut indices = HashMap::new();
        let mut codes = Vec::new();
        let mut valid = Vec::new();
        reserve_source(&mut codes, values.len())?;
        reserve_source(&mut valid, values.len())?;
        for value in values {
            crate::operation::check()?;
            let Some(value) = value else {
                valid.push(false);
                codes.push(0);
                continue;
            };
            valid.push(true);
            let code = if let Some(code) = indices.get(&value).copied() {
                code
            } else {
                let code = u32::try_from(levels.len()).map_err(|_| {
                    Error::Data(
                        format!(
                            "categorical values {name:?} exceed the supported distinct-level count"
                        )
                        .into(),
                    )
                })?;
                reserve_source(&mut levels, 1)?;
                crate::operation::check()?;
                indices.try_reserve(1).map_err(|error| {
                    Error::Data(format!("category dictionary storage: {error}").into())
                })?;
                indices.insert(copy_source_string(&value)?, code);
                levels.push(value);
                code
            };
            codes.push(code);
        }
        let validity = Validity::try_from_flags(&valid)?;
        crate::operation::check()?;
        Ok(Self {
            name: Arc::from(name),
            levels: levels.into(),
            source: VectorSource::direct_nullable(codes.len(), !matches!(validity, Validity::All)),
            codes: codes.into(),
            validity,
            original_keys: None,
            field_key: None,
        })
    }

    /// Semantic value name used for inferred labels and diagnostics.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Number of values, including nulls.
    #[must_use]
    pub fn len(&self) -> usize {
        self.codes.len()
    }

    /// Whether no values are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.codes.is_empty()
    }

    /// Read one original categorical slot, distinguishing missing values from
    /// an out-of-bounds slot and from a present empty string.
    #[must_use]
    pub fn get(&self, row: usize) -> Option<Option<&str>> {
        (row < self.len()).then(|| {
            self.level_index(row)
                .map(|index| self.levels[index].as_str())
        })
    }

    /// First-observation ordinal in this column's own level dictionary.
    pub(crate) fn level_index(&self, row: usize) -> Option<usize> {
        let code = *self.codes.get(row)?;
        self.validity.is_valid(row).then_some(code as usize)
    }

    /// Iterate the original categorical slots, not internal dictionary codes.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<&str>> + '_ {
        (0..self.len()).map(|row| self.get(row).expect("in-bounds source slot"))
    }

    /// Query the original validity bit.
    #[must_use]
    pub fn is_valid(&self, row: usize) -> Option<bool> {
        (row < self.len()).then(|| self.validity.is_valid(row))
    }

    /// Distinct present categories in first-observed order.
    #[must_use]
    pub fn levels(&self) -> &[String] {
        &self.levels
    }

    /// Retain the complete non-string source identities for a generated
    /// categorical binding. The string projection remains the renderer's
    /// matching identity, not the raw value returned to a caller.
    #[doc(hidden)]
    pub fn with_key_values(mut self, keys: crate::data::KeyValues) -> Result<Self, Error> {
        if self.len() != keys.len()
            || (0..self.len()).any(|index| self.is_valid(index) != keys.is_valid(index))
        {
            return Err(Error::Data(
                "raw keys must align with their category projection".into(),
            ));
        }
        let key_count = match &keys {
            crate::data::KeyValues::Strings(values) => values.levels().len(),
            crate::data::KeyValues::Raw(values) => values.levels().len(),
        };
        let mut first_slots = Vec::new();
        reserve_source(&mut first_slots, self.levels.len())?;
        first_slots.resize(self.levels.len(), None);
        // Each projected level denotes exactly one original identity, and
        // distinct levels must denote distinct identities.
        let aligned = key_count == self.levels.len()
            && self.codes.iter().enumerate().all(|(row, &code)| {
                if !self.validity.is_valid(row) {
                    return true;
                }
                let first = *first_slots[code as usize].get_or_insert(row);
                match &keys {
                    crate::data::KeyValues::Strings(values) => values.get(first) == values.get(row),
                    crate::data::KeyValues::Raw(values) => values.get(first) == values.get(row),
                }
            });
        if !aligned {
            return Err(Error::Data(
                "category projection must preserve the distinct original keys".into(),
            ));
        }
        let source = match &keys {
            crate::data::KeyValues::Strings(values) => values.vector_source(),
            crate::data::KeyValues::Raw(values) => values.vector_source(),
        };
        if self.source.info() == source.info() {
            self.source.retain_original_validity(source);
        }
        self.original_keys = Some(Arc::new(keys));
        Ok(self)
    }

    /// Preserve the exact source relation of an original raw-key column while
    /// materializing its display-label projection.
    #[doc(hidden)]
    pub fn with_raw_key_values(self, keys: crate::data::RawKeyValues) -> Result<Self, Error> {
        let source = keys.vector_source().clone();
        let mut values = self.with_key_values(crate::data::KeyValues::Raw(keys))?;
        values.source = source;
        Ok(values)
    }

    /// Retain the original field key and its author-visible name when the
    /// adapter uses an internal matching identity.
    #[doc(hidden)]
    #[must_use]
    pub fn with_field_key(mut self, key: crate::data::RawKey, name: impl Into<String>) -> Self {
        self.field_key = Some(Arc::new((key, Arc::from(name.into()))));
        self
    }

    /// Borrow the original human-authored field name.
    #[doc(hidden)]
    pub fn original_name(&self) -> &str {
        self.field_key
            .as_deref()
            .map_or(&self.name, |(_, name)| name)
    }

    /// Original field key, if this variable has one.
    #[doc(hidden)]
    pub fn field_key(&self) -> Option<&RawKey> {
        self.field_key.as_deref().map(|(key, _)| key)
    }

    /// Attach the actual source selection at binding.
    #[doc(hidden)]
    pub fn with_source(self, source: DataSourceInfo) -> crate::Result<Self> {
        self.with_repeated_source(source, 1)
    }

    /// Retain the original row relation for a row-major repeated binding.
    #[doc(hidden)]
    pub fn with_repeated_source(
        mut self,
        source: DataSourceInfo,
        copies: usize,
    ) -> crate::Result<Self> {
        self.source = VectorSource::repeated(source, copies, self.len())?.with_original_validity(
            self.len(),
            self.has_nulls(),
            |slot| self.validity.is_valid(slot),
        )?;
        Ok(self)
    }

    /// Attach a verified logical selection of original source slots.
    #[doc(hidden)]
    pub fn with_source_slots(
        mut self,
        source: DataSourceInfo,
        slots: Vec<usize>,
    ) -> crate::Result<Self> {
        self.source = VectorSource::gathered(source, slots, self.len())?.with_original_validity(
            self.len(),
            self.has_nulls(),
            |slot| self.validity.is_valid(slot),
        )?;
        Ok(self)
    }

    /// Retain the actual repeating selected-column identity relation.
    #[doc(hidden)]
    pub fn with_cycled_source(mut self, source: DataSourceInfo) -> crate::Result<Self> {
        self.source = VectorSource::cycled(source, self.len())?.with_original_validity(
            self.len(),
            self.has_nulls(),
            |slot| self.validity.is_valid(slot),
        )?;
        Ok(self)
    }

    /// Borrow the originally captured source selection.
    #[doc(hidden)]
    pub fn get_source(&self) -> &DataSourceInfo {
        self.source.info()
    }

    pub(crate) fn expand_rows(mut self, copies: usize) -> crate::Result<Self> {
        self.codes = repeat_source_values(&self.codes, copies)?;
        self.validity = self.validity.expand_rows(self.len(), copies)?;
        self.original_keys = self
            .original_keys
            .as_deref()
            .map(|keys| keys.expand_rows(copies).map(Arc::new))
            .transpose()?;
        Ok(self)
    }

    pub(crate) fn with_row_scope(mut self) -> Self {
        self.source.mark_rows();
        self
    }

    pub(crate) fn vector_source(&self) -> &VectorSource {
        &self.source
    }

    pub(crate) fn has_nulls(&self) -> bool {
        !matches!(self.validity, Validity::All)
    }

    /// Original source row for a logical slot.
    #[doc(hidden)]
    pub fn source_slot(&self, index: usize) -> Option<usize> {
        (index < self.len()).then(|| self.source.slot(index))
    }

    /// Gather by logical slot. Repeating a slot preserves its column source but
    /// cannot carry a unique observation identity.
    pub fn select(&self, indices: &[usize]) -> crate::Result<Self> {
        let mut values = Self::from_optional(
            copy_source_string(self.name())?,
            indices.iter().map(|&index| {
                let value = self.get(index).ok_or_else(|| {
                    Error::Data(format!("category selection index {index} is out of bounds").into())
                })?;
                value.map(copy_source_string).transpose()
            }),
        )?;
        values.field_key.clone_from(&self.field_key);
        values.source = self.source.select(indices)?;
        values.original_keys = self
            .original_keys
            .as_ref()
            .map(|keys| keys.select(indices).map(Arc::new))
            .transpose()?;
        Ok(values)
    }

    pub(crate) fn original_field(&self) -> crate::data::RawKey {
        self.field_key.as_deref().map_or_else(
            || crate::data::RawKey::from(self.name()),
            |(key, _)| key.clone(),
        )
    }

    /// Assign the semantic field name while retaining its actual key values.
    #[doc(hidden)]
    #[must_use]
    pub fn with_field_name(mut self, name: &str) -> Self {
        if self.name() != name {
            self.name = Arc::from(name);
        }
        self.field_key = None;
        self
    }

    /// Read the actual original category binding. Generated non-string fields
    /// expose their original keys rather than private category projections.
    #[must_use]
    pub fn key_values(&self) -> crate::data::KeyValues {
        if let Some(keys) = &self.original_keys {
            return match keys.as_ref() {
                crate::data::KeyValues::Strings(values) => {
                    let mut values = values.clone();
                    values.source = self.source.clone();
                    values.field_key.clone_from(&self.field_key);
                    crate::data::KeyValues::Strings(values)
                }
                crate::data::KeyValues::Raw(values) => crate::data::KeyValues::Raw(
                    values
                        .clone()
                        .with_name(self.original_name())
                        .with_vector_source(self.source.clone()),
                ),
            };
        }
        let mut values = self.clone();
        if let Some((_, name)) = values.field_key.as_deref() {
            values.name = Arc::clone(name);
        }
        crate::data::KeyValues::Strings(values)
    }

    /// Resolve a renderer level to its actual original category identity.
    pub(crate) fn key_for_level(&self, level: &str) -> Option<RawKey> {
        if self.original_keys.is_none() {
            return self
                .levels()
                .iter()
                .any(|value| value == level)
                .then(|| RawKey::from(level));
        }
        self.key_at(self.iter().position(|value| value == Some(level))?)
    }

    /// Resolve every distinct level to its original identity in one row scan.
    pub(crate) fn level_keys(&self) -> crate::Result<Vec<RawKey>> {
        if self.original_keys.is_none() {
            return collect_source(
                self.levels
                    .iter()
                    .map(|level| Ok(RawKey::from(level.as_str()))),
            );
        }
        let mut keys: Vec<Option<RawKey>> = Vec::new();
        reserve_source(&mut keys, self.levels.len())?;
        keys.resize_with(self.levels.len(), || None);
        for (row, &code) in self.codes.iter().enumerate() {
            crate::operation::check()?;
            if !self.validity.is_valid(row) {
                continue;
            }
            let index = usize::try_from(code).map_err(|_| {
                Error::Data("categorical level index exceeds machine capacity".into())
            })?;
            let Some(slot) = keys.get_mut(index) else {
                return Err(Error::Data(
                    "categorical level index exceeds the distinct-level table".into(),
                ));
            };
            if slot.is_none() {
                *slot =
                    Some(self.key_at(row).ok_or_else(|| {
                        Error::Data("categorical level has no original key".into())
                    })?);
            }
        }
        collect_source(keys.into_iter().enumerate().map(|(index, key)| {
            key.ok_or_else(|| {
                let level = self
                    .levels
                    .get(index)
                    .map_or("<missing level>", String::as_str);
                Error::Data(format!("categorical level {level:?} has no original key").into())
            })
        }))
    }

    pub(crate) fn key_at(&self, slot: usize) -> Option<RawKey> {
        match self.original_keys.as_deref() {
            None => self.get(slot)?.map(RawKey::from),
            Some(crate::data::KeyValues::Strings(values)) => values.get(slot)?.map(RawKey::from),
            Some(crate::data::KeyValues::Raw(values)) => values.get(slot)?.cloned(),
        }
    }

    pub(crate) fn raw_field(&self) -> crate::data::category::RawField {
        crate::data::category::RawField::from_key(Arc::clone(&self.name), self.original_field())
    }

    pub(crate) fn same_level_key(&self, level: &str, other: &Self, other_level: &str) -> bool {
        if self.original_keys.is_none() && other.original_keys.is_none() {
            level == other_level
        } else {
            self.key_for_level(level) == other.key_for_level(other_level)
        }
    }

    pub(crate) fn raw_category(
        &self,
        level: &str,
    ) -> crate::Result<crate::data::category::RawCategory> {
        use crate::data::category::{shared_text, RawCategory};
        let key = self.key_for_level(level).ok_or_else(|| {
            let desc = if crate::formatting::Labels::is_internal_token(level) {
                "<internal key>".to_owned()
            } else {
                format!("{level:?}")
            };
            Error::Render(format!("guide level {desc} has no original category").into())
        })?;
        if matches!(&key, RawKey::String(value) if value == level) {
            RawCategory::new(level)
        } else {
            Ok(RawCategory::from_key(shared_text(level)?, key))
        }
    }
}

impl PartialEq for CategoryValues {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.levels == other.levels
            && self.codes == other.codes
            && self.validity == other.validity
            && self.original_keys == other.original_keys
            && self.field_key == other.field_key
    }
}

impl Eq for CategoryValues {}

/// Named nullable Boolean values.
#[derive(Debug, Clone)]
pub struct BooleanValues {
    name: Arc<str>,
    values: Arc<[bool]>,
    validity: Validity,
    field_key: Option<Arc<(RawKey, Arc<str>)>>,
    source: VectorSource,
}

impl BooleanValues {
    pub(crate) fn with_value_name(mut self, name: &str) -> Self {
        self.name = Arc::from(name);
        self.field_key = None;
        self
    }
    /// Construct complete Boolean values.
    #[must_use]
    pub fn new(name: impl Into<String>, values: impl IntoIterator<Item = bool>) -> Self {
        let values = values.into_iter().collect::<Vec<_>>();
        Self {
            name: Arc::from(name.into()),
            field_key: None,
            source: VectorSource::direct(values.len()),
            values: values.into(),
            validity: Validity::All,
        }
    }

    /// Construct nullable Boolean values.
    #[must_use]
    pub fn nullable(
        name: impl Into<String>,
        values: impl IntoIterator<Item = Option<bool>>,
    ) -> Self {
        let values = values.into_iter().collect::<Vec<_>>();
        let validity =
            Validity::from_flags(&values.iter().map(Option::is_some).collect::<Vec<_>>());
        let values = values
            .into_iter()
            .map(|value| value.unwrap_or(false))
            .collect::<Vec<_>>();
        Self {
            name: Arc::from(name.into()),
            field_key: None,
            source: VectorSource::direct_nullable(
                values.len(),
                !matches!(&validity, Validity::All),
            ),
            values: values.into(),
            validity,
        }
    }

    /// Semantic value name used for diagnostics.
    #[must_use]
    pub fn name(&self) -> &str {
        self.field_key
            .as_deref()
            .map_or(&self.name, |(_, name)| name)
    }

    /// Retain the original Boolean field's author-visible identity.
    #[doc(hidden)]
    #[must_use]
    pub fn with_field_key(mut self, key: RawKey, name: impl Into<String>) -> Self {
        self.field_key = Some(Arc::new((key, Arc::from(name.into()))));
        self
    }

    /// Original field key, if selected from a named source.
    #[doc(hidden)]
    pub fn field_key(&self) -> Option<&RawKey> {
        self.field_key.as_deref().map(|(key, _)| key)
    }

    /// Attach the actual source selection at binding.
    #[doc(hidden)]
    pub fn with_source(self, source: DataSourceInfo) -> crate::Result<Self> {
        self.with_repeated_source(source, 1)
    }

    /// Retain the original row relation for a row-major repeated binding.
    #[doc(hidden)]
    pub fn with_repeated_source(
        mut self,
        source: DataSourceInfo,
        copies: usize,
    ) -> crate::Result<Self> {
        self.source = VectorSource::repeated(source, copies, self.len())?.with_original_validity(
            self.len(),
            self.has_nulls(),
            |slot| self.validity.is_valid(slot),
        )?;
        Ok(self)
    }

    /// Attach a verified logical selection of original source slots.
    #[doc(hidden)]
    pub fn with_source_slots(
        mut self,
        source: DataSourceInfo,
        slots: Vec<usize>,
    ) -> crate::Result<Self> {
        self.source = VectorSource::gathered(source, slots, self.len())?.with_original_validity(
            self.len(),
            self.has_nulls(),
            |slot| self.validity.is_valid(slot),
        )?;
        Ok(self)
    }

    /// Borrow the originally captured source selection.
    #[doc(hidden)]
    pub fn get_source(&self) -> &DataSourceInfo {
        self.source.info()
    }

    pub(crate) fn expand_rows(mut self, copies: usize) -> crate::Result<Self> {
        self.values = repeat_source_values(&self.values, copies)?;
        self.validity = self.validity.expand_rows(self.len(), copies)?;
        Ok(self)
    }

    pub(crate) fn with_row_scope(mut self) -> Self {
        self.source.mark_rows();
        self
    }

    pub(crate) fn vector_source(&self) -> &VectorSource {
        &self.source
    }

    pub(crate) fn has_nulls(&self) -> bool {
        !matches!(self.validity, Validity::All)
    }

    /// Original source row for a logical slot.
    #[doc(hidden)]
    pub fn source_slot(&self, index: usize) -> Option<usize> {
        (index < self.len()).then(|| self.source.slot(index))
    }

    /// Gather by logical slot, retaining validity and the actual column source.
    pub fn select(&self, indices: &[usize]) -> crate::Result<Self> {
        let values = collect_source(indices.iter().map(|&index| {
            self.get(index).ok_or_else(|| {
                Error::Data(format!("Boolean selection index {index} is out of bounds").into())
            })
        }))?;
        let mut selected = Self::nullable(self.name.to_string(), values);
        selected.field_key.clone_from(&self.field_key);
        selected.source = self.source.select(indices)?;
        Ok(selected)
    }

    /// Number of values, including nulls.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether no values are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Read one original Boolean slot; missing is distinct from false.
    #[must_use]
    pub fn get(&self, row: usize) -> Option<Option<bool>> {
        self.values
            .get(row)
            .map(|value| self.validity.is_valid(row).then_some(*value))
    }

    /// Iterate the original Boolean slots.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<bool>> + '_ {
        (0..self.len()).map(|row| self.get(row).expect("in-bounds source slot"))
    }

    /// Query the original validity bit.
    #[must_use]
    pub fn is_valid(&self, row: usize) -> Option<bool> {
        (row < self.len()).then(|| self.validity.is_valid(row))
    }
}

impl PartialEq for BooleanValues {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.values == other.values && self.validity == other.validity
    }
}

impl Eq for BooleanValues {}

/// A resolver may change the display projection, but an aligned panel
/// vector already owns its complete source, validity and observation map.
pub(crate) trait ProjectedValue: crate::data::CapturedValue {
    fn gather(&self, rows: &Arc<crate::data::PanelRows>) -> crate::Result<Self>;
    fn projected(self, source: &VectorSource, field: (RawKey, String)) -> crate::Result<Self>;
}

impl ProjectedValue for SourceRows {
    fn gather(&self, rows: &Arc<crate::data::PanelRows>) -> crate::Result<Self> {
        self.select(&rows.slots)
    }

    fn projected(mut self, source: &VectorSource, _: (RawKey, String)) -> crate::Result<Self> {
        self.source = source.clone();
        Ok(self)
    }
}

macro_rules! panel_values {
    ($($ty:ident),+) => {$(
        impl ProjectedValue for $ty {
            fn gather(&self, rows: &Arc<crate::data::PanelRows>) -> crate::Result<Self> {
                self.project(&rows.slots, rows)
            }

            fn projected(mut self, source: &VectorSource, (key, name): (RawKey, String)) -> crate::Result<Self> {
                self.source = source.clone();
                Ok(self.with_field_key(key, name))
            }
        }

        impl $ty {
            pub(crate) fn bind_panel(&mut self, rows: &Arc<crate::data::PanelRows>) {
                self.source.bind_panel(rows);
            }

            /// Original aligned observation slot, independent of column expansion.
            /// Returns None for an unprojected column or out-of-bounds index.
            pub fn row_slot(&self, index: usize) -> Option<usize> {
                self.source.panel()?.slots.get(index).copied()
            }
        }
    )+};
}

panel_values!(NumericValues, CategoryValues, BooleanValues, TextValues);

macro_rules! project_selected {
    ($($ty:ident),+) => {$(
        impl $ty {
            pub(crate) fn project(
                &self,
                indices: &[usize],
                rows: &Arc<crate::data::PanelRows>,
            ) -> crate::Result<Self> {
                let mut selected = self.select(indices)?;
                selected.bind_panel(rows);
                Ok(selected)
            }
        }
    )+};
}

project_selected!(NumericValues, CategoryValues, BooleanValues);

/// Independent heatmap cell annotations, shown instead of the numeric fill.
///
/// A numeric source is formatted by the cell-value format; a text source is
/// written verbatim and never enters the numeric formatter. Null slots mean
/// "no annotation" and are distinct from an empty text declaration.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum AnnotationValues {
    /// Nullable numeric annotations formatted by the cell-value format.
    Numeric(NumericValues),
    /// Raw text annotations shown exactly as authored.
    Text(crate::data::TextValues),
}

impl AnnotationValues {
    /// The authored source name.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Numeric(values) => values.name(),
            Self::Text(values) => values.name(),
        }
    }
    /// Original source length, including null slots.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Numeric(values) => values.len(),
            Self::Text(values) => values.len(),
        }
    }
    /// Whether the source has zero slots.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl From<NumericValues> for AnnotationValues {
    fn from(values: NumericValues) -> Self {
        Self::Numeric(values)
    }
}

impl From<crate::data::TextValues> for AnnotationValues {
    fn from(values: crate::data::TextValues) -> Self {
        Self::Text(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sparse_example() -> NumericValues {
        let source = DataSourceInfo::direct(vec![8]);
        NumericValues::nullable(
            "reading",
            [
                Some(1.),
                None,
                Some(f64::NAN),
                Some(-0.),
                Some(f64::INFINITY),
                None,
                Some(7.),
                None,
            ],
        )
        .with_source(source)
        .unwrap()
    }

    #[test]
    #[expect(
        clippy::iter_skip_next,
        reason = "explicitly exercises skip on the sparse iterator"
    )]
    fn sparse_selection_preserves_slots_validity_and_iterator_order() {
        let original = sparse_example();
        let mut sparse = original.clone();
        sparse.select_scale_rows(&[6, 2, 4, 2, 3]).unwrap();
        assert_eq!(sparse.len(), 8);
        assert_eq!(sparse.stored_measurements(), 4);
        assert!(sparse.has_nulls());
        assert_eq!(sparse.get(0), Some(None));
        assert_eq!(sparse.get(1), Some(None));
        assert!(sparse.get(2).flatten().unwrap().is_nan());
        assert_eq!(
            sparse.get(3).flatten().unwrap().to_bits(),
            (-0.0_f64).to_bits()
        );
        assert_eq!(sparse.get(4).flatten(), Some(f64::INFINITY));
        assert_eq!(sparse.get(6), Some(Some(7.)));
        assert_eq!(sparse.get(7), Some(None));
        assert_eq!(sparse.get(8), None);
        assert_eq!(sparse.is_valid(0), Some(false));
        assert_eq!(sparse.is_valid(2), Some(true));
        assert_eq!(sparse.is_valid(7), Some(false));
        assert_eq!(sparse.is_valid(8), None);
        assert_eq!(sparse.source_slot(6), Some(6));
        assert_eq!(sparse.source_slot(8), None);

        let values = [
            None,
            None,
            Some(f64::NAN),
            Some(-0.),
            Some(f64::INFINITY),
            None,
            Some(7.),
            None,
        ];
        for (index, expected) in values.into_iter().enumerate() {
            let got = sparse.iter().nth(index).unwrap();
            match (got, expected) {
                (Some(a), Some(b)) => assert_eq!(a.to_bits(), b.to_bits()),
                (None, None) => {}
                other => panic!("slot {index}: {other:?}"),
            }
        }
        assert_eq!(sparse.iter().len(), 8);
        assert_eq!(sparse.iter().count(), 8);
        assert!(sparse.iter().skip(2).next().unwrap().unwrap().is_nan());
        assert_eq!(sparse.iter().skip(6).next(), Some(Some(7.)));
        assert_eq!(sparse.iter().skip(7).next(), Some(None));
        assert_eq!(sparse.iter().skip(8).next(), None);
        assert_eq!(sparse.iter().last(), Some(None));
        assert_eq!(sparse.iter().nth(8), None);
        assert!(original.get(2).flatten().unwrap().is_nan());

        assert!(sparse.select_scale_rows(&[8]).is_err());
    }

    #[test]
    #[expect(
        clippy::iter_skip_next,
        reason = "explicitly exercises skip on gathered and dense iterators"
    )]
    fn sparse_gather_conversion_and_dense_iterators_keep_slots() {
        let mut original = sparse_example();
        original.select_scale_rows(&[2, 4, 6]).unwrap();
        let selected = original.select(&[6, 0, 6, 2]).unwrap();
        assert_eq!(selected.len(), 4);
        assert_eq!(selected.get(0), Some(Some(7.)));
        assert_eq!(selected.get(1), Some(None));
        assert_eq!(selected.get(2), Some(Some(7.)));
        assert!(selected.get(3).flatten().unwrap().is_nan());
        assert_eq!(selected.source_slot(0), Some(6));
        assert_eq!(selected.source_slot(1), Some(0));
        assert_eq!(selected.iter().skip(2).next(), Some(Some(7.)));
        assert!(selected.iter().nth(3).unwrap().unwrap().is_nan());

        let mut nested = original.clone();
        nested.select_scale_rows(&[6, 4, 6]).unwrap();
        assert_eq!(nested.stored_measurements(), 2);
        assert!(nested.iter().eq([
            None,
            None,
            None,
            None,
            Some(f64::INFINITY),
            None,
            Some(7.),
            None,
        ]));

        let mut empty = original.clone();
        empty.select_scale_rows(&[]).unwrap();
        assert_eq!(empty.len(), 8);
        assert_eq!(empty.stored_measurements(), 0);
        assert!(empty.iter().all(|value| value.is_none()));
        assert_eq!(empty.get(0), Some(None));
        assert_eq!(empty.iter().nth(7), Some(None));
        let expanded = empty.expand_rows(2).unwrap();
        assert_eq!(expanded.len(), 16);
        assert_eq!(expanded.stored_measurements(), 0);
        assert!(expanded.iter().all(|value| value.is_none()));

        let repeated = original.clone().expand_rows(2).unwrap();
        assert_eq!(repeated.len(), 16);
        assert_eq!(repeated.stored_measurements(), 6);
        for index in 0..8 {
            let expected = original.get(index).unwrap();
            assert_eq!(repeated.is_valid(index * 2), Some(expected.is_some()));
            assert_eq!(repeated.is_valid(index * 2 + 1), Some(expected.is_some()));
            if let Some(value) = expected {
                assert_eq!(
                    repeated.get(index * 2).flatten().unwrap().to_bits(),
                    value.to_bits()
                );
                assert_eq!(
                    repeated.get(index * 2 + 1).flatten().unwrap().to_bits(),
                    value.to_bits()
                );
            }
        }

        let power = NumericValues::new("power", [0., 100., 0., 1.])
            .unit("mW")
            .unwrap();
        let mut local = power;
        local.select_scale_rows(&[1, 3]).unwrap();
        let dbm = local.converted("dBm").unwrap();
        assert_eq!(dbm.len(), 4);
        assert_eq!(dbm.stored_measurements(), 2);
        assert_eq!(dbm.get(0), Some(None));
        assert!((dbm.get(1).flatten().unwrap() - 20.).abs() < 1e-12);
        assert_eq!(dbm.get(2), Some(None));
        assert!((dbm.get(3).flatten().unwrap()).abs() < 1e-12);
        assert_eq!(dbm.get(4), None);

        let dense = NumericValues::nullable("dense", [Some(1.), None, Some(3.), None, Some(5.)]);
        assert_eq!(dense.iter().len(), 5);
        assert_eq!(dense.iter().nth(1), Some(None));
        assert_eq!(dense.iter().skip(4).next(), Some(Some(5.)));
        assert_eq!(dense.iter().skip(5).next(), None);
        assert_eq!(dense.iter().last(), Some(Some(5.)));
        assert_eq!(dense.iter().count(), 5);
    }
}
