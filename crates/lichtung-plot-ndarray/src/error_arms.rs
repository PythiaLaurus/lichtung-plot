//! Source-aware `ErrorArms` and `RangeErrors` bindings for `lichtung-plot-ndarray`.

use ndarray::ArrayView1;

use crate::binding::{
    ArrayElement, ArraySource, AxisInput, BooleanElement, BooleanInput, NumericInput, WithUnit,
};
use crate::capture::Capture;
use crate::coordinates::AxisValue;
use crate::data::{
    AxisValues, BooleanBinding, DataSourceRef, Date, DateValues, Duration, DurationValues,
    ErrorArms, QuantityValues, RangeErrors, TimeValues, Timestamp,
};
use crate::error::{binding, length, BindingResult};
use crate::input::sealed;
use crate::units::Unit;
use crate::{BooleanValues, CategoryValues, NumericValues};

impl sealed::Sealed for bool {}
impl sealed::Sealed for Date {}
impl sealed::Sealed for Timestamp {}
impl sealed::Sealed for Duration {}
impl sealed::Sealed for AxisValue {}
impl sealed::Sealed for QuantityValues {}
impl sealed::Sealed for BooleanBinding {}
impl sealed::Sealed for RangeErrors {}
impl sealed::Sealed for ErrorArms {}
impl sealed::Sealed for RangeErrorsSpec<'_> {}
impl sealed::Sealed for ErrorArmsSpec<'_> {}

/// Scalar magnitude/endpoint or source-bound vector operand for [`RangeErrorsSpec`].
pub trait QuantityInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_quantity(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<QuantityValues>;
}

fn check_quantity_alignment(
    quantity: &QuantityValues,
    expected: usize,
    role: &'static str,
) -> BindingResult<()> {
    match quantity {
        QuantityValues::Vector(axis) => length(role, axis.name(), expected, axis.len()),
        QuantityValues::Matrix(arr) => length(role, role, expected, arr.len()),
        _ => Ok(()),
    }
}

fn check_boolean_alignment(
    flag: &BooleanBinding,
    expected: usize,
    role: &'static str,
) -> BindingResult<()> {
    match flag {
        BooleanBinding::Values(values) => length(role, values.name(), expected, values.len()),
        BooleanBinding::Matrix(arr) => length(role, role, expected, arr.len()),
        _ => Ok(()),
    }
}

fn check_range_alignment(
    range: &RangeErrors,
    expected: usize,
    role: &'static str,
) -> BindingResult<()> {
    if let Some(v) = range.get_symmetric() {
        check_quantity_alignment(v, expected, role)?;
    }
    if let Some((m, p)) = range.get_offsets() {
        check_quantity_alignment(m, expected, role)?;
        check_quantity_alignment(p, expected, role)?;
    }
    if let Some((lo, hi)) = range.get_endpoints() {
        check_quantity_alignment(lo, expected, role)?;
        check_quantity_alignment(hi, expected, role)?;
    }
    if let Some(lo) = range.get_lower_only() {
        check_boolean_alignment(lo, expected, role)?;
    }
    if let Some(hi) = range.get_upper_only() {
        check_boolean_alignment(hi, expected, role)?;
    }
    Ok(())
}

impl QuantityInput for f64 {
    fn bind_quantity(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        _: usize,
        _: &'static str,
    ) -> BindingResult<QuantityValues> {
        Ok(QuantityValues::Scalar(AxisValue::Numeric(self)))
    }
}
impl QuantityInput for Date {
    fn bind_quantity(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        _: usize,
        _: &'static str,
    ) -> BindingResult<QuantityValues> {
        Ok(QuantityValues::Scalar(AxisValue::Date(self)))
    }
}
impl QuantityInput for Timestamp {
    fn bind_quantity(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        _: usize,
        _: &'static str,
    ) -> BindingResult<QuantityValues> {
        Ok(QuantityValues::Scalar(AxisValue::Instant(self)))
    }
}
impl QuantityInput for Duration {
    fn bind_quantity(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        _: usize,
        _: &'static str,
    ) -> BindingResult<QuantityValues> {
        Ok(QuantityValues::Scalar(AxisValue::Duration(self)))
    }
}
impl QuantityInput for AxisValue {
    fn bind_quantity(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        _: usize,
        _: &'static str,
    ) -> BindingResult<QuantityValues> {
        Ok(QuantityValues::Scalar(self))
    }
}
impl QuantityInput for QuantityValues {
    fn bind_quantity(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<QuantityValues> {
        check_quantity_alignment(&self, expected, role)?;
        Ok(self)
    }
}

fn bind_axis_quantity(
    input: impl AxisInput,
    source: Option<&dyn ArraySource>,
    reference: Option<&DataSourceRef>,
    expected: usize,
    role: &'static str,
) -> BindingResult<QuantityValues> {
    let capture = Capture::existing(source, reference);
    let axis = capture.bind(input, 1, |i, s| i.bind_axis(s, role))?;
    length(role, axis.name(), expected, axis.len())?;
    Ok(QuantityValues::Vector(axis))
}

macro_rules! direct_quantity_axis {
    ($($ty:ty),+ $(,)?) => {$(
        impl QuantityInput for $ty {
            fn bind_quantity(
                self,
                source: Option<&dyn ArraySource>,
                reference: Option<&DataSourceRef>,
                expected: usize,
                role: &'static str,
            ) -> BindingResult<QuantityValues> {
                bind_axis_quantity(self, source, reference, expected, role)
            }
        }
    )+};
}
direct_quantity_axis!(
    usize,
    AxisValues,
    NumericValues,
    CategoryValues,
    DateValues,
    TimeValues,
    DurationValues,
);

impl<T: ArrayElement> QuantityInput for ArrayView1<'_, T> {
    fn bind_quantity(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<QuantityValues> {
        bind_axis_quantity(self, source, reference, expected, role)
    }
}
impl<T: ArrayElement> QuantityInput for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {
    fn bind_quantity(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<QuantityValues> {
        bind_axis_quantity(self, source, reference, expected, role)
    }
}
impl<I: NumericInput> QuantityInput for WithUnit<I> {
    fn bind_quantity(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<QuantityValues> {
        bind_axis_quantity(self, source, reference, expected, role)
    }
}

/// Fixed Boolean or aligned source Boolean selector for [`RangeErrorsSpec`] limit flags.
pub trait BooleanBindingInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_boolean_flag(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<BooleanBinding>;
}

impl BooleanBindingInput for bool {
    fn bind_boolean_flag(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        _: usize,
        _: &'static str,
    ) -> BindingResult<BooleanBinding> {
        Ok(BooleanBinding::Fixed(self))
    }
}
impl BooleanBindingInput for BooleanBinding {
    fn bind_boolean_flag(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<BooleanBinding> {
        check_boolean_alignment(&self, expected, role)?;
        Ok(self)
    }
}

fn bind_boolean_values(
    input: impl BooleanInput,
    source: Option<&dyn ArraySource>,
    reference: Option<&DataSourceRef>,
    expected: usize,
    role: &'static str,
) -> BindingResult<BooleanBinding> {
    if input.cell_shape().is_some() || input.selected_columns().is_some() {
        return Err(binding(
            role,
            "expected one Boolean variable, not a cell grid",
        ));
    }
    let capture = Capture::existing(source, reference);
    let values = capture.bind(input, 1, |i, s| i.bind_boolean(s, role))?;
    length(role, values.name(), expected, values.len())?;
    Ok(BooleanBinding::Values(values))
}

impl BooleanBindingInput for usize {
    fn bind_boolean_flag(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<BooleanBinding> {
        bind_boolean_values(self, source, reference, expected, role)
    }
}
impl BooleanBindingInput for BooleanValues {
    fn bind_boolean_flag(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<BooleanBinding> {
        bind_boolean_values(self, source, reference, expected, role)
    }
}
impl<T: ArrayElement + BooleanElement> BooleanBindingInput for ArrayView1<'_, T> {
    fn bind_boolean_flag(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<BooleanBinding> {
        bind_boolean_values(self, source, reference, expected, role)
    }
}
impl<T: ArrayElement + BooleanElement> BooleanBindingInput
    for (ArrayView1<'_, T>, ArrayView1<'_, bool>)
{
    fn bind_boolean_flag(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<BooleanBinding> {
        bind_boolean_values(self, source, reference, expected, role)
    }
}

type QuantityBinder<'a> = Box<
    dyn FnOnce(
            Option<&dyn ArraySource>,
            Option<&DataSourceRef>,
            usize,
            &'static str,
        ) -> BindingResult<QuantityValues>
        + 'a,
>;
type BooleanBinder<'a> = Box<
    dyn FnOnce(
            Option<&dyn ArraySource>,
            Option<&DataSourceRef>,
            usize,
            &'static str,
        ) -> BindingResult<BooleanBinding>
        + 'a,
>;

enum RangeSpecKind<'a> {
    Symmetric(QuantityBinder<'a>),
    Offsets(QuantityBinder<'a>, QuantityBinder<'a>),
    Endpoints(QuantityBinder<'a>, QuantityBinder<'a>),
}

/// Source-aware builder for one axis's [`RangeErrors`] declaration.
///
/// Operands may mix scalar values (`f64`, `Duration`, `Timestamp`, `Date`), direct
/// ndarray views, [`WithUnit`] inputs, and source column indices (`usize`).
pub struct RangeErrorsSpec<'a> {
    kind: RangeSpecKind<'a>,
    lower_only: Option<BooleanBinder<'a>>,
    upper_only: Option<BooleanBinder<'a>>,
    unit: Option<Unit>,
}

impl<'a> RangeErrorsSpec<'a> {
    /// Symmetric nonnegative offset magnitude on both sides of the center.
    #[must_use]
    pub fn symmetric(value: impl QuantityInput + 'a) -> Self {
        Self {
            kind: RangeSpecKind::Symmetric(Box::new(move |s, rf, n, r| {
                value.bind_quantity(s, rf, n, r)
            })),
            lower_only: None,
            upper_only: None,
            unit: None,
        }
    }

    /// Separate nonnegative lower (`minus`) and upper (`plus`) offset magnitudes.
    #[must_use]
    pub fn offsets(minus: impl QuantityInput + 'a, plus: impl QuantityInput + 'a) -> Self {
        Self {
            kind: RangeSpecKind::Offsets(
                Box::new(move |s, rf, n, r| minus.bind_quantity(s, rf, n, r)),
                Box::new(move |s, rf, n, r| plus.bind_quantity(s, rf, n, r)),
            ),
            lower_only: None,
            upper_only: None,
            unit: None,
        }
    }

    /// Explicit lower and upper interval endpoints in the axis domain.
    #[must_use]
    pub fn endpoints(lower: impl QuantityInput + 'a, upper: impl QuantityInput + 'a) -> Self {
        Self {
            kind: RangeSpecKind::Endpoints(
                Box::new(move |s, rf, n, r| lower.bind_quantity(s, rf, n, r)),
                Box::new(move |s, rf, n, r| upper.bind_quantity(s, rf, n, r)),
            ),
            lower_only: None,
            upper_only: None,
            unit: None,
        }
    }

    /// Declare both lower-limit and upper-limit censoring flags.
    #[must_use]
    pub fn limits(
        mut self,
        lower_only: impl BooleanBindingInput + 'a,
        upper_only: impl BooleanBindingInput + 'a,
    ) -> Self {
        self.lower_only = Some(Box::new(move |s, rf, n, r| {
            lower_only.bind_boolean_flag(s, rf, n, r)
        }));
        self.upper_only = Some(Box::new(move |s, rf, n, r| {
            upper_only.bind_boolean_flag(s, rf, n, r)
        }));
        self
    }

    /// Declare a lower-limit censoring flag.
    #[must_use]
    pub fn lower_only(mut self, lower_only: impl BooleanBindingInput + 'a) -> Self {
        self.lower_only = Some(Box::new(move |s, rf, n, r| {
            lower_only.bind_boolean_flag(s, rf, n, r)
        }));
        self
    }

    /// Declare an upper-limit censoring flag.
    #[must_use]
    pub fn upper_only(mut self, upper_only: impl BooleanBindingInput + 'a) -> Self {
        self.upper_only = Some(Box::new(move |s, rf, n, r| {
            upper_only.bind_boolean_flag(s, rf, n, r)
        }));
        self
    }

    /// Declare a fallback physical unit for unitless scalar or vector operands.
    #[must_use]
    pub fn unit(mut self, unit: Unit) -> Self {
        self.unit = Some(unit);
        self
    }

    /// Clear any fallback physical unit.
    #[must_use]
    pub fn clear_unit(mut self) -> Self {
        self.unit = None;
        self
    }
}

/// Core [`RangeErrors`] or source-aware [`RangeErrorsSpec`] for one errorbar axis.
pub trait RangeErrorsInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_range_errors(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<RangeErrors>;
}

impl RangeErrorsInput for RangeErrors {
    fn bind_range_errors(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<RangeErrors> {
        check_range_alignment(&self, expected, role)?;
        Ok(self)
    }
}

impl RangeErrorsInput for RangeErrorsSpec<'_> {
    fn bind_range_errors(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
        role: &'static str,
    ) -> BindingResult<RangeErrors> {
        let mut range = match self.kind {
            RangeSpecKind::Symmetric(f) => {
                RangeErrors::symmetric(f(source, reference, expected, role)?)
            }
            RangeSpecKind::Offsets(m, p) => RangeErrors::offsets(
                m(source, reference, expected, role)?,
                p(source, reference, expected, role)?,
            ),
            RangeSpecKind::Endpoints(lo, hi) => RangeErrors::endpoints(
                lo(source, reference, expected, role)?,
                hi(source, reference, expected, role)?,
            ),
        };
        if let Some(lo) = self.lower_only {
            range = range.lower_only(lo(source, reference, expected, role)?);
        }
        if let Some(hi) = self.upper_only {
            range = range.upper_only(hi(source, reference, expected, role)?);
        }
        if let Some(unit) = self.unit {
            range = range.unit(unit)?;
        }
        Ok(range)
    }
}

type RangeBinder<'a> = Box<
    dyn FnOnce(
            Option<&dyn ArraySource>,
            Option<&DataSourceRef>,
            usize,
            &'static str,
        ) -> BindingResult<RangeErrors>
        + 'a,
>;

/// Source-aware builder for composite horizontal, vertical, or dual-axis [`ErrorArms`].
pub struct ErrorArmsSpec<'a> {
    x: Option<RangeBinder<'a>>,
    y: Option<RangeBinder<'a>>,
}

impl<'a> ErrorArmsSpec<'a> {
    /// Horizontal (X-axis) error arms.
    #[must_use]
    pub fn horizontal(x: impl RangeErrorsInput + 'a) -> Self {
        Self {
            x: Some(Box::new(move |s, rf, n, r| {
                x.bind_range_errors(s, rf, n, r)
            })),
            y: None,
        }
    }

    /// Vertical (Y-axis) error arms.
    #[must_use]
    pub fn vertical(y: impl RangeErrorsInput + 'a) -> Self {
        Self {
            x: None,
            y: Some(Box::new(move |s, rf, n, r| {
                y.bind_range_errors(s, rf, n, r)
            })),
        }
    }

    /// Simultaneous horizontal (X-axis) and vertical (Y-axis) error arms.
    #[must_use]
    pub fn both(x: impl RangeErrorsInput + 'a, y: impl RangeErrorsInput + 'a) -> Self {
        Self {
            x: Some(Box::new(move |s, rf, n, r| {
                x.bind_range_errors(s, rf, n, r)
            })),
            y: Some(Box::new(move |s, rf, n, r| {
                y.bind_range_errors(s, rf, n, r)
            })),
        }
    }
}

/// Core [`ErrorArms`] or source-aware [`ErrorArmsSpec`] accepted by `Errorbar::new` and
/// `Errorbar::from_data`.
pub trait ErrorArmsInput: sealed::Sealed {
    #[doc(hidden)]
    fn bind_error_arms(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
    ) -> BindingResult<ErrorArms>;
}

impl ErrorArmsInput for ErrorArms {
    fn bind_error_arms(
        self,
        _: Option<&dyn ArraySource>,
        _: Option<&DataSourceRef>,
        expected: usize,
    ) -> BindingResult<ErrorArms> {
        if let Some(x) = self.get_x() {
            check_range_alignment(x, expected, "x error")?;
        }
        if let Some(y) = self.get_y() {
            check_range_alignment(y, expected, "y error")?;
        }
        Ok(self)
    }
}

impl ErrorArmsInput for ErrorArmsSpec<'_> {
    fn bind_error_arms(
        self,
        source: Option<&dyn ArraySource>,
        reference: Option<&DataSourceRef>,
        expected: usize,
    ) -> BindingResult<ErrorArms> {
        match (self.x, self.y) {
            (Some(x), Some(y)) => Ok(ErrorArms::both(
                x(source, reference, expected, "x error")?,
                y(source, reference, expected, "y error")?,
            )),
            (Some(x), None) => Ok(ErrorArms::horizontal(x(
                source, reference, expected, "x error",
            )?)),
            (None, Some(y)) => Ok(ErrorArms::vertical(y(
                source, reference, expected, "y error",
            )?)),
            (None, None) => Err(binding(
                "error arms",
                "error arms require at least one axis",
            )),
        }
    }
}
