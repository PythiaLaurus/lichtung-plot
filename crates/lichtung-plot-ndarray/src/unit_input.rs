//! Unit declarations on individual numeric inputs retain selector provenance.
use crate::{
    binding::{AxisInput, NumericInput, NumericSeriesInput},
    data::AxisValues,
    error::BindingResult,
    input::{sealed::Sealed, SeriesBinding},
    units::{IntoUnit, Unit},
    NumericValues,
};

/// A single numeric input with a source declaration. See [`with_unit`].
pub struct WithUnit<I> {
    input: I,
    unit: Unit,
}

/// Declare a source unit for a numeric selector or vector before binding it to a role.
/// Original keys, validity and row repetition use the same rules as the wrapped input.
pub fn with_unit<I: NumericInput>(input: I, unit: impl IntoUnit) -> crate::Result<WithUnit<I>> {
    Ok(WithUnit {
        input,
        unit: unit.into_unit()?,
    })
}

impl<I: NumericInput> Sealed for WithUnit<I> {
    fn native_slots(&self) -> bool {
        self.input.native_slots()
    }
    fn selected_index(&self) -> Option<usize> {
        self.input.selected_index()
    }
}

impl<I: NumericInput> NumericInput for WithUnit<I> {
    fn raw_numeric(
        self,
        _: Option<&dyn crate::binding::ArraySource>,
        role: &'static str,
    ) -> BindingResult<(String, Vec<Option<f64>>)> {
        Err(crate::error::binding(
            role,
            "a raw vector cannot preserve physical units",
        ))
    }
    fn bind_numeric(
        self,
        source: Option<&dyn crate::binding::ArraySource>,
        role: &'static str,
    ) -> BindingResult<NumericValues> {
        Ok(self.input.bind_numeric(source, role)?.unit(self.unit)?)
    }
    fn bind_numeric_repeated(
        self,
        source: Option<&dyn crate::binding::ArraySource>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<NumericValues> {
        Ok(self
            .input
            .bind_numeric_repeated(source, role, copies)?
            .unit(self.unit)?)
    }
}

impl<I: NumericInput> NumericSeriesInput for WithUnit<I> {
    fn bind_series(
        self,
        source: Option<&dyn crate::binding::ArraySource>,
        role: &'static str,
    ) -> BindingResult<SeriesBinding> {
        Ok((self.bind_numeric(source, role)?, None))
    }
}

impl<I: NumericInput> crate::binding::AxisSeriesInput for WithUnit<I> {
    fn bind_axis_series(
        self,
        source: Option<&dyn crate::source::ArraySource>,
        role: &'static str,
    ) -> BindingResult<crate::input::AxisSeriesBinding> {
        Ok((self.bind_axis(source, role)?, None))
    }
}

impl<I: NumericInput> AxisInput for WithUnit<I> {
    fn bind_axis(
        self,
        source: Option<&dyn crate::binding::ArraySource>,
        role: &'static str,
    ) -> BindingResult<AxisValues> {
        Ok(AxisValues::Numeric(self.bind_numeric(source, role)?))
    }
    fn bind_axis_repeated(
        self,
        source: Option<&dyn crate::binding::ArraySource>,
        role: &'static str,
        copies: usize,
    ) -> BindingResult<AxisValues> {
        Ok(AxisValues::Numeric(
            self.bind_numeric_repeated(source, role, copies)?,
        ))
    }
}

pub(crate) type ColumnUnits = Vec<Option<Unit>>;

pub(crate) fn declare(values: NumericValues, unit: Option<&Unit>) -> BindingResult<NumericValues> {
    match unit {
        Some(unit) => Ok(values.unit(unit.clone())?),
        None => Ok(values),
    }
}

pub(crate) fn wide(values: NumericValues, units: ColumnUnits) -> BindingResult<NumericValues> {
    if units.is_empty() {
        return Ok(values);
    }
    Ok(values.with_column_units(units)?)
}

pub(crate) fn same_unit(left: Option<&Unit>, right: Option<&Unit>) -> bool {
    match (left, right) {
        (Some(a), Some(b)) => a.same_representation(b),
        (None, None) => true,
        _ => false,
    }
}
