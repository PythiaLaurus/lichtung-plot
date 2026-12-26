//! Sealed role protocols distinguish integer selectors, vectors, matrices and masks.
use std::collections::HashSet;
use std::ops::RangeFull;

use ndarray::{ArrayView, ArrayView1, ArrayView2, Dimension, Ix1, Ix2};

use crate::error::{binding, length, unsupported, BindingResult};
use crate::{
    binding::{ArrayElement, ArraySource},
    data::{AxisValues, BindingSelector, DataSourceRef, QuantityValues, SourceRows},
    plots::{BarSpacing, Baseline, GapUnit, MarkWidth, WidthUnit},
    BooleanValues, CategoryValues, NumericValues,
};

pub(crate) mod sealed {
    pub enum AxisKind {
        Numeric,
        Category,
    }

    pub trait Sealed {
        fn projected_source(&self) -> Option<(&dyn super::ArraySource, Vec<usize>)> {
            None
        }
        fn projected_units(&self) -> crate::unit_input::ColumnUnits {
            Vec::new()
        }
        fn unit_map(&self) -> Option<&std::collections::HashMap<usize, crate::units::Unit>> {
            None
        }
        fn selected_index(&self) -> Option<usize> {
            None
        }
        fn all_columns(&self) -> bool {
            false
        }
        fn numeric_only(&self) -> bool {
            false
        }
        fn native_slots(&self) -> bool {
            false
        }
        fn cell_shape(&self) -> Option<(usize, usize)> {
            None
        }
        fn selected_columns(&self) -> Option<&[usize]> {
            None
        }
        fn binding_origin(&self) -> Option<&crate::data::DataSourceInfo> {
            None
        }
        fn column_identities(&self) -> Option<&[(usize, &str)]> {
            None
        }
        fn axis_kind(&self, _: usize, role: &'static str) -> super::BindingResult<AxisKind> {
            Err(super::binding(
                role,
                "this input is not an array axis source",
            ))
        }
    }
}
fn axis_kind<T: ArrayElement>(index: usize, role: &'static str) -> BindingResult<sealed::AxisKind> {
    if T::NUMERIC {
        Ok(sealed::AxisKind::Numeric)
    } else if T::CATEGORY {
        Ok(sealed::AxisKind::Category)
    } else {
        Err(crate::error::unsupported_column::<T>(role, index))
    }
}
impl sealed::Sealed for usize {
    fn selected_index(&self) -> Option<usize> {
        Some(*self)
    }
}
impl sealed::Sealed for RangeFull {
    fn all_columns(&self) -> bool {
        true
    }
}
impl<T> sealed::Sealed for ArrayView1<'_, T> {}
impl<T: ArrayElement> sealed::Sealed for ArrayView2<'_, T> {
    fn cell_shape(&self) -> Option<(usize, usize)> {
        Some(self.dim())
    }
    fn axis_kind(&self, index: usize, role: &'static str) -> BindingResult<sealed::AxisKind> {
        axis_kind::<T>(index, role)
    }
}
impl<T> sealed::Sealed for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {}
impl<T: ArrayElement> sealed::Sealed for (ArrayView2<'_, T>, ArrayView2<'_, bool>) {
    fn cell_shape(&self) -> Option<(usize, usize)> {
        Some(self.0.dim())
    }
    fn axis_kind(&self, index: usize, role: &'static str) -> BindingResult<sealed::AxisKind> {
        axis_kind::<T>(index, role)
    }
}
macro_rules! native {
    ($($ty:ty),+) => {$ (impl sealed::Sealed for $ty { fn native_slots(&self) -> bool { true } })+};
}
native!(
    NumericValues,
    CategoryValues,
    BooleanValues,
    SourceRows,
    AxisValues
);

impl sealed::Sealed for crate::Color {}

/// Bind a fixed complete Color or a numeric color variable for a native plot.
pub trait ColorSourceInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_color_source(
        self,
        source: Option<&dyn ArraySource>,
        expected: usize,
        reference: Option<&crate::data::DataSourceRef>,
    ) -> BindingResult<crate::scales::ColorSource>;
}

impl<T: NumericInput> ColorSourceInput for T {
    fn bind_color_source(
        self,
        source: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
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

type Raw<T> = (String, Vec<Option<T>>);

pub(crate) fn repeat<T: Clone>(
    values: Vec<Option<T>>,
    copies: usize,
    role: &'static str,
) -> BindingResult<Vec<Option<T>>> {
    let len = values
        .len()
        .checked_mul(copies)
        .ok_or_else(|| binding(role, "expanded slot count exceeds usize"))?;
    let mut expanded = crate::snapshot::allocate(len, role)?;
    expanded.extend(
        values
            .into_iter()
            .flat_map(|value| std::iter::repeat_n(value, copies)),
    );
    Ok(expanded)
}

macro_rules! role_input {
    ($trait:ident, $bind:ident, $raw:ident, $repeated:ident, $ty:ty, $native:ident, $bound:path, $supported:ident, $convert:expr, $column:ident, $construct:expr $(, $declare:path)?) => {
        #[doc = concat!("Sealed ", stringify!($trait), " role: logical column index, foreign vector, validity pair or native values.")]
        pub trait $trait: sealed::Sealed + Sized {
            #[doc(hidden)] fn $raw(self, source: Option<&dyn ArraySource>, role: &'static str) -> BindingResult<Raw<$ty>>;
            #[doc(hidden)] fn $bind(self, source: Option<&dyn ArraySource>, role: &'static str) -> BindingResult<$native> {
                let (name, values) = self.$raw(source, role)?;
                ($construct)(name, values)
            }
            #[doc(hidden)] fn $repeated(self, source: Option<&dyn ArraySource>, role: &'static str, copies: usize) -> BindingResult<$native> {
                let (name, values) = self.$raw(source, role)?;
                ($construct)(name, repeat(values, copies, role)?)
            }
        }
        impl $trait for usize {
            $(
                fn $bind(self, source: Option<&dyn ArraySource>, role: &'static str) -> BindingResult<$native> {
                    self.$repeated(source, role, 1)
                }
                fn $repeated(self, source: Option<&dyn ArraySource>, role: &'static str, copies: usize) -> BindingResult<$native> {
                    let (name, values) = self.$raw(source, role)?;
                    let unit = source.and_then(sealed::Sealed::unit_map).and_then(|map| map.get(&self));
                    let values = if copies == 1 { values } else { repeat(values, copies, role)? };
                    $declare(NumericValues::nullable(name, values), unit)
                }
            )?
            fn $raw(self, source: Option<&dyn ArraySource>, role: &'static str) -> BindingResult<Raw<$ty>> {
                let source = crate::source::lookup(source, self, role)?;
                let values = source.$column(self, role)?;
                Ok((crate::source::identity(Some(source), self, role)?, values))
            }
        }
        impl<T: ArrayElement + $bound> $trait for ArrayView1<'_, T> {
            fn $raw(self, _: Option<&dyn ArraySource>, role: &'static str) -> BindingResult<Raw<$ty>> {
                if !T::$supported { return Err(unsupported::<T>(role)); }
                Ok((role.into(), crate::snapshot::values(self, None, $convert, role)?))
            }
        }
        impl<T: ArrayElement + $bound> $trait for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {
            fn $raw(self, _: Option<&dyn ArraySource>, role: &'static str) -> BindingResult<Raw<$ty>> {
                if !T::$supported { return Err(unsupported::<T>(role)); }
                Ok((role.into(), crate::snapshot::values(self.0, Some(self.1), $convert, role)?))
            }
        }
        impl $trait for $native {
            fn $raw(self, _: Option<&dyn ArraySource>, role: &'static str) -> BindingResult<Raw<$ty>> { Err(binding(role, "use a foreign variable in this mapping role")) }
            fn $bind(self, _: Option<&dyn ArraySource>, _: &'static str) -> BindingResult<$native> { Ok(self) }
            fn $repeated(self, _: Option<&dyn ArraySource>, _: &'static str, _: usize) -> BindingResult<$native> { Ok(self) }
        }
    };
}
role_input!(
    NumericInput,
    bind_numeric,
    raw_numeric,
    bind_numeric_repeated,
    f64,
    NumericValues,
    crate::binding::NumericElement,
    NUMERIC,
    ArrayElement::numeric,
    numeric_column,
    |name, values| Ok(NumericValues::nullable(name, values)),
    crate::unit_input::declare
);
role_input!(
    CategoryInput,
    bind_category,
    raw_category,
    bind_category_repeated,
    String,
    CategoryValues,
    crate::binding::CategoryElement,
    CATEGORY,
    |value| value.category().map(str::to_owned),
    category_column,
    |name, values| Ok(CategoryValues::nullable(name, values)?)
);
role_input!(
    BooleanInput,
    bind_boolean,
    raw_boolean,
    bind_boolean_repeated,
    bool,
    BooleanValues,
    crate::binding::BooleanElement,
    BOOLEAN,
    ArrayElement::boolean,
    boolean_column,
    |name, values| Ok(BooleanValues::nullable(name, values))
);

/// Exact source IDs: integer vectors, same-shape cell grids or native IDs.
pub trait SourceRowsInput: sealed::Sealed + Sized {
    #[doc(hidden)]
    fn raw_source_rows(
        self,
        _: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<Vec<usize>> {
        Err(binding(
            role,
            "use an integer foreign variable for a generated-column selector",
        ))
    }
    #[doc(hidden)]
    fn bind_source_rows(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<SourceRows>;
    #[doc(hidden)]
    fn bind_source_rows_repeated(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<SourceRows> {
        if copies != 1
            && !self.native_slots()
            && self.cell_shape().is_none()
            && self.selected_columns().is_none()
        {
            return Err(binding(
                role,
                "provide unique per-cell IDs, not repeated row IDs",
            ));
        }
        self.bind_source_rows(source, role)
    }
}
impl SourceRowsInput for SourceRows {
    fn bind_source_rows(
        self,
        _: Option<&dyn ArraySource>,
        _: &'static str,
    ) -> BindingResult<SourceRows> {
        Ok(self)
    }
}
impl SourceRowsInput for usize {
    fn raw_source_rows(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<Vec<usize>> {
        crate::source::lookup(source, self, role)?.id_column(self, role)
    }
    fn bind_source_rows(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<SourceRows> {
        Ok(SourceRows::new(
            crate::source::lookup(source, self, role)?.id_column(self, role)?,
        )?)
    }
}

pub(crate) fn ids<T: ArrayElement, D: Dimension>(
    values: ArrayView<'_, T, D>,
    present: Option<ArrayView<'_, bool, D>>,
    role: &'static str,
) -> BindingResult<Vec<usize>> {
    if !T::ID {
        return Err(unsupported::<T>(role));
    }
    let converted = crate::snapshot::values(values.view(), present, ArrayElement::id, role)?;
    let mut result = crate::snapshot::allocate(values.len(), role)?;
    for (slot, (value, id)) in values.iter().zip(converted).enumerate() {
        result.push(id.ok_or_else(|| crate::AdapterError::SourceRow {
            slot,
            value: format!("{value:?}"),
            column: None,
        })?);
    }
    Ok(result)
}
macro_rules! source_ids {
    ($dim:ty) => {
        impl<T: ArrayElement> SourceRowsInput for ArrayView<'_, T, $dim> {
            fn raw_source_rows(
                self,
                _: Option<&dyn ArraySource>,
                role: &'static str,
            ) -> BindingResult<Vec<usize>> {
                ids(self, None, role)
            }
            fn bind_source_rows(
                self,
                _: Option<&dyn ArraySource>,
                role: &'static str,
            ) -> BindingResult<SourceRows> {
                Ok(SourceRows::new(ids(self, None, role)?)?)
            }
        }
        impl<T: ArrayElement> SourceRowsInput
            for (ArrayView<'_, T, $dim>, ArrayView<'_, bool, $dim>)
        {
            fn raw_source_rows(
                self,
                _: Option<&dyn ArraySource>,
                role: &'static str,
            ) -> BindingResult<Vec<usize>> {
                ids(self.0, Some(self.1), role)
            }
            fn bind_source_rows(
                self,
                _: Option<&dyn ArraySource>,
                role: &'static str,
            ) -> BindingResult<SourceRows> {
                Ok(SourceRows::new(ids(self.0, Some(self.1), role)?)?)
            }
        }
    };
}
source_ids!(Ix1);
source_ids!(Ix2);
impl<T: ArrayElement> BooleanInput for ArrayView2<'_, T> {
    fn raw_boolean(
        self,
        _: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<Raw<bool>> {
        if !T::BOOLEAN {
            return Err(unsupported::<T>(role));
        }
        Ok((
            role.into(),
            crate::snapshot::values(self, None, ArrayElement::boolean, role)?,
        ))
    }
}
impl<T: ArrayElement> BooleanInput for (ArrayView2<'_, T>, ArrayView2<'_, bool>) {
    fn raw_boolean(
        self,
        _: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<Raw<bool>> {
        if !T::BOOLEAN {
            return Err(unsupported::<T>(role));
        }
        Ok((
            role.into(),
            crate::snapshot::values(self.0, Some(self.1), ArrayElement::boolean, role)?,
        ))
    }
}

/// Sealed discrete group/hue key role: exact strings, integers, finite floats,
/// Booleans, or native discrete key values. Physical-unit columns are rejected.
pub trait DiscreteKeyInput: sealed::Sealed + Sized {
    #[doc(hidden)]
    fn bind_discrete_key(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<CategoryValues> {
        self.bind_discrete_key_repeated(source, role, 1)
    }
    #[doc(hidden)]
    fn bind_discrete_key_repeated(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<CategoryValues>;
}

fn axis_to_discrete_key(
    axis: AxisValues,
    role: &'static str,
    copies: usize,
) -> BindingResult<CategoryValues> {
    use crate::data::CapturedValue;
    match axis {
        AxisValues::Category(values) => {
            values.validate_discrete_keys(role)?;
            if copies > 1 {
                Ok(values.repeat_rows(copies)?)
            } else {
                Ok(values)
            }
        }
        AxisValues::Keys(raw) => {
            raw.validate_discrete_keys(role)?;
            let raw = if copies > 1 {
                raw.repeat_rows(copies)?
            } else {
                raw
            };
            Ok(raw.to_categories()?)
        }
        _ => Err(binding(
            role,
            "discrete group/hue key requires string, integer, finite float, or Boolean values",
        )),
    }
}

impl DiscreteKeyInput for usize {
    fn bind_discrete_key_repeated(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<CategoryValues> {
        let source = crate::source::lookup(source, self, role)?;
        if source.unit_map().is_some_and(|map| map.contains_key(&self)) {
            return Err(binding(
                role,
                "measured numeric column with a physical unit cannot be used as a discrete key",
            ));
        }
        let name = crate::source::identity(Some(source), self, role)?;
        let axis = source.key_axis_column(self, role, &name, true)?;
        axis_to_discrete_key(axis, role, copies)
    }
}

impl<T: ArrayElement> DiscreteKeyInput for ArrayView1<'_, T> {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&dyn ArraySource>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<CategoryValues> {
        let axis = key_axis(self, None, role, role, true)?;
        axis_to_discrete_key(axis, role, copies)
    }
}

impl<T: ArrayElement> DiscreteKeyInput for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&dyn ArraySource>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<CategoryValues> {
        let axis = key_axis(self.0, Some(self.1), role, role, true)?;
        axis_to_discrete_key(axis, role, copies)
    }
}

impl DiscreteKeyInput for CategoryValues {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
        role: &'static str,
        _: usize,
    ) -> BindingResult<CategoryValues> {
        Ok(CategoryValues::from_numeric_keys(&self, role)?)
    }
}

impl DiscreteKeyInput for crate::data::IntegerValues {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&dyn ArraySource>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<CategoryValues> {
        Ok(CategoryValues::from_integer_keys(&self)?)
    }
}

impl DiscreteKeyInput for BooleanValues {
    fn bind_discrete_key_repeated(
        self,
        _: Option<&dyn ArraySource>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<CategoryValues> {
        Ok(CategoryValues::from_boolean_keys(&self)?)
    }
}

/// Numeric or categorical trajectory x; Boolean input is never a numeric coordinate.
pub trait AxisInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_axis(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<AxisValues>;
    #[doc(hidden)]
    fn bind_axis_repeated(
        self,
        source: Option<&dyn ArraySource>,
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
        source: Option<&dyn ArraySource>,
        role: &'static str,
        _keys_only: bool,
    ) -> BindingResult<AxisValues>
    where
        Self: Sized,
    {
        self.bind_axis(source, role)
    }
}
impl AxisInput for usize {
    fn bind_axis(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<AxisValues> {
        crate::source::lookup(source, self, role)?.axis_column(self, role)
    }
    fn bind_key_axis(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
        keys_only: bool,
    ) -> BindingResult<AxisValues> {
        let source = crate::source::lookup(source, self, role)?;
        let name = crate::source::identity(Some(source), self, role)?;
        source.key_axis_column(self, role, &name, keys_only)
    }
    fn bind_axis_repeated(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<AxisValues> {
        let source = crate::source::lookup(source, self, role)?;
        if source.unit_map().is_some_and(|map| map.contains_key(&self))
            && matches!(source.axis_kind(self, role)?, sealed::AxisKind::Numeric)
        {
            return self
                .bind_numeric_repeated(Some(source), role, copies)
                .map(AxisValues::Numeric);
        }
        source
            .axis_column(self, role)?
            .repeat_rows(copies)
            .map_err(|error| binding(role, error.to_string()))
    }
}
fn named_axis<T: ArrayElement>(
    values: ArrayView1<'_, T>,
    present: Option<ArrayView1<'_, bool>>,
    role: &'static str,
    name: &str,
) -> BindingResult<AxisValues> {
    if T::NUMERIC {
        Ok(AxisValues::Numeric(NumericValues::nullable(
            name,
            crate::snapshot::values(values, present, ArrayElement::numeric, role)?,
        )))
    } else if T::CATEGORY {
        Ok(AxisValues::Category(CategoryValues::nullable(
            name,
            crate::snapshot::values(
                values,
                present,
                |value| value.category().map(str::to_owned),
                role,
            )?,
        )?))
    } else {
        Err(unsupported::<T>(role))
    }
}
pub(crate) fn key_axis<T: ArrayElement>(
    values: ArrayView1<'_, T>,
    present: Option<ArrayView1<'_, bool>>,
    role: &'static str,
    name: &str,
    keys_only: bool,
) -> BindingResult<AxisValues> {
    if !T::CATEGORY && (T::ID || T::BOOLEAN || keys_only) {
        let keys = crate::snapshot::values(values, present, ArrayElement::recipe_key, role)?;
        return Ok(AxisValues::Keys(crate::data::RawKeyValues::nullable(
            name, keys,
        )?));
    }
    named_axis(values, present, role, name)
}

impl<T: ArrayElement> AxisInput for ArrayView1<'_, T> {
    fn bind_axis(
        self,
        _: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<AxisValues> {
        named_axis(self, None, role, role)
    }
    fn bind_key_axis(
        self,
        _: Option<&dyn ArraySource>,
        role: &'static str,
        keys_only: bool,
    ) -> BindingResult<AxisValues> {
        key_axis(self, None, role, role, keys_only)
    }
}
impl<T: ArrayElement> AxisInput for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {
    fn bind_axis(
        self,
        _: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<AxisValues> {
        named_axis(self.0, Some(self.1), role, role)
    }
    fn bind_key_axis(
        self,
        _: Option<&dyn ArraySource>,
        role: &'static str,
        keys_only: bool,
    ) -> BindingResult<AxisValues> {
        key_axis(self.0, Some(self.1), role, role, keys_only)
    }
}
impl AxisInput for AxisValues {
    fn bind_axis(self, _: Option<&dyn ArraySource>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(self)
    }
    fn bind_axis_repeated(
        self,
        _: Option<&dyn ArraySource>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<AxisValues> {
        Ok(self)
    }
}
impl AxisInput for NumericValues {
    fn bind_axis(self, _: Option<&dyn ArraySource>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Numeric(self))
    }
    fn bind_axis_repeated(
        self,
        _: Option<&dyn ArraySource>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<AxisValues> {
        Ok(AxisValues::Numeric(self))
    }
}
impl AxisInput for CategoryValues {
    fn bind_axis(self, _: Option<&dyn ArraySource>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Category(self))
    }
    fn bind_axis_repeated(
        self,
        _: Option<&dyn ArraySource>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<AxisValues> {
        Ok(AxisValues::Category(self))
    }
}
impl AxisInput for crate::data::RawKeyValues {
    fn bind_axis(self, _: Option<&dyn ArraySource>, _: &'static str) -> BindingResult<AxisValues> {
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
    fn bind_axis(self, _: Option<&dyn ArraySource>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Date(self))
    }
    fn bind_axis_repeated(
        self,
        _: Option<&dyn ArraySource>,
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
    fn bind_axis(self, _: Option<&dyn ArraySource>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Instant(self))
    }
    fn bind_axis_repeated(
        self,
        _: Option<&dyn ArraySource>,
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
    fn bind_axis(self, _: Option<&dyn ArraySource>, _: &'static str) -> BindingResult<AxisValues> {
        Ok(AxisValues::Duration(self))
    }
    fn bind_axis_repeated(
        self,
        _: Option<&dyn ArraySource>,
        _: &'static str,
        _: usize,
    ) -> BindingResult<AxisValues> {
        Ok(AxisValues::Duration(self))
    }
}

pub(crate) type Columns = (usize, Vec<(usize, Vec<Option<f64>>)>);
pub(crate) type SeriesBinding = (NumericValues, Option<(usize, Vec<usize>, bool)>);

/// Axis rows, lazy source indices, or already bound direct columns.
pub(crate) type ResolvedColumns = (usize, Vec<usize>, Option<Vec<(usize, Vec<Option<f64>>)>>);

/// Ordered logical source columns, `..`, or a direct matrix/validity pair.
pub trait ColumnsInput: sealed::Sealed {
    #[doc(hidden)]
    fn local_identities(&self) -> bool {
        false
    }
    #[doc(hidden)]
    fn bind_columns(self, source: Option<&dyn ArraySource>) -> BindingResult<Columns>;
    #[doc(hidden)]
    fn resolve_columns(self, source: Option<&dyn ArraySource>) -> BindingResult<ResolvedColumns>
    where
        Self: Sized,
    {
        let (rows, columns) = self.bind_columns(source)?;
        Ok((rows, Vec::new(), Some(columns)))
    }
    #[doc(hidden)]
    fn table_selection(
        self,
        source: Option<&dyn ArraySource>,
    ) -> BindingResult<(usize, Vec<usize>, BindingSelector)>
    where
        Self: Sized,
    {
        let _ = source;
        Err(binding("table", "unsupported table column selection"))
    }
}

fn resolve_selected(
    source: Option<&dyn ArraySource>,
    indices: &[usize],
) -> BindingResult<(usize, Vec<usize>)> {
    if indices.is_empty() {
        return Err(binding("selected columns", "select at least one variable"));
    }
    let mut seen = HashSet::new();
    let mut selected = crate::snapshot::allocate(indices.len(), "selected columns")?;
    seen.try_reserve(indices.len())
        .map_err(|source| crate::AdapterError::Allocation {
            operation: "selection identities",
            source,
        })?;
    let mut rows = 0;
    for &index in indices {
        if !seen.insert(index) {
            return Err(binding(
                "selected columns",
                format!("duplicate column {index}"),
            ));
        }
        let source = crate::source::lookup(source, index, "selected columns")?;
        rows = source.shape().0;
        selected.push(index);
    }
    Ok((rows, selected))
}

pub(crate) fn selected(
    source: Option<&dyn ArraySource>,
    indices: &[usize],
) -> BindingResult<Columns> {
    let (rows, selected) = resolve_selected(source, indices)?;
    let mut columns = crate::snapshot::allocate(selected.len(), "selected columns")?;
    for index in selected {
        let source = crate::source::lookup(source, index, "selected columns")?;
        columns.push((index, source.numeric_column(index, "selected columns")?));
    }
    Ok((rows, columns))
}
impl sealed::Sealed for &[usize] {
    fn selected_columns(&self) -> Option<&[usize]> {
        Some(self)
    }
}
impl<const N: usize> sealed::Sealed for [usize; N] {
    fn selected_columns(&self) -> Option<&[usize]> {
        Some(self)
    }
}
impl ColumnsInput for &[usize] {
    fn bind_columns(self, source: Option<&dyn ArraySource>) -> BindingResult<Columns> {
        selected(source, self)
    }
    fn resolve_columns(self, source: Option<&dyn ArraySource>) -> BindingResult<ResolvedColumns> {
        let (rows, indices) = resolve_selected(source, self)?;
        Ok((rows, indices, None))
    }
    fn table_selection(
        self,
        source: Option<&dyn ArraySource>,
    ) -> BindingResult<(usize, Vec<usize>, BindingSelector)> {
        let (rows, indices) = resolve_selected(source, self)?;
        let positions = indices
            .iter()
            .map(|&index| {
                isize::try_from(index)
                    .map_err(|_| binding("table", "column index exceeds signed index range"))
            })
            .collect::<BindingResult<Vec<_>>>()?;
        Ok((rows, indices, BindingSelector::Indices(positions)))
    }
}
impl<const N: usize> ColumnsInput for [usize; N] {
    fn bind_columns(self, source: Option<&dyn ArraySource>) -> BindingResult<Columns> {
        selected(source, &self)
    }
    fn resolve_columns(self, source: Option<&dyn ArraySource>) -> BindingResult<ResolvedColumns> {
        self.as_slice().resolve_columns(source)
    }
    fn table_selection(
        self,
        source: Option<&dyn ArraySource>,
    ) -> BindingResult<(usize, Vec<usize>, BindingSelector)> {
        self.as_slice().table_selection(source)
    }
}
impl ColumnsInput for RangeFull {
    fn bind_columns(self, source: Option<&dyn ArraySource>) -> BindingResult<Columns> {
        let source = source
            .ok_or_else(|| binding("selected columns", "all columns require an array source"))?;
        let mut indices = crate::snapshot::allocate(source.shape().1, "selected columns")?;
        indices.extend(0..source.shape().1);
        selected(Some(source), &indices)
    }
    fn resolve_columns(self, source: Option<&dyn ArraySource>) -> BindingResult<ResolvedColumns> {
        let source = source
            .ok_or_else(|| binding("selected columns", "all columns require an array source"))?;
        let mut indices = crate::snapshot::allocate(source.shape().1, "selected columns")?;
        indices.extend(0..source.shape().1);
        let (rows, indices) = resolve_selected(Some(source), &indices)?;
        Ok((rows, indices, None))
    }
    fn table_selection(
        self,
        source: Option<&dyn ArraySource>,
    ) -> BindingResult<(usize, Vec<usize>, BindingSelector)> {
        let source = source
            .ok_or_else(|| binding("selected columns", "all columns require an array source"))?;
        let (rows, width) = source.shape();
        if width == 0 {
            return Err(binding("selected columns", "select at least one variable"));
        }
        let mut indices = crate::snapshot::allocate(width, "selected columns")?;
        indices.extend(0..width);
        Ok((rows, indices, BindingSelector::All))
    }
}
pub(crate) struct NumericColumns;

impl sealed::Sealed for NumericColumns {
    fn numeric_only(&self) -> bool {
        true
    }
}

impl ColumnsInput for NumericColumns {
    fn bind_columns(self, source: Option<&dyn ArraySource>) -> BindingResult<Columns> {
        (..).bind_columns(source)
    }
    fn resolve_columns(self, source: Option<&dyn ArraySource>) -> BindingResult<ResolvedColumns> {
        (..).resolve_columns(source)
    }
}

impl<T: ArrayElement> ColumnsInput for ArrayView2<'_, T> {
    fn local_identities(&self) -> bool {
        true
    }
    fn bind_columns(self, _: Option<&dyn ArraySource>) -> BindingResult<Columns> {
        (..).bind_columns(Some(&self))
    }
}
impl<T: ArrayElement> ColumnsInput for (ArrayView2<'_, T>, ArrayView2<'_, bool>) {
    fn local_identities(&self) -> bool {
        true
    }
    fn bind_columns(self, _: Option<&dyn ArraySource>) -> BindingResult<Columns> {
        (..).bind_columns(Some(&self))
    }
}

pub(crate) fn multiple(
    (rows, columns): Columns,
    local: bool,
    role: &'static str,
) -> BindingResult<SeriesBinding> {
    let cells = rows
        .checked_mul(columns.len())
        .ok_or_else(|| binding(role, "expanded slot count exceeds usize"))?;
    let mut values = crate::snapshot::allocate(cells, role)?;
    for row in 0..rows {
        for (_, column) in &columns {
            length(role, role, rows, column.len())?;
            values.push(column[row]);
        }
    }
    Ok((
        NumericValues::nullable(role, values),
        Some((
            rows,
            columns.into_iter().map(|(index, _)| index).collect(),
            local,
        )),
    ))
}
pub(crate) type AxisSeriesBinding = (AxisValues, Option<(usize, Vec<usize>, bool)>);

/// One axis variable (numeric, temporal, or categorical/raw-key) or explicit
/// logical-column/matrix numeric expansion.
pub trait AxisSeriesInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_axis_series(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<AxisSeriesBinding>;
}

macro_rules! single_axis_series {
    ($($ty:ty),+ $(,)?) => {$(
        impl AxisSeriesInput for $ty {
            fn bind_axis_series(
                self,
                source: Option<&dyn ArraySource>,
                role: &'static str,
            ) -> BindingResult<AxisSeriesBinding> {
                Ok((self.bind_axis(source, role)?, None))
            }
        }
    )+};
}
single_axis_series!(
    usize,
    AxisValues,
    NumericValues,
    CategoryValues,
    crate::data::RawKeyValues,
    lichtung_plot::data::DateValues,
    lichtung_plot::data::TimeValues,
    lichtung_plot::data::DurationValues,
);
impl<T: ArrayElement> AxisSeriesInput for ArrayView1<'_, T> {
    fn bind_axis_series(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<AxisSeriesBinding> {
        Ok((self.bind_axis(source, role)?, None))
    }
}
impl<T: ArrayElement> AxisSeriesInput for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {
    fn bind_axis_series(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<AxisSeriesBinding> {
        Ok((self.bind_axis(source, role)?, None))
    }
}
impl<T: ColumnsInput> AxisSeriesInput for T {
    fn bind_axis_series(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<AxisSeriesBinding> {
        let local = self.local_identities();
        let (values, shape) = multiple(self.bind_columns(source)?, local, role)?;
        Ok((AxisValues::Numeric(values), shape))
    }
}

/// One numeric variable or explicit logical-column/matrix expansion.
pub trait NumericSeriesInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_series(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<SeriesBinding>;
}
impl NumericSeriesInput for usize {
    fn bind_series(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<SeriesBinding> {
        Ok((self.bind_numeric(source, role)?, None))
    }
}
impl NumericSeriesInput for NumericValues {
    fn bind_series(
        self,
        _: Option<&dyn ArraySource>,
        _: &'static str,
    ) -> BindingResult<SeriesBinding> {
        Ok((self, None))
    }
}
macro_rules! one_series {
    ($ty:ty) => {
        impl<T: ArrayElement + crate::binding::NumericElement> NumericSeriesInput for $ty {
            fn bind_series(
                self,
                source: Option<&dyn ArraySource>,
                role: &'static str,
            ) -> BindingResult<SeriesBinding> {
                Ok((self.bind_numeric(source, role)?, None))
            }
        }
    };
}
one_series!(ArrayView1<'_, T>);
one_series!((ArrayView1<'_, T>, ArrayView1<'_, bool>));
impl<T: ColumnsInput> NumericSeriesInput for T {
    fn bind_series(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<SeriesBinding> {
        let local = self.local_identities();
        multiple(self.bind_columns(source)?, local, role)
    }
}

fn cell_columns<T: Clone>(
    source: Option<&dyn ArraySource>,
    indices: &[usize],
    role: &'static str,
    read: impl Fn(&dyn ArraySource, usize) -> BindingResult<Vec<T>>,
) -> BindingResult<Vec<T>> {
    let first = *indices
        .first()
        .ok_or_else(|| binding(role, "select at least one column"))?;
    let source = crate::source::lookup(source, first, role)?;
    let rows = source.shape().0;
    let cells = rows
        .checked_mul(indices.len())
        .ok_or_else(|| binding(role, "cell count exceeds usize"))?;
    let mut columns = crate::snapshot::allocate(indices.len(), role)?;
    let mut seen = HashSet::new();
    seen.try_reserve(indices.len())
        .map_err(|source| crate::AdapterError::Allocation {
            operation: role,
            source,
        })?;
    for &index in indices {
        if !seen.insert(index) {
            return Err(binding(role, format!("duplicate column {index}")));
        }
        crate::source::lookup(Some(source), index, role)?;
        columns.push(read(source, index)?);
    }
    let mut values = crate::snapshot::allocate(cells, role)?;
    for row in 0..rows {
        for column in &columns {
            values.push(column[row].clone());
        }
    }
    Ok(values)
}
impl BooleanInput for &[usize] {
    fn raw_boolean(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<Raw<bool>> {
        Ok((
            role.into(),
            cell_columns(source, self, role, |source, index| {
                source.boolean_column(index, role)
            })?,
        ))
    }
    fn bind_boolean_repeated(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
        _: usize,
    ) -> BindingResult<BooleanValues> {
        self.bind_boolean(source, role)
    }
}
impl<const N: usize> BooleanInput for [usize; N] {
    fn raw_boolean(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<Raw<bool>> {
        self.as_slice().raw_boolean(source, role)
    }
    fn bind_boolean_repeated(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
        _: usize,
    ) -> BindingResult<BooleanValues> {
        self.bind_boolean(source, role)
    }
}
impl SourceRowsInput for &[usize] {
    fn raw_source_rows(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<Vec<usize>> {
        cell_columns(source, self, role, |source, index| {
            source.id_column(index, role)
        })
    }
    fn bind_source_rows(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<SourceRows> {
        Ok(SourceRows::new(self.raw_source_rows(source, role)?)?)
    }
}
impl<const N: usize> SourceRowsInput for [usize; N] {
    fn raw_source_rows(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<Vec<usize>> {
        self.as_slice().raw_source_rows(source, role)
    }
    fn bind_source_rows(
        self,
        source: Option<&dyn ArraySource>,
        role: &'static str,
    ) -> BindingResult<SourceRows> {
        self.as_slice().bind_source_rows(source, role)
    }
}

/// Numbers or literal strings aligned with a heatmap's records or grid.
pub trait AnnotationInput: sealed::Sealed + Sized {
    #[doc(hidden)]
    fn bind_annotations(self, source: Option<&dyn ArraySource>) -> BindingResult<AxisValues>;
}

impl<I: AxisInput> AnnotationInput for I {
    fn bind_annotations(self, source: Option<&dyn ArraySource>) -> BindingResult<AxisValues> {
        self.bind_axis(source, "annotation_values")
    }
}

impl<T: ArrayElement> AnnotationInput for ArrayView2<'_, T> {
    fn bind_annotations(self, _: Option<&dyn ArraySource>) -> BindingResult<AxisValues> {
        annotation_grid(self, None)
    }
}
impl<T: ArrayElement> AnnotationInput for (ArrayView2<'_, T>, ArrayView2<'_, bool>) {
    fn bind_annotations(self, _: Option<&dyn ArraySource>) -> BindingResult<AxisValues> {
        annotation_grid(self.0, Some(self.1))
    }
}

fn annotation_grid<T: ArrayElement>(
    grid: ArrayView2<'_, T>,
    validity: Option<ArrayView2<'_, bool>>,
) -> BindingResult<AxisValues> {
    const ROLE: &str = "annotation_values";
    if T::NUMERIC {
        Ok(AxisValues::Numeric(NumericValues::nullable(
            ROLE,
            crate::snapshot::values(grid, validity, ArrayElement::numeric, ROLE)?,
        )))
    } else if T::CATEGORY && !T::BOOLEAN {
        Ok(AxisValues::Category(CategoryValues::nullable(
            ROLE,
            crate::snapshot::values(grid, validity, |v| v.category().map(str::to_owned), ROLE)?,
        )?))
    } else {
        Err(unsupported::<T>(ROLE))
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

/// A width declaration or a logical width binding with its explicit unit.
pub trait BarWidthInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_bar_width(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<MarkWidth>;
}
impl sealed::Sealed for MarkWidth {}
impl BarWidthInput for MarkWidth {
    fn bind_bar_width(
        self,
        _: Option<&dyn ArraySource>,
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
        source: Option<&dyn ArraySource>,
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

/// A constant baseline or a logical baseline binding.
pub trait BaselineInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_baseline(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<Baseline>;
}
impl sealed::Sealed for Baseline {}
impl BaselineInput for Baseline {
    fn bind_baseline(
        self,
        _: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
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
                _: Option<&dyn ArraySource>,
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
    crate::data::DateValues,
    crate::data::TimeValues,
    crate::data::DurationValues,
);
impl<T: ArrayElement> BaselineInput for ArrayView1<'_, T> {
    fn bind_baseline(
        self,
        source: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<Baseline> {
        axis_baseline(self.bind_axis(source, role)?, expected, role)
    }
}
impl<T: ArrayElement> BaselineInput for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {
    fn bind_baseline(
        self,
        source: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<Baseline> {
        axis_baseline(self.bind_axis(source, role)?, expected, role)
    }
}
impl BaselineInput for usize {
    fn bind_baseline(
        self,
        source: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<Baseline> {
        axis_baseline(self.bind_axis(source, role)?, expected, role)
    }
}

/// A spacing rule or a logical gap binding with its explicit unit.
pub trait GapInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_gap(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: Option<usize>,
        role: &'static str,
    ) -> BindingResult<BarSpacing>;
}
impl sealed::Sealed for BarSpacing {}
impl GapInput for BarSpacing {
    fn bind_gap(
        self,
        _: Option<&dyn ArraySource>,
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
        source: Option<&dyn ArraySource>,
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

/// Waterfall stage measures: typed `WaterfallMeasure` slices or categorical string inputs.
pub trait MeasureInput: sealed::Sealed + Sized {
    #[doc(hidden)]
    fn bind_measures(
        self,
        source: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
        _: &'static str,
        _: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        Ok((self.to_vec(), None))
    }
}
impl MeasureInput for usize {
    fn bind_measures(
        self,
        source: Option<&dyn ArraySource>,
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
        _: Option<&dyn ArraySource>,
        role: &'static str,
        category: &CategoryValues,
    ) -> BindingResult<(
        Vec<lichtung_plot::plots::WaterfallMeasure>,
        Option<CategoryValues>,
    )> {
        parse_measure_categories(self, role, category)
    }
}
impl MeasureInput for ArrayView1<'_, &str> {
    fn bind_measures(
        self,
        source: Option<&dyn ArraySource>,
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
impl MeasureInput for ArrayView1<'_, String> {
    fn bind_measures(
        self,
        source: Option<&dyn ArraySource>,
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
impl MeasureInput for (ArrayView1<'_, &str>, ArrayView1<'_, bool>) {
    fn bind_measures(
        self,
        source: Option<&dyn ArraySource>,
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
impl MeasureInput for (ArrayView1<'_, String>, ArrayView1<'_, bool>) {
    fn bind_measures(
        self,
        source: Option<&dyn ArraySource>,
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
