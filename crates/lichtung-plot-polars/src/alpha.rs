//! Alpha bindings materialize native declarations exactly once at the binding call.
use crate::error::{binding, BindingResult};
use crate::input::sealed;
use crate::{
    binding::{ColumnInput, NumericInput},
    scales::{AlphaEncoding, AlphaValues},
};
use polars_core::prelude::DataFrame;

impl sealed::Sealed for AlphaEncoding {
    fn native_slots(&self) -> bool {
        true
    }
}
impl sealed::Sealed for AlphaValues {
    fn native_slots(&self) -> bool {
        true
    }
}
impl sealed::Sealed for f64 {}

/// Numeric opacity variables or already-materialized native mapping values.
pub trait AlphaValuesInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_alpha_values(self, source: Option<&DataFrame>) -> BindingResult<AlphaValues>;
}
impl AlphaValuesInput for AlphaValues {
    fn bind_alpha_values(self, _: Option<&DataFrame>) -> BindingResult<AlphaValues> {
        Ok(self)
    }
}
impl<T: NumericInput> AlphaValuesInput for T {
    fn bind_alpha_values(self, source: Option<&DataFrame>) -> BindingResult<AlphaValues> {
        let values = self.bind_numeric(source, "Alpha")?;
        Ok(AlphaValues::try_from(values)?)
    }
}
/// Observation coefficients or fixed opacity or an already-native alpha encoding, with native unit validation retained.
pub trait AlphaInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_alpha(
        self,
        source: Option<&DataFrame>,
        expected: Option<usize>,
        copies: usize,
    ) -> BindingResult<AlphaEncoding>;
}
impl AlphaInput for AlphaEncoding {
    fn bind_alpha(
        self,
        _: Option<&DataFrame>,
        _: Option<usize>,
        _: usize,
    ) -> BindingResult<AlphaEncoding> {
        Ok(self)
    }
}
impl AlphaInput for f64 {
    fn bind_alpha(
        self,
        _: Option<&DataFrame>,
        _: Option<usize>,
        _: usize,
    ) -> BindingResult<AlphaEncoding> {
        Ok(AlphaEncoding::fixed(self)?)
    }
}
impl<T: AlphaValuesInput> AlphaInput for T {
    fn bind_alpha(
        self,
        source: Option<&DataFrame>,
        expected: Option<usize>,
        copies: usize,
    ) -> BindingResult<AlphaEncoding> {
        let copies = if self.native_slots() { 1 } else { copies };
        let values = expand(self.bind_alpha_values(source)?, expected, copies)?;
        Ok(AlphaEncoding::observations(values))
    }
}

pub(crate) fn expand(
    values: AlphaValues,
    expected: Option<usize>,
    copies: usize,
) -> BindingResult<AlphaValues> {
    if copies == 0 {
        return Err(binding("alpha", "no generated columns"));
    }
    if let Some(expected) = expected {
        crate::error::length("alpha", values.name(), expected / copies, values.len())?;
    }
    if copies == 1 {
        Ok(values)
    } else {
        Ok(values.select((0..values.len()).flat_map(|row| std::iter::repeat_n(row, copies)))?)
    }
}

pub(crate) fn keys<I, S, B>(
    source: Option<&DataFrame>,
    keys: I,
) -> BindingResult<Vec<crate::CategoryValues>>
where
    I: IntoIterator<Item = (S, B)>,
    S: AsRef<str>,
    B: ColumnInput,
{
    keys.into_iter()
        .map(|(field, binding)| {
            let column = binding.bind_column(source, "alpha selector")?;
            Ok(crate::CategoryValues::nullable(
                field.as_ref(),
                crate::category::values(&column)?,
            )?)
        })
        .collect()
}
