//! Sealed role bindings; caller inputs are snapshotted at the owning operation.

use std::collections::HashSet;
use std::ops::RangeFull;

use polars_core::prelude::{Column, DataFrame, DataType, IntoColumn, Series};

use crate::error::{binding, length, BindingResult};
use crate::{
    data::{AxisValues, DataSourceRef, QuantityValues, SourceRows},
    plots::{BarSpacing, Baseline, GapUnit, MarkWidth, WidthUnit},
    AdapterError, BooleanValues, CategoryValues, NumericValues,
};

pub(crate) mod sealed {
    pub trait Sealed {
        fn projected_units(&self) -> crate::unit_input::ColumnUnits {
            Vec::new()
        }

        fn binding_selector(&self) -> Option<crate::data::BindingSelector> {
            None
        }
        fn projected_origin(&self) -> Option<crate::data::DataSourceInfo> {
            None
        }
        fn direct_fields(&self) -> Option<Vec<crate::data::RawKey>> {
            None
        }
        fn direct_field(&self) -> Option<&str> {
            None
        }
        fn source_names_snapshot(&self) -> Option<Vec<String>> {
            None
        }
        fn native_slots(&self) -> bool {
            false
        }
        fn cell_shape(
            &self,
            _: Option<&polars_core::prelude::DataFrame>,
        ) -> super::BindingResult<Option<(usize, usize)>> {
            Ok(None)
        }
    }
}

impl sealed::Sealed for &str {
    fn binding_selector(&self) -> Option<crate::data::BindingSelector> {
        Some(crate::data::BindingSelector::Key((*self).into()))
    }
}
impl sealed::Sealed for &String {
    fn binding_selector(&self) -> Option<crate::data::BindingSelector> {
        self.as_str().binding_selector()
    }
}
impl sealed::Sealed for &Column {
    fn direct_field(&self) -> Option<&str> {
        Some(self.name().as_str())
    }
}
impl sealed::Sealed for &Series {
    fn direct_field(&self) -> Option<&str> {
        Some(self.name().as_str())
    }
}
impl sealed::Sealed for NumericValues {
    fn native_slots(&self) -> bool {
        true
    }
}
impl sealed::Sealed for CategoryValues {
    fn native_slots(&self) -> bool {
        true
    }
}
impl sealed::Sealed for BooleanValues {
    fn native_slots(&self) -> bool {
        true
    }
}
impl sealed::Sealed for SourceRows {
    fn native_slots(&self) -> bool {
        true
    }
}
impl sealed::Sealed for AxisValues {
    fn native_slots(&self) -> bool {
        true
    }
}
impl sealed::Sealed for RangeFull {
    fn binding_selector(&self) -> Option<crate::data::BindingSelector> {
        Some(crate::data::BindingSelector::All)
    }
}
impl sealed::Sealed for &DataFrame {
    fn direct_fields(&self) -> Option<Vec<crate::data::RawKey>> {
        Some(
            self.columns()
                .iter()
                .map(|column| crate::data::RawKey::from(column.name().as_str()))
                .collect(),
        )
    }
    fn cell_shape(&self, _: Option<&DataFrame>) -> BindingResult<Option<(usize, usize)>> {
        Ok(Some((self.height(), self.width())))
    }
}

impl sealed::Sealed for crate::Color {}

/// Bind a fixed complete Color or a numeric color variable for a native plot.
pub trait ColorSourceInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_color_source(
        self,
        source: Option<&DataFrame>,
        expected: usize,
        reference: Option<&crate::data::DataSourceRef>,
    ) -> BindingResult<crate::scales::ColorSource>;
}

impl<T: NumericInput> ColorSourceInput for T {
    fn bind_color_source(
        self,
        source: Option<&DataFrame>,
        expected: usize,
        reference: Option<&crate::data::DataSourceRef>,
    ) -> BindingResult<crate::scales::ColorSource> {
        let capture = crate::capture::Capture::existing(source, reference);
        let values = capture.bind(self, 1, |input, source| input.bind_numeric(source, "color"))?;
        crate::error::length("color", values.name(), expected, values.len())?;
        Ok(values.into())
    }
}

impl ColorSourceInput for crate::Color {
    fn bind_color_source(
        self,
        _: Option<&DataFrame>,
        _: usize,
        _: Option<&crate::data::DataSourceRef>,
    ) -> BindingResult<crate::scales::ColorSource> {
        Ok(self.into())
    }
}
impl sealed::Sealed for crate::scales::ColorSource {}
impl ColorSourceInput for crate::scales::ColorSource {
    fn bind_color_source(
        self,
        _: Option<&DataFrame>,
        expected: usize,
        _: Option<&crate::data::DataSourceRef>,
    ) -> BindingResult<crate::scales::ColorSource> {
        match &self {
            crate::scales::ColorSource::Numeric(values) => {
                crate::error::length("color", values.name(), expected, values.len())?;
            }
            crate::scales::ColorSource::Fixed(_) => {}
            _ => return Err(binding("color", "unsupported native color source")),
        }
        Ok(self)
    }
}

pub(crate) fn lookup<'a>(
    source: Option<&'a DataFrame>,
    name: &str,
    role: &'static str,
) -> BindingResult<&'a Column> {
    source
        .ok_or_else(|| AdapterError::MissingSource {
            name: name.into(),
            role,
        })?
        .column(name)
        .map_err(|source| AdapterError::Lookup {
            name: name.into(),
            role,
            source,
        })
}

fn context(error: AdapterError, role: &'static str) -> AdapterError {
    match error {
        AdapterError::UnsupportedDtype { name, dtype, .. } => AdapterError::UnsupportedDtype {
            name,
            dtype,
            channel: role,
        },
        other => other,
    }
}

/// A foreign field or borrowed column, resolved only in the owning operation.
pub trait ColumnInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_column(self, source: Option<&DataFrame>, role: &'static str) -> BindingResult<Column>;
}
impl ColumnInput for &Column {
    fn bind_column(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<Column> {
        Ok(self.clone())
    }
}
impl ColumnInput for &Series {
    fn bind_column(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<Column> {
        Ok(self.clone().into_column())
    }
}
impl ColumnInput for &str {
    fn bind_column(self, source: Option<&DataFrame>, role: &'static str) -> BindingResult<Column> {
        Ok(lookup(source, self, role)?.clone())
    }
}
impl ColumnInput for &String {
    fn bind_column(self, source: Option<&DataFrame>, role: &'static str) -> BindingResult<Column> {
        self.as_str().bind_column(source, role)
    }
}

fn repeat_numeric(column: &Column, copies: usize) -> BindingResult<NumericValues> {
    let original = crate::numeric::values(column)?;
    let len = original
        .len()
        .checked_mul(copies)
        .ok_or_else(|| crate::error::binding("expansion", "slot count exceeds usize"))?;
    let mut values = crate::snapshot::allocate(len, "numeric expansion")?;
    values.extend(
        original
            .into_iter()
            .flat_map(|value| std::iter::repeat_n(value, copies)),
    );
    Ok(NumericValues::nullable(column.name().as_str(), values))
}
fn repeat_category(column: &Column, copies: usize) -> BindingResult<CategoryValues> {
    let original = crate::category::values(column)?;
    let len = original
        .len()
        .checked_mul(copies)
        .ok_or_else(|| crate::error::binding("expansion", "slot count exceeds usize"))?;
    let mut values = crate::snapshot::allocate(len, "category expansion")?;
    values.extend(
        original
            .into_iter()
            .flat_map(|value| std::iter::repeat_n(value, copies)),
    );
    Ok(CategoryValues::nullable(column.name().as_str(), values)?)
}

macro_rules! role_input {
    ($trait:ident, $method:ident, $repeated:ident, $repeat:path, $value:ty, $convert:path, $doc:literal) => {
        #[doc = $doc]
        /// This protocol is sealed; callers pass supported values without importing it.
        pub trait $trait: sealed::Sealed + Sized {
            #[doc(hidden)]
            fn $method(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
            ) -> BindingResult<$value>;
            #[doc(hidden)]
            fn $repeated(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
                copies: usize,
            ) -> BindingResult<$value>;
        }
        impl $trait for &Column {
            fn $method(self, _: Option<&DataFrame>, role: &'static str) -> BindingResult<$value> {
                $convert(self).map_err(|error| context(error, role))
            }
            fn $repeated(
                self,
                _: Option<&DataFrame>,
                role: &'static str,
                copies: usize,
            ) -> BindingResult<$value> {
                $repeat(self, copies).map_err(|error| context(error, role))
            }
        }
        impl $trait for &Series {
            fn $method(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
            ) -> BindingResult<$value> {
                (&self.clone().into_column()).$method(source, role)
            }
            fn $repeated(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
                copies: usize,
            ) -> BindingResult<$value> {
                (&self.clone().into_column()).$repeated(source, role, copies)
            }
        }
        impl $trait for &str {
            fn $method(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
            ) -> BindingResult<$value> {
                lookup(source, self, role)?.$method(source, role)
            }
            fn $repeated(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
                copies: usize,
            ) -> BindingResult<$value> {
                lookup(source, self, role)?.$repeated(source, role, copies)
            }
        }
        impl $trait for &String {
            fn $method(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
            ) -> BindingResult<$value> {
                self.as_str().$method(source, role)
            }
            fn $repeated(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
                copies: usize,
            ) -> BindingResult<$value> {
                self.as_str().$repeated(source, role, copies)
            }
        }
        impl $trait for $value {
            fn $method(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<$value> {
                Ok(self)
            }
            fn $repeated(
                self,
                _: Option<&DataFrame>,
                _: &'static str,
                _: usize,
            ) -> BindingResult<$value> {
                Ok(self)
            }
        }
    };
}

role_input!(
    NumericInput,
    bind_numeric,
    bind_numeric_repeated,
    repeat_numeric,
    NumericValues,
    crate::numeric::numeric,
    "A numeric field, borrowed Polars variable or owned native numeric value."
);
role_input!(
    CategoryInput,
    bind_category,
    bind_category_repeated,
    repeat_category,
    CategoryValues,
    crate::category::categories,
    "A categorical field, borrowed Polars variable or owned native category value."
);
role_input!(
    BooleanInput,
    bind_boolean,
    bind_boolean_repeated,
    repeat_boolean,
    BooleanValues,
    crate::boolean::booleans,
    "A Boolean field, borrowed Polars variable or owned native Boolean value."
);
role_input!(
    SourceRowsInput,
    bind_source_rows,
    bind_source_rows_repeated,
    repeat_source_rows,
    SourceRows,
    crate::provenance::source_rows,
    "Exact integer source IDs from a field, borrowed Polars variable or native IDs."
);

fn repeat_boolean(column: &Column, copies: usize) -> BindingResult<BooleanValues> {
    let values = crate::boolean::values(column)?;
    let len = values
        .len()
        .checked_mul(copies)
        .ok_or_else(|| binding("Boolean expansion", "slot count exceeds usize"))?;
    let mut expanded = crate::snapshot::allocate(len, "Boolean expansion")?;
    expanded.extend(
        values
            .into_iter()
            .flat_map(|value| std::iter::repeat_n(value, copies)),
    );
    Ok(BooleanValues::nullable(column.name().as_str(), expanded))
}
fn repeat_source_rows(column: &Column, copies: usize) -> BindingResult<SourceRows> {
    if copies != 1 {
        return Err(binding(
            "source rows",
            "provide unique per-cell IDs, not repeated row IDs",
        ));
    }
    crate::provenance::source_rows(column)
}

pub(crate) type SeriesBinding = (NumericValues, Option<(usize, Vec<String>, bool)>);

pub(crate) type AxisSeriesBinding = (AxisValues, Option<(usize, Vec<String>, bool)>);

/// One axis variable (numeric, temporal, or categorical/raw-key) or an explicit
/// ordered many-variable numeric collection.
pub trait AxisSeriesInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_axis_series(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
    ) -> BindingResult<AxisSeriesBinding>;
}

macro_rules! single_axis_series {
    ($($ty:ty),+ $(,)?) => {$(
        impl AxisSeriesInput for $ty {
            fn bind_axis_series(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
            ) -> BindingResult<AxisSeriesBinding> {
                Ok((self.bind_axis(source, role)?, None))
            }
        }
    )+};
}
single_axis_series!(
    &str,
    &String,
    &Column,
    &Series,
    AxisValues,
    NumericValues,
    CategoryValues,
    crate::data::RawKeyValues,
    lichtung_plot::data::DateValues,
    lichtung_plot::data::TimeValues,
    lichtung_plot::data::DurationValues,
);
impl<T: ColumnsInput> AxisSeriesInput for T {
    fn bind_axis_series(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
    ) -> BindingResult<AxisSeriesBinding> {
        let local = self.local_identities();
        let (values, shape) = multiple(&self.bind_columns(source)?, local, role)?;
        Ok((AxisValues::Numeric(values), shape))
    }
}

/// One numeric variable or an explicit ordered many-variable collection.
pub trait NumericSeriesInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_series(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
    ) -> BindingResult<SeriesBinding>;
}
macro_rules! single_series {
    ($($ty:ty),+) => {$ (
        impl NumericSeriesInput for $ty {
            fn bind_series(self, source: Option<&DataFrame>, role: &'static str) -> BindingResult<SeriesBinding> {
                Ok((self.bind_numeric(source, role)?, None))
            }
        }
    )+};
}
single_series!(&str, &String, &Column, &Series, NumericValues);

pub(crate) fn multiple(
    columns: &[Column],
    local: bool,
    role: &'static str,
) -> BindingResult<SeriesBinding> {
    let rows = columns[0].len();
    let cells = rows
        .checked_mul(columns.len())
        .ok_or_else(|| binding(role, "slot count exceeds usize"))?;
    let mut payloads = crate::snapshot::allocate(columns.len(), role)?;
    for column in columns {
        crate::error::length(role, column.name().as_str(), rows, column.len())?;
        payloads.push(crate::numeric::values(column).map_err(|error| context(error, role))?);
    }
    let mut values = crate::snapshot::allocate(cells, role)?;
    for row in 0..rows {
        for column in &payloads {
            values.push(column[row]);
        }
    }
    let labels = columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            if local && column.name().is_empty() {
                format!("Column {}", index + 1)
            } else {
                column.name().to_string()
            }
        })
        .collect();
    Ok((
        NumericValues::nullable(role, values),
        Some((rows, labels, local)),
    ))
}
impl<T: ColumnsInput> NumericSeriesInput for T {
    fn bind_series(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
    ) -> BindingResult<SeriesBinding> {
        let local = self.local_identities();
        multiple(&self.bind_columns(source)?, local, role)
    }
}

pub(crate) fn boolean_cells(columns: &[Column]) -> BindingResult<BooleanValues> {
    let rows = columns[0].len();
    let cells = rows
        .checked_mul(columns.len())
        .ok_or_else(|| binding("highlights", "cell count exceeds usize"))?;
    let mut payloads = crate::snapshot::allocate(columns.len(), "highlights")?;
    for column in columns {
        crate::error::length("highlights", column.name().as_str(), rows, column.len())?;
        payloads.push(crate::boolean::values(column)?);
    }
    let mut values = crate::snapshot::allocate(cells, "highlights")?;
    for row in 0..rows {
        for column in &payloads {
            values.push(column[row]);
        }
    }
    Ok(BooleanValues::nullable("Highlights", values))
}
pub(crate) fn source_cells(columns: &[Column]) -> BindingResult<SourceRows> {
    let rows = columns[0].len();
    let cells = rows
        .checked_mul(columns.len())
        .ok_or_else(|| binding("source rows", "cell count exceeds usize"))?;
    let mut payloads = crate::snapshot::allocate(columns.len(), "source rows")?;
    for column in columns {
        crate::error::length("source rows", column.name().as_str(), rows, column.len())?;
        payloads.push(crate::provenance::ids(column)?);
    }
    let mut values = crate::snapshot::allocate(cells, "source rows")?;
    for row in 0..rows {
        for column in &payloads {
            values.push(column[row]);
        }
    }
    Ok(SourceRows::new(values)?)
}
macro_rules! cell_inputs {
    ($ty:ty) => {
        impl BooleanInput for $ty {
            fn bind_boolean(
                self,
                source: Option<&DataFrame>,
                _: &'static str,
            ) -> BindingResult<BooleanValues> {
                boolean_cells(&self.bind_columns(source)?)
            }
            fn bind_boolean_repeated(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
                _: usize,
            ) -> BindingResult<BooleanValues> {
                self.bind_boolean(source, role)
            }
        }
        impl SourceRowsInput for $ty {
            fn bind_source_rows(
                self,
                source: Option<&DataFrame>,
                _: &'static str,
            ) -> BindingResult<SourceRows> {
                source_cells(&self.bind_columns(source)?)
            }
            fn bind_source_rows_repeated(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
                _: usize,
            ) -> BindingResult<SourceRows> {
                self.bind_source_rows(source, role)
            }
        }
    };
}
cell_inputs!(&[&str]);
cell_inputs!(&[&Column]);
cell_inputs!(&[&Series]);
cell_inputs!(&DataFrame);
macro_rules! cell_arrays {
    ($ty:ty) => {
        impl<const N: usize> BooleanInput for [$ty; N] {
            fn bind_boolean(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
            ) -> BindingResult<BooleanValues> {
                self.as_slice().bind_boolean(source, role)
            }
            fn bind_boolean_repeated(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
                _: usize,
            ) -> BindingResult<BooleanValues> {
                self.bind_boolean(source, role)
            }
        }
        impl<const N: usize> SourceRowsInput for [$ty; N] {
            fn bind_source_rows(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
            ) -> BindingResult<SourceRows> {
                self.as_slice().bind_source_rows(source, role)
            }
            fn bind_source_rows_repeated(
                self,
                source: Option<&DataFrame>,
                role: &'static str,
                _: usize,
            ) -> BindingResult<SourceRows> {
                self.bind_source_rows(source, role)
            }
        }
    };
}
cell_arrays!(&str);
cell_arrays!(&Column);
cell_arrays!(&Series);

/// Sealed discrete group/hue key role: exact string/Categorical/Enum, integer,
/// finite float, Boolean, or native discrete key values. Physical-unit numeric
/// values are rejected.
pub trait DiscreteKeyInput: sealed::Sealed + Sized {
    #[doc(hidden)]
    fn bind_discrete_key(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
    ) -> BindingResult<CategoryValues> {
        self.bind_discrete_key_repeated(source, role, 1)
    }
    #[doc(hidden)]
    fn bind_discrete_key_repeated(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<CategoryValues>;
}

fn discrete_key_column(
    column: &Column,
    role: &'static str,
    copies: usize,
) -> BindingResult<CategoryValues> {
    use crate::data::CapturedValue;
    let dtype = column.dtype();
    if matches!(
        dtype,
        DataType::String | DataType::Categorical(..) | DataType::Enum(..) | DataType::Null
    ) {
        let result = if copies == 1 {
            crate::category::categories(column)
        } else {
            repeat_category(column, copies)
        };
        return result.map_err(|error| context(error, role));
    }
    if dtype.is_integer() || *dtype == DataType::Boolean || dtype.is_primitive_numeric() {
        let raw = crate::recipe_input::primitive_keys(column)?;
        raw.validate_discrete_keys(role)?;
        let raw = if copies > 1 {
            raw.repeat_rows(copies)
                .map_err(|error| binding(role, error.to_string()))?
        } else {
            raw
        };
        return Ok(raw.to_categories()?);
    }
    Err(crate::error::unsupported(column, role))
}

impl DiscreteKeyInput for &Column {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&DataFrame>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<CategoryValues> {
        discrete_key_column(self, role, copies)
    }
}

impl DiscreteKeyInput for &Series {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&DataFrame>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<CategoryValues> {
        discrete_key_column(&self.clone().into_column(), role, copies)
    }
}

impl DiscreteKeyInput for &str {
    fn bind_discrete_key_repeated(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<CategoryValues> {
        discrete_key_column(lookup(source, self, role)?, role, copies)
    }
}

impl DiscreteKeyInput for &String {
    fn bind_discrete_key_repeated(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<CategoryValues> {
        self.as_str()
            .bind_discrete_key_repeated(source, role, copies)
    }
}

impl DiscreteKeyInput for CategoryValues {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&DataFrame>,
        role: &'static str,
        _: usize,
    ) -> BindingResult<CategoryValues> {
        self.validate_discrete_keys(role)?;
        Ok(self)
    }
}

impl DiscreteKeyInput for crate::data::RawKeyValues {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&DataFrame>,
        role: &'static str,
        _: usize,
    ) -> BindingResult<CategoryValues> {
        self.validate_discrete_keys(role)?;
        Ok(self.to_categories()?)
    }
}

impl DiscreteKeyInput for NumericValues {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&DataFrame>,
        role: &'static str,
        _: usize,
    ) -> BindingResult<CategoryValues> {
        Ok(CategoryValues::from_numeric_keys(&self, role)?)
    }
}

impl DiscreteKeyInput for crate::data::IntegerValues {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<CategoryValues> {
        Ok(CategoryValues::from_integer_keys(&self)?)
    }
}

impl DiscreteKeyInput for BooleanValues {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<CategoryValues> {
        Ok(CategoryValues::from_boolean_keys(&self)?)
    }
}

/// A numeric or categorical trajectory coordinate, inferred only from admitted dtypes.
/// Use the explicit numeric/categorical-x constructors for an ambiguous Null dtype.
pub trait AxisInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_axis(self, source: Option<&DataFrame>, role: &'static str)
        -> BindingResult<AxisValues>;
    #[doc(hidden)]
    fn bind_axis_repeated(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<AxisValues>
    where
        Self: Sized,
    {
        self.bind_axis(source, role)?
            .repeat_rows(copies)
            .map_err(|error| binding(role, error.to_string()))
    }
    /// Preserve original keys on a grouping axis. When `keys_only` is false,
    /// primitive floats can also serve as physical positions.
    fn bind_key_axis(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        _keys_only: bool,
    ) -> BindingResult<AxisValues>
    where
        Self: Sized,
    {
        self.bind_axis(source, role)
    }
}

fn key_column_axis(
    column: &Column,
    source: Option<&DataFrame>,
    role: &'static str,
    keys_only: bool,
) -> BindingResult<AxisValues> {
    let dtype = column.dtype();
    if dtype.is_integer()
        || *dtype == DataType::Boolean
        || (keys_only && dtype.is_primitive_numeric())
    {
        return Ok(AxisValues::Keys(crate::recipe_input::primitive_keys(
            column,
        )?));
    }
    column.bind_axis(source, role)
}

impl AxisInput for &Column {
    fn bind_axis(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
    ) -> BindingResult<AxisValues> {
        match self.dtype() {
            DataType::String | DataType::Categorical(..) | DataType::Enum(..) => {
                self.bind_category(source, role).map(AxisValues::Category)
            }
            DataType::Date => bind_polars_date(self, role).map(AxisValues::Date),
            DataType::Datetime(unit, tz) => {
                bind_polars_datetime(self, *unit, tz.as_ref().map(|z| z.as_str()), role)
                    .map(AxisValues::Instant)
            }
            DataType::Duration(unit) => {
                bind_polars_duration(self, *unit, role).map(AxisValues::Duration)
            }
            DataType::Null => Err(binding(
                role,
                "Null dtype is ambiguous; use an explicit numeric-x or categorical-x constructor",
            )),
            _ => self.bind_numeric(source, role).map(AxisValues::Numeric),
        }
    }
    fn bind_key_axis(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        keys_only: bool,
    ) -> BindingResult<AxisValues> {
        key_column_axis(self, source, role, keys_only)
    }
}
impl AxisInput for &Series {
    fn bind_axis(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
    ) -> BindingResult<AxisValues> {
        (&self.clone().into_column()).bind_axis(source, role)
    }
    fn bind_key_axis(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        keys_only: bool,
    ) -> BindingResult<AxisValues> {
        key_column_axis(&self.clone().into_column(), source, role, keys_only)
    }
}
impl AxisInput for &str {
    fn bind_axis(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
    ) -> BindingResult<AxisValues> {
        lookup(source, self, role)?.bind_axis(source, role)
    }
    fn bind_key_axis(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        keys_only: bool,
    ) -> BindingResult<AxisValues> {
        key_column_axis(lookup(source, self, role)?, source, role, keys_only)
    }
}
impl AxisInput for &String {
    fn bind_axis(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
    ) -> BindingResult<AxisValues> {
        self.as_str().bind_axis(source, role)
    }
    fn bind_key_axis(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        keys_only: bool,
    ) -> BindingResult<AxisValues> {
        self.as_str().bind_key_axis(source, role, keys_only)
    }
}
impl AxisInput for AxisValues {
    fn bind_axis(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(self)
    }
    fn bind_axis_repeated(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<AxisValues> {
        Ok(self)
    }
}
impl AxisInput for NumericValues {
    fn bind_axis(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Numeric(self))
    }
    fn bind_axis_repeated(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<AxisValues> {
        Ok(AxisValues::Numeric(self))
    }
}
impl AxisInput for CategoryValues {
    fn bind_axis(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Category(self))
    }
    fn bind_axis_repeated(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<AxisValues> {
        Ok(AxisValues::Category(self))
    }
}
impl AxisInput for crate::data::RawKeyValues {
    fn bind_axis(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Keys(self))
    }
}
impl sealed::Sealed for lichtung_plot::data::RawKeyValues {
    fn native_slots(&self) -> bool {
        true
    }
}
impl sealed::Sealed for lichtung_plot::data::DateValues {
    fn native_slots(&self) -> bool {
        true
    }
}
impl AxisInput for lichtung_plot::data::DateValues {
    fn bind_axis(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Date(self))
    }
    fn bind_axis_repeated(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<AxisValues> {
        Ok(AxisValues::Date(self))
    }
}
impl sealed::Sealed for lichtung_plot::data::TimeValues {
    fn native_slots(&self) -> bool {
        true
    }
}
impl AxisInput for lichtung_plot::data::TimeValues {
    fn bind_axis(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Instant(self))
    }
    fn bind_axis_repeated(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<AxisValues> {
        Ok(AxisValues::Instant(self))
    }
}
impl sealed::Sealed for lichtung_plot::data::DurationValues {
    fn native_slots(&self) -> bool {
        true
    }
}
impl AxisInput for lichtung_plot::data::DurationValues {
    fn bind_axis(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Duration(self))
    }
    fn bind_axis_repeated(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<AxisValues> {
        Ok(AxisValues::Duration(self))
    }
}

pub(crate) fn bind_polars_date(
    column: &Column,
    role: &'static str,
) -> BindingResult<lichtung_plot::data::DateValues> {
    let chunked = column
        .date()
        .map_err(|error| binding(role, error.to_string()))?;
    let mut out = Vec::with_capacity(chunked.len());
    for (index, value) in chunked.physical().iter().enumerate() {
        let date = value
            .map(|days| {
                lichtung_plot::data::Date::from_days_since_epoch(i64::from(days))
                    .map_err(|error| binding(role, format!("row {index}: {error}")))
            })
            .transpose()?;
        out.push(date);
    }
    lichtung_plot::data::DateValues::nullable(column.name().as_str(), out)
        .map_err(|error| binding(role, error.to_string()))
}

pub(crate) fn parse_polars_tz(
    raw: &str,
    role: &'static str,
) -> BindingResult<lichtung_plot::data::TimeZone> {
    if raw == "UTC" || raw == "Etc/UTC" {
        return Ok(lichtung_plot::data::TimeZone::Iana(raw.to_owned()));
    }
    if let Some(rest) = raw.strip_prefix('+').or_else(|| raw.strip_prefix('-')) {
        let sign = if raw.starts_with('-') { -1 } else { 1 };
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() == 2 || parts.len() == 3 {
            if let (Ok(h), Ok(m)) = (parts[0].parse::<i32>(), parts[1].parse::<i32>()) {
                let s = if parts.len() == 3 {
                    parts[2].parse::<i32>().unwrap_or(-1)
                } else {
                    0
                };
                if (0..24).contains(&h) && (0..60).contains(&m) && (0..60).contains(&s) {
                    return lichtung_plot::data::TimeZone::fixed_offset(
                        sign * (h * 3600 + m * 60 + s),
                    )
                    .map_err(|error| binding(role, error.to_string()));
                }
            }
        }
    }
    lichtung_plot::data::TimeZone::iana(raw).map_err(|error| binding(role, error.to_string()))
}

pub(crate) fn bind_polars_datetime(
    column: &Column,
    unit: polars_core::prelude::TimeUnit,
    tz: Option<&str>,
    role: &'static str,
) -> BindingResult<lichtung_plot::data::TimeValues> {
    let Some(tz_name) = tz else {
        return Err(binding(
            role,
            format!(
                "column {:?} has naive Datetime dtype without a timezone; supply an explicit timezone via TimeValues::local or use a timezone-aware Polars Datetime",
                column.name()
            ),
        ));
    };
    let zone = parse_polars_tz(tz_name, role)?;
    let multiplier: i128 = match unit {
        polars_core::prelude::TimeUnit::Nanoseconds => 1,
        polars_core::prelude::TimeUnit::Microseconds => 1_000,
        polars_core::prelude::TimeUnit::Milliseconds => 1_000_000,
    };
    let chunked = column
        .datetime()
        .map_err(|error| binding(role, error.to_string()))?;
    let mut out = Vec::with_capacity(chunked.len());
    for (index, value) in chunked.physical().iter().enumerate() {
        let instant = value
            .map(|raw| {
                let ns = i128::from(raw)
                    .checked_mul(multiplier)
                    .ok_or_else(|| binding(role, format!("row {index}: timestamp overflow")))?;
                lichtung_plot::data::Timestamp::from_unix_ns(ns)
                    .and_then(|ts| ts.with_zone(Some(zone.clone())))
                    .map_err(|error| binding(role, format!("row {index}: {error}")))
            })
            .transpose()?;
        out.push(instant);
    }
    lichtung_plot::data::TimeValues::nullable(column.name().as_str(), out)
        .map_err(|error| binding(role, error.to_string()))
}

pub(crate) fn bind_polars_duration(
    column: &Column,
    unit: polars_core::prelude::TimeUnit,
    role: &'static str,
) -> BindingResult<lichtung_plot::data::DurationValues> {
    let (native_unit, multiplier) = match unit {
        polars_core::prelude::TimeUnit::Nanoseconds => {
            (lichtung_plot::data::DurationUnit::Nanosecond, 1_i128)
        }
        polars_core::prelude::TimeUnit::Microseconds => {
            (lichtung_plot::data::DurationUnit::Microsecond, 1_000_i128)
        }
        polars_core::prelude::TimeUnit::Milliseconds => (
            lichtung_plot::data::DurationUnit::Millisecond,
            1_000_000_i128,
        ),
    };
    let chunked = column
        .duration()
        .map_err(|error| binding(role, error.to_string()))?;
    let mut out = Vec::with_capacity(chunked.len());
    for (index, value) in chunked.physical().iter().enumerate() {
        let duration = value
            .map(|raw| {
                i128::from(raw)
                    .checked_mul(multiplier)
                    .map(lichtung_plot::data::Duration::from_nanos)
                    .ok_or_else(|| binding(role, format!("row {index}: duration overflow")))
            })
            .transpose()?;
        out.push(duration);
    }
    lichtung_plot::data::DurationValues::nullable(column.name().as_str(), native_unit, out)
        .map_err(|error| binding(role, error.to_string()))
}

/// Axis rows, lazy field names, or already bound direct columns.
pub(crate) type ResolvedColumns = (usize, Vec<String>, Option<Vec<Column>>);

/// Ordered columns for a rectangular heatmap or scatter matrix.
/// Names select exact fields; `..` selects all logical fields, not only numeric ones.
pub trait ColumnsInput: sealed::Sealed {
    #[doc(hidden)]
    fn local_identities(&self) -> bool {
        false
    }
    #[doc(hidden)]
    fn bind_columns(self, source: Option<&DataFrame>) -> BindingResult<Vec<Column>>;
    #[doc(hidden)]
    fn resolve_columns(self, source: Option<&DataFrame>) -> BindingResult<ResolvedColumns>
    where
        Self: Sized,
    {
        let columns = self.bind_columns(source)?;
        let rows = columns.first().map_or(0, Column::len);
        Ok((rows, Vec::new(), Some(columns)))
    }
}

fn resolve_selected(
    source: Option<&DataFrame>,
    names: &[&str],
) -> BindingResult<(usize, Vec<String>)> {
    let mut seen = HashSet::new();
    seen.try_reserve(names.len())
        .map_err(|source| AdapterError::Allocation {
            name: "selected columns".into(),
            channel: "selection identities",
            source,
        })?;
    let mut selected = crate::snapshot::allocate(names.len(), "selected columns")?;
    for &name in names {
        if !seen.insert(name) {
            return Err(binding(
                "selected columns",
                format!("duplicate field {name:?}"),
            ));
        }
        lookup(source, name, "selected columns")?;
        selected.push(name.to_owned());
    }
    if selected.is_empty() {
        return Err(binding("selected columns", "select at least one variable"));
    }
    let rows = source
        .ok_or_else(|| binding("selected columns", "missing DataFrame"))?
        .height();
    Ok((rows, selected))
}

fn selected(source: Option<&DataFrame>, names: &[&str]) -> BindingResult<Vec<Column>> {
    let (_, names) = resolve_selected(source, names)?;
    let mut columns = crate::snapshot::allocate(names.len(), "selected columns")?;
    for name in &names {
        columns.push(lookup(source, name, "selected columns")?.clone());
    }
    Ok(columns)
}

impl sealed::Sealed for &[&str] {
    fn binding_selector(&self) -> Option<crate::data::BindingSelector> {
        Some(crate::data::BindingSelector::Keys(
            self.iter()
                .map(|name| crate::data::RawKey::from(*name))
                .collect(),
        ))
    }
    fn cell_shape(&self, source: Option<&DataFrame>) -> BindingResult<Option<(usize, usize)>> {
        columns_shape(&self.bind_columns(source)?)
    }
}
impl ColumnsInput for &[&str] {
    fn bind_columns(self, source: Option<&DataFrame>) -> BindingResult<Vec<Column>> {
        selected(source, self)
    }
    fn resolve_columns(self, source: Option<&DataFrame>) -> BindingResult<ResolvedColumns> {
        let (rows, names) = resolve_selected(source, self)?;
        Ok((rows, names, None))
    }
}
impl<const N: usize> sealed::Sealed for [&str; N] {
    fn binding_selector(&self) -> Option<crate::data::BindingSelector> {
        self.as_slice().binding_selector()
    }
    fn cell_shape(&self, source: Option<&DataFrame>) -> BindingResult<Option<(usize, usize)>> {
        self.as_slice().cell_shape(source)
    }
}
impl<const N: usize> ColumnsInput for [&str; N] {
    fn bind_columns(self, source: Option<&DataFrame>) -> BindingResult<Vec<Column>> {
        selected(source, &self)
    }
    fn resolve_columns(self, source: Option<&DataFrame>) -> BindingResult<ResolvedColumns> {
        self.as_slice().resolve_columns(source)
    }
}
impl ColumnsInput for RangeFull {
    fn bind_columns(self, source: Option<&DataFrame>) -> BindingResult<Vec<Column>> {
        let frame = source.ok_or_else(|| {
            binding(
                "selected columns",
                "all fields require a DataFrame lookup context",
            )
        })?;
        selected(
            source,
            &frame
                .columns()
                .iter()
                .map(|column| column.name().as_str())
                .collect::<Vec<_>>(),
        )
    }
    fn resolve_columns(self, source: Option<&DataFrame>) -> BindingResult<ResolvedColumns> {
        let frame = source.ok_or_else(|| {
            binding(
                "selected columns",
                "all fields require a DataFrame lookup context",
            )
        })?;
        let raw = frame
            .columns()
            .iter()
            .map(|column| column.name().as_str())
            .collect::<Vec<_>>();
        let (rows, names) = resolve_selected(source, &raw)?;
        Ok((rows, names, None))
    }
}
pub(crate) struct NumericColumns;

impl sealed::Sealed for NumericColumns {
    fn binding_selector(&self) -> Option<crate::data::BindingSelector> {
        Some(crate::data::BindingSelector::NumericOnly)
    }
}

impl ColumnsInput for NumericColumns {
    fn bind_columns(self, source: Option<&DataFrame>) -> BindingResult<Vec<Column>> {
        let frame = source.ok_or_else(|| binding("numeric discovery", "missing DataFrame"))?;
        selected(source, &crate::frontend::numeric_names(frame))
    }
    fn resolve_columns(self, source: Option<&DataFrame>) -> BindingResult<ResolvedColumns> {
        let frame = source.ok_or_else(|| binding("numeric discovery", "missing DataFrame"))?;
        let raw = crate::frontend::numeric_names(frame);
        let (rows, names) = resolve_selected(source, &raw)?;
        Ok((rows, names, None))
    }
}

impl ColumnsInput for &DataFrame {
    fn bind_columns(self, _: Option<&DataFrame>) -> BindingResult<Vec<Column>> {
        (..).bind_columns(Some(self))
    }
}

macro_rules! direct_columns {
    ($ty:ty, $convert:expr) => {
        impl sealed::Sealed for &[$ty] {
            fn direct_fields(&self) -> Option<Vec<crate::data::RawKey>> {
                Some(
                    self.iter()
                        .map(|column| crate::data::RawKey::from(column.name().as_str()))
                        .collect(),
                )
            }
            fn cell_shape(
                &self,
                source: Option<&DataFrame>,
            ) -> BindingResult<Option<(usize, usize)>> {
                columns_shape(&self.bind_columns(source)?)
            }
        }
        impl ColumnsInput for &[$ty] {
            fn local_identities(&self) -> bool {
                true
            }
            fn bind_columns(self, _: Option<&DataFrame>) -> BindingResult<Vec<Column>> {
                if self.is_empty() {
                    return Err(binding("selected columns", "select at least one variable"));
                }
                let mut columns = crate::snapshot::allocate(self.len(), "direct columns")?;
                columns.extend(self.iter().map($convert));
                Ok(columns)
            }
        }
        impl<const N: usize> sealed::Sealed for [$ty; N] {
            fn direct_fields(&self) -> Option<Vec<crate::data::RawKey>> {
                self.as_slice().direct_fields()
            }
            fn cell_shape(
                &self,
                source: Option<&DataFrame>,
            ) -> BindingResult<Option<(usize, usize)>> {
                self.as_slice().cell_shape(source)
            }
        }
        impl<const N: usize> ColumnsInput for [$ty; N] {
            fn local_identities(&self) -> bool {
                true
            }
            fn bind_columns(self, source: Option<&DataFrame>) -> BindingResult<Vec<Column>> {
                self.as_slice().bind_columns(source)
            }
        }
    };
}
direct_columns!(&Column, |column: &&Column| (*column).clone());
direct_columns!(&Series, |series: &&Series| (*series).clone().into_column());

pub(crate) fn columns_shape(columns: &[Column]) -> BindingResult<Option<(usize, usize)>> {
    let rows = columns[0].len();
    for column in columns {
        crate::error::length("cell grid", column.name().as_str(), rows, column.len())?;
    }
    Ok(Some((rows, columns.len())))
}

/// Numbers or literal strings aligned with a heatmap's records or grid.
pub trait AnnotationInput: sealed::Sealed + Sized {
    #[doc(hidden)]
    fn bind_annotations(self, source: Option<&DataFrame>) -> BindingResult<AxisValues>;
}

impl<I: AxisInput> AnnotationInput for I {
    fn bind_annotations(self, source: Option<&DataFrame>) -> BindingResult<AxisValues> {
        self.bind_axis(source, "annotation_values")
    }
}

impl AnnotationInput for &DataFrame {
    fn bind_annotations(self, _: Option<&DataFrame>) -> BindingResult<AxisValues> {
        annotation_grid(self.columns())
    }
}
impl<const N: usize> AnnotationInput for [&str; N] {
    fn bind_annotations(self, source: Option<&DataFrame>) -> BindingResult<AxisValues> {
        annotation_grid(&self.bind_columns(source)?)
    }
}
impl AnnotationInput for &[&str] {
    fn bind_annotations(self, source: Option<&DataFrame>) -> BindingResult<AxisValues> {
        annotation_grid(&self.bind_columns(source)?)
    }
}

fn annotation_grid(columns: &[Column]) -> BindingResult<AxisValues> {
    const ROLE: &str = "annotation_values";
    let rows = columns
        .first()
        .ok_or_else(|| binding(ROLE, "empty annotation grid"))?
        .len();
    let text = columns.iter().any(|c| {
        matches!(
            c.dtype(),
            DataType::String | DataType::Categorical(..) | DataType::Enum(..)
        )
    });
    let mut numeric = Vec::new();
    let mut labels = Vec::new();
    for col in columns {
        crate::error::length(ROLE, col.name().as_str(), rows, col.len())?;
        if text {
            if !matches!(
                col.dtype(),
                DataType::String | DataType::Categorical(..) | DataType::Enum(..) | DataType::Null
            ) {
                return Err(binding(
                    ROLE,
                    "annotation columns must all be numeric or all be text",
                ));
            }
            labels.push(crate::category::values(col)?);
        } else {
            numeric.push(crate::numeric::values(col)?);
        }
    }
    if text {
        let entries = (0..rows).flat_map(|row| labels.iter().map(move |v| v[row].as_deref()));
        Ok(AxisValues::Category(CategoryValues::nullable(
            ROLE, entries,
        )?))
    } else {
        let entries = (0..rows).flat_map(|row| numeric.iter().map(move |v| v[row]));
        Ok(AxisValues::Numeric(NumericValues::nullable(ROLE, entries)))
    }
}

fn check_control_length(
    quantity: &QuantityValues,
    expected: Option<usize>,
    role: &'static str,
) -> BindingResult<()> {
    let Some(expected) = expected else {
        return Ok(());
    };
    match quantity {
        QuantityValues::Vector(values) => length(role, values.name(), expected, values.len()),
        QuantityValues::Matrix(values) => length(role, role, expected, values.len()),
        _ => Ok(()),
    }
}

pub trait BarWidthInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_bar_width(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<MarkWidth>;
}
impl sealed::Sealed for MarkWidth {}
impl BarWidthInput for MarkWidth {
    fn bind_bar_width(
        self,
        _: Option<&DataFrame>,
        _: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<MarkWidth> {
        check_control_length(self.get_value(), expected, role)?;
        Ok(self)
    }
}
impl<B: AxisInput> sealed::Sealed for (WidthUnit, B) {}
impl<B: AxisInput> BarWidthInput for (WidthUnit, B) {
    fn bind_bar_width(
        self,
        source: Option<&DataFrame>,
        _: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<MarkWidth> {
        let (unit, input) = self;
        let axis = input.bind_axis(source, role)?;
        let quantity = QuantityValues::Vector(axis);
        check_control_length(&quantity, expected, role)?;
        let width = match unit {
            WidthUnit::Slot => MarkWidth::slot(quantity),
            WidthUnit::Data => MarkWidth::data(quantity),
            WidthUnit::Duration => MarkWidth::duration(quantity),
            WidthUnit::Px => MarkWidth::px(quantity),
        };
        width.map_err(|error| crate::error::binding(role, error.to_string()))
    }
}

pub trait BaselineInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_baseline(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<Baseline>;
}
impl sealed::Sealed for Baseline {}
impl BaselineInput for Baseline {
    fn bind_baseline(
        self,
        _: Option<&DataFrame>,
        _: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<Baseline> {
        if let Some(values) = self.get_values() {
            check_control_length(values, expected, role)?;
        }
        Ok(self)
    }
}
impl BaselineInput for f64 {
    fn bind_baseline(
        self,
        _: Option<&DataFrame>,
        _: Option<&DataSourceRef>,
        _: Option<usize>,
        _: &'static str,
    ) -> BindingResult<Baseline> {
        Ok(Baseline::constant(self))
    }
}
fn axis_baseline(
    axis: AxisValues,
    expected: Option<usize>,
    role: &'static str,
) -> BindingResult<Baseline> {
    let quantity = QuantityValues::Vector(axis);
    check_control_length(&quantity, expected, role)?;
    match quantity {
        QuantityValues::Vector(axis) => Ok(Baseline::values(axis)),
        _ => unreachable!("constructed vector quantity"),
    }
}
macro_rules! direct_baseline {
    ($($ty:ty),+ $(,)?) => {$(
        impl BaselineInput for $ty {
            fn bind_baseline(
                self,
                _: Option<&DataFrame>,
                _: Option<&DataSourceRef>,
                expected: Option<usize>,
                role: &'static str,
            ) -> BindingResult<Baseline> {
                axis_baseline(self.bind_axis(None, role)?, expected, role)
            }
        }
    )+};
}
direct_baseline!(
    AxisValues,
    NumericValues,
    CategoryValues,
    lichtung_plot::data::DateValues,
    lichtung_plot::data::TimeValues,
    lichtung_plot::data::DurationValues,
);
macro_rules! column_baseline {
    ($($ty:ty),+ $(,)?) => {$(
        impl BaselineInput for $ty {
            fn bind_baseline(
                self,
                source: Option<&DataFrame>,
                _: Option<&DataSourceRef>,
                expected: Option<usize>,
                role: &'static str,
            ) -> BindingResult<Baseline> {
                axis_baseline(self.bind_axis(source, role)?, expected, role)
            }
        }
    )+};
}
column_baseline!(&str, &String, &Column, &Series);

pub trait GapInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_gap(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<BarSpacing>;
}
impl sealed::Sealed for BarSpacing {}
impl GapInput for BarSpacing {
    fn bind_gap(
        self,
        _: Option<&DataFrame>,
        _: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<BarSpacing> {
        if let Some((_, value)) = self.get_gap() {
            check_control_length(value, expected, role)?;
        }
        Ok(self)
    }
}
impl<B: AxisInput> sealed::Sealed for (GapUnit, B) {}
impl<B: AxisInput> GapInput for (GapUnit, B) {
    fn bind_gap(
        self,
        source: Option<&DataFrame>,
        _: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<BarSpacing> {
        let (unit, input) = self;
        let axis = input.bind_axis(source, role)?;
        let quantity = QuantityValues::Vector(axis);
        check_control_length(&quantity, expected, role)?;
        let spacing = match unit {
            GapUnit::Fraction => BarSpacing::gap_fraction(quantity),
            GapUnit::Data => BarSpacing::gap_data(quantity),
            GapUnit::Duration => BarSpacing::gap_duration(quantity),
            GapUnit::Px => BarSpacing::gap_px(quantity),
        };
        spacing.map_err(|error| crate::error::binding(role, error.to_string()))
    }
}

/// Waterfall stage measures: typed `WaterfallMeasure` slices or categorical string columns.
pub trait MeasureInput: sealed::Sealed + Sized {
    #[doc(hidden)]
    fn bind_measures(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        category: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )>;
}

fn parse_measure_categories(
    cats: CategoryValues,
    role: &'static str,
    category: &CategoryValues,
) -> BindingResult<(
    Vec<lichtung_plot::plots::WaterfallMeasure>,
    Option<CategoryValues>,
)> {
    let mut out = Vec::with_capacity(cats.len());
    for i in 0..cats.len() {
        let stage = match category.key_values() {
            lichtung_plot::data::KeyValues::Raw(raw) => raw.get(i).map(|k| format!("{k:?}")),
            lichtung_plot::data::KeyValues::Strings(s) => {
                s.get(i).flatten().map(|k| format!("{k:?}"))
            }
            _ => None,
        }
        .unwrap_or_else(|| format!("row {i}"));
        let raw = cats.get(i).flatten().ok_or_else(|| {
            binding(
                role,
                format!("missing waterfall measure at stage {stage} (row {i})"),
            )
        })?;
        let m = lichtung_plot::plots::WaterfallMeasure::parse(raw).ok_or_else(|| {
            binding(
                role,
                format!(
                    "unknown waterfall measure {raw:?} at stage {stage} (row {i}); expected 'relative', 'absolute', or 'total'"
                ),
            )
        })?;
        out.push(m);
    }
    Ok((out, Some(cats)))
}

impl sealed::Sealed for Vec<lichtung_plot::plots::WaterfallMeasure> {}
impl MeasureInput for Vec<lichtung_plot::plots::WaterfallMeasure> {
    fn bind_measures(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        Ok((self, None))
    }
}
impl sealed::Sealed for &[lichtung_plot::plots::WaterfallMeasure] {}
impl MeasureInput for &[lichtung_plot::plots::WaterfallMeasure] {
    fn bind_measures(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        Ok((self.to_vec(), None))
    }
}
impl sealed::Sealed for &Vec<lichtung_plot::plots::WaterfallMeasure> {}
impl MeasureInput for &Vec<lichtung_plot::plots::WaterfallMeasure> {
    fn bind_measures(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        Ok((self.clone(), None))
    }
}
impl<const N: usize> sealed::Sealed for [lichtung_plot::plots::WaterfallMeasure; N] {}
impl<const N: usize> MeasureInput for [lichtung_plot::plots::WaterfallMeasure; N] {
    fn bind_measures(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        Ok((self.to_vec(), None))
    }
}
impl<const N: usize> sealed::Sealed for &[lichtung_plot::plots::WaterfallMeasure; N] {}
impl<const N: usize> MeasureInput for &[lichtung_plot::plots::WaterfallMeasure; N] {
    fn bind_measures(
        self,
        _: Option<&DataFrame>,
        _: &'static str,
        _: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        Ok((self.to_vec(), None))
    }
}
impl MeasureInput for &str {
    fn bind_measures(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        category: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        let cats = self.bind_category(source, role)?;
        parse_measure_categories(cats, role, category)
    }
}
impl MeasureInput for &String {
    fn bind_measures(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        category: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        let cats = self.bind_category(source, role)?;
        parse_measure_categories(cats, role, category)
    }
}
impl MeasureInput for &Column {
    fn bind_measures(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        category: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        let cats = self.bind_category(source, role)?;
        parse_measure_categories(cats, role, category)
    }
}
impl MeasureInput for &Series {
    fn bind_measures(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        category: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        let cats = self.bind_category(source, role)?;
        parse_measure_categories(cats, role, category)
    }
}
impl MeasureInput for CategoryValues {
    fn bind_measures(
        self,
        _: Option<&DataFrame>,
        role: &'static str,
        category: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        parse_measure_categories(self, role, category)
    }
}
