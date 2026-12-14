//! Scientific tick identity returned by [`GuideHit::AxisTick`](super::GuideHit::AxisTick).

use crate::coordinates::{AxisRef, AxisValue};
use crate::data::RawKey;
use crate::formatting::NumericOperand;
use crate::numeric::operand::Operand;
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum TickValue {
    Axis(AxisValue),
    Mathematical(Operand),
    Category(RawKey),
}

/// One visible major or minor tick mark or label hit on an independent axis.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisTickHit {
    axis: AxisRef,
    is_minor: bool,
    source_index: usize,
    value: TickValue,
}

impl Eq for AxisTickHit {}

impl AxisTickHit {
    pub(crate) fn from_operand(
        axis: AxisRef,
        is_minor: bool,
        source_index: usize,
        operand: Operand,
    ) -> Result<Self> {
        operand.validate()?;
        let value = match operand {
            Operand::Binary64(bits) => TickValue::Axis(AxisValue::Numeric(f64::from_bits(bits))),
            operand @ (Operand::PowerOfTen(_) | Operand::Multiplicative(_)) => {
                TickValue::Mathematical(operand)
            }
        };
        Ok(Self {
            axis,
            is_minor,
            source_index,
            value,
        })
    }

    pub(crate) fn from_axis_value(
        axis: AxisRef,
        is_minor: bool,
        source_index: usize,
        value: AxisValue,
    ) -> Result<Self> {
        if let AxisValue::Numeric(number) = &value {
            if !number.is_finite() {
                return Err(Error::Data(
                    "axis tick hit numeric value must be finite".into(),
                ));
            }
        }
        Ok(Self {
            axis,
            is_minor,
            source_index,
            value: TickValue::Axis(value),
        })
    }

    pub(crate) const fn from_category(axis: AxisRef, source_index: usize, key: RawKey) -> Self {
        Self {
            axis,
            is_minor: false,
            source_index,
            value: TickValue::Category(key),
        }
    }

    /// Coordinate axis owning this tick.
    #[must_use]
    pub const fn axis(&self) -> &AxisRef {
        &self.axis
    }

    /// Whether this hit belongs to a minor tick rather than a major tick.
    #[must_use]
    pub const fn is_minor(&self) -> bool {
        self.is_minor
    }

    /// Zero-based occurrence index in the tick's original source order.
    ///
    /// Reversing the axis does not reorder indices; `TickGeneration::function`
    /// and explicit `MinorTicks::positions` retain their original declared slots
    /// across window, open-break, major-tick, sort, and deduplication filtering.
    #[must_use]
    pub const fn source_index(&self) -> usize {
        self.source_index
    }

    /// Original finite numeric or exact temporal value, when representable as an [`AxisValue`].
    ///
    /// Returns `None` for mathematical [`NumericOperand::PowerOfTen`] and
    /// [`NumericOperand::Multiplicative`] operands instead of rounding them via `powf`,
    /// and for categorical ticks (inspect those via [`Self::category_key`]).
    #[must_use]
    pub const fn value(&self) -> Option<&AxisValue> {
        match &self.value {
            TickValue::Axis(value) => Some(value),
            TickValue::Mathematical(_) | TickValue::Category(_) => None,
        }
    }

    /// Original lossless numeric operand, including mathematical powers of ten and
    /// anchored multiplicative lattice members.
    ///
    /// Returns `None` for temporal and categorical ticks.
    #[must_use]
    pub fn numeric_operand(&self) -> Option<NumericOperand<'_>> {
        match &self.value {
            TickValue::Axis(AxisValue::Numeric(value)) => Some(NumericOperand::Binary64(*value)),
            TickValue::Axis(_) | TickValue::Category(_) => None,
            TickValue::Mathematical(operand) => Some(operand.view()),
        }
    }

    /// Original category key in final explicit order before display aliasing.
    ///
    /// Returns `None` for numeric and temporal ticks. When `Some`, both
    /// [`Self::value`] and [`Self::numeric_operand`] return `None`.
    #[must_use]
    pub const fn category_key(&self) -> Option<&RawKey> {
        match &self.value {
            TickValue::Category(key) => Some(key),
            TickValue::Axis(_) | TickValue::Mathematical(_) => None,
        }
    }
}
