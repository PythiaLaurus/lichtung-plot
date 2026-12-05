//! Alpha bindings materialize native declarations exactly once at the binding call.
use crate::error::{binding, BindingResult};
use crate::input::sealed;
use crate::{
    binding::{ColumnInput, NumericInput},
    scales::{AlphaEncoding, AlphaValues},
};
use crate::{capture::Capture, data::DataSourceRef};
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
    fn bind_alpha_values(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<AlphaValues>;
}
impl AlphaValuesInput for AlphaValues {
    fn bind_alpha_values(
        self,
        _: Option<&DataFrame>,
        _: Option<&DataSourceRef>,
    ) -> BindingResult<AlphaValues> {
        Ok(self)
    }
}
impl<T: NumericInput> AlphaValuesInput for T {
    fn bind_alpha_values(
        self,
        source: Option<&DataFrame>,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<AlphaValues> {
        let capture = Capture::existing(source, reference);
        let values = capture.bind(self, 1, |input, source| input.bind_numeric(source, "Alpha"))?;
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
        rows: bool,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<AlphaEncoding>;
}
impl AlphaInput for AlphaEncoding {
    fn bind_alpha(
        self,
        _: Option<&DataFrame>,
        _: Option<usize>,
        _: usize,
        _: bool,
        _: Option<&DataSourceRef>,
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
        _: bool,
        _: Option<&DataSourceRef>,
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
        rows: bool,
        reference: Option<&DataSourceRef>,
    ) -> BindingResult<AlphaEncoding> {
        let native = self.native_slots();
        let copies = if native { 1 } else { copies };
        let values = expand(
            self.bind_alpha_values(source, reference)?,
            expected,
            copies,
            rows && !native,
        )?;
        Ok(AlphaEncoding::observations(values))
    }
}

pub(crate) fn expand(
    values: AlphaValues,
    expected: Option<usize>,
    copies: usize,
    rows: bool,
) -> BindingResult<AlphaValues> {
    if copies == 0 {
        return Err(binding("alpha", "no generated columns"));
    }
    if let Some(expected) = expected {
        crate::error::length("alpha", values.name(), expected / copies, values.len())?;
    }
    if rows || copies != 1 {
        Ok(values.repeat_rows(copies)?)
    } else {
        Ok(values)
    }
}

pub(crate) fn keys<I, S, B>(
    capture: &Capture<'_>,
    keys: I,
) -> BindingResult<Vec<crate::CategoryValues>>
where
    I: IntoIterator<Item = (S, B)>,
    S: AsRef<str>,
    B: ColumnInput,
{
    keys.into_iter()
        .map(|(field, input)| {
            let values = capture.bind(input, 1, |input, source| {
                let column = input.bind_column(source, "alpha selector")?;
                Ok(crate::CategoryValues::nullable(
                    column.name().as_str(),
                    crate::category::values(&column)?,
                )?)
            })?;
            Ok(values.with_field_name(field.as_ref()))
        })
        .collect()
}
