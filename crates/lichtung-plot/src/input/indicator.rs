//! Closed semantic inputs for single-metric `Indicator` plots.

use num_rational::BigRational;

use crate::{
    data::{ExactInteger, IntegerValues},
    stats::Summary,
    units::{IntoUnit, Quantity, Unit},
    Error, NumericValues, Result,
};

/// Delta calculation mode for an `Indicator` plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Delta {
    /// Signed difference `value - reference` in the difference unit (`Unit::difference()`).
    Absolute,
    /// Dimensionless relative change `(value - reference) / reference`.
    Relative,
}

impl Delta {
    /// Canonical lowercase spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Absolute => "absolute",
            Self::Relative => "relative",
        }
    }

    /// Parse a canonical delta mode spelling (`"absolute"` or `"relative"`).
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "absolute" => Ok(Self::Absolute),
            "relative" => Ok(Self::Relative),
            _ => Err(Error::Data(
                format!(
                    "unknown indicator delta kind {name:?}; expected \"absolute\" or \"relative\""
                )
                .into(),
            )),
        }
    }
}

/// Explicit reduction required whenever an `Indicator` consumes an observation column.
///
/// Columns are never silently reduced to their first or last element.
#[derive(Debug, Clone, PartialEq)]
pub enum IndicatorReduction {
    /// Select the last valid (non-null, finite) observation in input order,
    /// retaining its exact original observation slot and optional `SourceRows` ID.
    LastValid,
    /// Reduce all valid observations with an existing summary estimator
    /// (`Mean`, `Median`, `Quantile`, `Sum`, or custom `Function`), retaining
    /// every contributing observation slot and optional `SourceRows` ID.
    Summary(Summary),
}

impl IndicatorReduction {
    /// Select the last valid (non-null, finite) observation in input order.
    #[must_use]
    pub const fn last_valid() -> Self {
        Self::LastValid
    }

    /// Reduce observations with an existing [`Summary`] estimator.
    #[must_use]
    pub const fn summary(summary: Summary) -> Self {
        Self::Summary(summary)
    }

    /// Reduce observations with their arithmetic mean.
    #[must_use]
    pub const fn mean() -> Self {
        Self::Summary(Summary::Mean)
    }

    /// Reduce observations with their sample median.
    #[must_use]
    pub const fn median() -> Self {
        Self::Summary(Summary::Median)
    }

    /// Reduce observations with the type-7 sample quantile at `q` in `[0, 1]`.
    pub fn quantile(q: f64) -> Result<Self> {
        let summary = Summary::Quantile(q);
        summary.validate()?;
        Ok(Self::Summary(summary))
    }

    /// Reduce observations with their sum (requires an additive unit when measured).
    #[must_use]
    pub const fn sum() -> Self {
        Self::Summary(Summary::Sum)
    }

    /// Borrow the underlying [`Summary`] when this reduction is a summary estimator.
    #[must_use]
    pub const fn as_summary(&self) -> Option<&Summary> {
        match self {
            Self::LastValid => None,
            Self::Summary(summary) => Some(summary),
        }
    }
}

impl From<Summary> for IndicatorReduction {
    fn from(summary: Summary) -> Self {
        Self::Summary(summary)
    }
}

/// Exact numeric scalar payload: binary64 float or arbitrary-precision integer.
#[derive(Debug, Clone, PartialEq)]
pub enum IndicatorNumberValue {
    /// Binary64 floating-point number.
    Float(f64),
    /// Arbitrary-precision exact integer (preserving values beyond `2^53`).
    Integer(ExactInteger),
}

impl IndicatorNumberValue {
    /// Validate finiteness and convert to an exact rational number.
    pub(crate) fn to_rational(&self) -> Result<BigRational> {
        match self {
            Self::Float(v) => {
                if !v.is_finite() {
                    return Err(Error::Data("indicator value must be finite".into()));
                }
                BigRational::from_float(*v)
                    .ok_or_else(|| Error::Data("indicator value must be finite".into()))
            }
            Self::Integer(int) => Ok(BigRational::from_integer(int.to_bigint())),
        }
    }

    /// Return the exact binary64 float if stored as float.
    #[must_use]
    pub const fn as_float(&self) -> Option<f64> {
        match self {
            Self::Float(v) => Some(*v),
            Self::Integer(_) => None,
        }
    }

    /// Return the exact integer if stored as an integer.
    #[must_use]
    pub const fn as_integer(&self) -> Option<&ExactInteger> {
        match self {
            Self::Float(_) => None,
            Self::Integer(v) => Some(v),
        }
    }

    /// Convert to a finite binary64 value, rounding exact integers once.
    pub(crate) fn to_f64(&self) -> Result<f64> {
        match self {
            Self::Float(v) => {
                if !v.is_finite() {
                    return Err(Error::Data("indicator value must be finite".into()));
                }
                Ok(*v)
            }
            Self::Integer(int) => {
                crate::units::Converter::round_rational(&BigRational::from_integer(int.to_bigint()))
            }
        }
    }
}

/// A single authored scalar observation, reference, or supplied delta for an `Indicator`.
///
/// Retains exact integers without premature `f64` rounding and preserves any attached
/// physical [`Unit`].
#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorScalar {
    value: IndicatorNumberValue,
    unit: Option<Unit>,
}

impl IndicatorScalar {
    /// Construct a finite floating-point scalar.
    pub fn new(value: f64) -> Result<Self> {
        if !value.is_finite() {
            return Err(Error::Data("indicator scalar must be finite".into()));
        }
        Ok(Self {
            value: IndicatorNumberValue::Float(value),
            unit: None,
        })
    }

    /// Construct an exact arbitrary-precision integer scalar.
    #[must_use]
    pub fn integer(value: impl Into<ExactInteger>) -> Self {
        Self {
            value: IndicatorNumberValue::Integer(value.into()),
            unit: None,
        }
    }

    /// Construct a scalar from a measured [`Quantity`].
    #[must_use]
    pub fn quantity(quantity: Quantity) -> Self {
        Self {
            value: IndicatorNumberValue::Float(quantity.value()),
            unit: Some(quantity.unit().clone()),
        }
    }

    /// Attach or verify a physical unit on this scalar.
    pub fn with_unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        let unit = unit.into_unit()?;
        if let Some(existing) = &self.unit {
            if !existing.accepts_declaration(&unit) {
                return Err(Error::Data(
                    format!(
                        "indicator scalar unit {:?} conflicts with declared unit {:?}",
                        existing.expression(),
                        unit.expression()
                    )
                    .into(),
                ));
            }
        }
        self.unit = Some(unit);
        Ok(self)
    }

    /// Borrow the underlying numeric payload.
    #[must_use]
    pub const fn value(&self) -> &IndicatorNumberValue {
        &self.value
    }

    /// Borrow the floating-point magnitude if stored as `Float`.
    #[must_use]
    pub const fn as_float(&self) -> Option<f64> {
        self.value.as_float()
    }

    /// Borrow the exact integer if stored as `Integer`.
    #[must_use]
    pub const fn as_integer(&self) -> Option<&ExactInteger> {
        self.value.as_integer()
    }

    /// Borrow the attached physical unit, if any.
    #[must_use]
    pub const fn get_unit(&self) -> Option<&Unit> {
        self.unit.as_ref()
    }

    /// Validate finiteness (used by fallible adapter/Python entry points).
    pub fn validate(&self) -> Result<()> {
        if let IndicatorNumberValue::Float(v) = self.value {
            if !v.is_finite() {
                return Err(Error::Data("indicator scalar must be finite".into()));
            }
        }
        Ok(())
    }
}

impl From<f64> for IndicatorScalar {
    fn from(value: f64) -> Self {
        Self {
            value: IndicatorNumberValue::Float(value),
            unit: None,
        }
    }
}

impl From<Quantity> for IndicatorScalar {
    fn from(quantity: Quantity) -> Self {
        Self::quantity(quantity)
    }
}

impl From<&Quantity> for IndicatorScalar {
    fn from(quantity: &Quantity) -> Self {
        Self::quantity(quantity.clone())
    }
}

impl From<ExactInteger> for IndicatorScalar {
    fn from(value: ExactInteger) -> Self {
        Self::integer(value)
    }
}

macro_rules! indicator_int_from {
    ($($ty:ty),+ $(,)?) => {$(
        impl From<$ty> for IndicatorScalar {
            fn from(value: $ty) -> Self {
                Self::integer(value)
            }
        }
    )+};
}
indicator_int_from!(i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);

/// Authored value or reference source: either a rank-0 scalar or a column with explicit reduction.
#[derive(Debug, Clone)]
pub(crate) enum IndicatorSource {
    Scalar(IndicatorScalar),
    NumericColumn {
        values: NumericValues,
        reduction: IndicatorReduction,
    },
    IntegerColumn {
        values: IntegerValues,
        reduction: IndicatorReduction,
    },
}

impl IndicatorSource {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Scalar(_) => 0,
            Self::NumericColumn { values, .. } => values.len(),
            Self::IntegerColumn { values, .. } => values.len(),
        }
    }

    pub(crate) const fn reduction(&self) -> Option<&IndicatorReduction> {
        match self {
            Self::Scalar(_) => None,
            Self::NumericColumn { reduction, .. } | Self::IntegerColumn { reduction, .. } => {
                Some(reduction)
            }
        }
    }

    pub(crate) fn is_column(&self) -> bool {
        !matches!(self, Self::Scalar(_))
    }

    pub(crate) fn unit(&self) -> Option<&Unit> {
        match self {
            Self::Scalar(scalar) => scalar.get_unit(),
            Self::NumericColumn { values, .. } => values.get_unit(),
            Self::IntegerColumn { .. } => None,
        }
    }
}

/// Closed semantic input for `Plot<kind::Indicator>`.
#[derive(Debug, Clone)]
pub(crate) enum IndicatorInput {
    /// Primary value mode, with optional explicit delta (and optional explicit reference).
    /// When `delta` is `Some(kind)` and `reference` is `None`, the reference defaults to
    /// the current preparation's resolved `value` — never any prior render or frame.
    Value {
        value: IndicatorSource,
        reference: Option<IndicatorSource>,
        delta: Option<Delta>,
    },
    /// Supplied precomputed delta-only mode: renders only `IndicatorDelta` without inventing a value.
    DeltaValue {
        delta: IndicatorScalar,
        kind: Delta,
        /// Records an invalid attempt to attach a reference/delta to a supplied-delta indicator.
        invalid_delta_edit: bool,
    },
}

impl IndicatorInput {
    pub(crate) fn row_len(&self) -> usize {
        match self {
            Self::Value {
                value, reference, ..
            } => {
                if value.is_column() {
                    value.len()
                } else if let Some(r) = reference {
                    r.len()
                } else {
                    0
                }
            }
            Self::DeltaValue { .. } => 0,
        }
    }

    pub(crate) const fn delta_kind(&self) -> Option<Delta> {
        match self {
            Self::Value { delta, .. } => *delta,
            Self::DeltaValue { kind, .. } => Some(*kind),
        }
    }

    pub(crate) const fn has_number(&self) -> bool {
        matches!(self, Self::Value { .. })
    }

    pub(crate) const fn has_delta(&self) -> bool {
        match self {
            Self::Value { delta, .. } => delta.is_some(),
            Self::DeltaValue { .. } => true,
        }
    }
}
