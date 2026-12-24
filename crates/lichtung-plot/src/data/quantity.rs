//! Shared authored quantity carriers used by bar width, baseline and gap.

use super::{ArrayValues, AxisValues, CellValues};
use crate::coordinates::AxisValue;
use crate::data::{Date, DateValues, Duration, DurationValues, NdArray, TimeValues, Timestamp};
use crate::{Error, NumericValues, Result};

/// Original scalar, aligned vector, matrix or independently keyed quantities.
///
/// The actual branch is preserved for readback; a length-one vector is still a
/// vector and is never silently broadcast as a scalar configuration.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum QuantityValues {
    /// One exact scalar.
    Scalar(AxisValue),
    /// One aligned native vector.
    Vector(AxisValues),
    /// One native rank-two array.
    Matrix(ArrayValues),
    /// One independent table keyed by the consumer's actual entity keys.
    Keyed(CellValues),
}

impl QuantityValues {
    /// Borrow the scalar branch.
    #[must_use]
    pub const fn get_scalar(&self) -> Option<&AxisValue> {
        match self {
            Self::Scalar(value) => Some(value),
            _ => None,
        }
    }

    /// Borrow the aligned vector branch.
    #[must_use]
    pub const fn get_vector(&self) -> Option<&AxisValues> {
        match self {
            Self::Vector(values) => Some(values),
            _ => None,
        }
    }

    /// Borrow the native matrix branch.
    #[must_use]
    pub const fn get_matrix(&self) -> Option<&ArrayValues> {
        match self {
            Self::Matrix(values) => Some(values),
            _ => None,
        }
    }

    /// Borrow the independently keyed table branch.
    #[must_use]
    pub const fn get_keyed(&self) -> Option<&CellValues> {
        match self {
            Self::Keyed(values) => Some(values),
            _ => None,
        }
    }

    /// Actual logical length, including missing slots.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Scalar(_) => 1,
            Self::Vector(values) => values.len(),
            Self::Matrix(values) => values.len(),
            Self::Keyed(values) => values.keys().len(),
        }
    }

    /// Whether no value is represented.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl PartialEq for QuantityValues {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Scalar(a), Self::Scalar(b)) => a == b,
            (Self::Vector(a), Self::Vector(b)) => a == b,
            (Self::Matrix(a), Self::Matrix(b)) => a == b,
            (Self::Keyed(a), Self::Keyed(b)) => a == b,
            _ => false,
        }
    }
}

impl From<AxisValue> for QuantityValues {
    fn from(value: AxisValue) -> Self {
        Self::Scalar(value)
    }
}
impl From<f64> for QuantityValues {
    fn from(value: f64) -> Self {
        Self::Scalar(AxisValue::Numeric(value))
    }
}
impl From<Date> for QuantityValues {
    fn from(value: Date) -> Self {
        Self::Scalar(AxisValue::Date(value))
    }
}
impl From<Timestamp> for QuantityValues {
    fn from(value: Timestamp) -> Self {
        Self::Scalar(AxisValue::Instant(value))
    }
}
impl From<Duration> for QuantityValues {
    fn from(value: Duration) -> Self {
        Self::Scalar(AxisValue::Duration(value))
    }
}
impl From<AxisValues> for QuantityValues {
    fn from(value: AxisValues) -> Self {
        Self::Vector(value)
    }
}
impl From<NumericValues> for QuantityValues {
    fn from(value: NumericValues) -> Self {
        Self::Vector(AxisValues::Numeric(value))
    }
}
impl From<DateValues> for QuantityValues {
    fn from(value: DateValues) -> Self {
        Self::Vector(AxisValues::Date(value))
    }
}
impl From<TimeValues> for QuantityValues {
    fn from(value: TimeValues) -> Self {
        Self::Vector(AxisValues::Instant(value))
    }
}
impl From<DurationValues> for QuantityValues {
    fn from(value: DurationValues) -> Self {
        Self::Vector(AxisValues::Duration(value))
    }
}
impl From<ArrayValues> for QuantityValues {
    fn from(value: ArrayValues) -> Self {
        Self::Matrix(value)
    }
}
impl From<NdArray<f64, 2>> for QuantityValues {
    fn from(value: NdArray<f64, 2>) -> Self {
        Self::Matrix(ArrayValues::F64D2(value))
    }
}
impl From<CellValues> for QuantityValues {
    fn from(value: CellValues) -> Self {
        Self::Keyed(value)
    }
}

// Keep this duplicate conversion separate from the root enum re-export path.
impl QuantityValues {
    /// Construct one numeric scalar quantity.
    pub fn numeric(value: f64) -> Result<Self> {
        if !value.is_finite() {
            return Err(Error::Data("quantity value must be finite".into()));
        }
        Ok(Self::Scalar(AxisValue::Numeric(value)))
    }
}
