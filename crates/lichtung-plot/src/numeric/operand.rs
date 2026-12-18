//! One retained representation for ordinary and mathematical numeric operands.

use super::{
    decimal::{ExactDecimal, ResolvedFormat},
    lattice::LatticeOperand,
    power::{certified::PowerFormatter, Log10Operand},
};
use crate::{data::ExactInteger, Error, Result};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Operand {
    Binary64(u64),
    Integer(ExactInteger),
    Decimal {
        coefficient: ExactInteger,
        scale: i32,
    },
    PowerOfTen(u64),
    Multiplicative(Arc<LatticeOperand>),
}

impl From<ExactInteger> for Operand {
    fn from(value: ExactInteger) -> Self {
        Self::Integer(value)
    }
}

impl Operand {
    pub(crate) fn binary64(&self) -> Result<f64> {
        if let Self::Binary64(bits) = self {
            Ok(f64::from_bits(*bits))
        } else {
            Err(Error::Render(
                "ordinary numeric consumer received a mathematical operand".into(),
            ))
        }
    }
    pub(crate) fn number(value: f64, power: bool) -> Self {
        if power {
            Self::PowerOfTen(value.to_bits())
        } else {
            Self::Binary64(value.to_bits())
        }
    }
    pub(crate) fn view(&self) -> super::context::NumericOperand<'_> {
        match self {
            Self::Binary64(bits) => super::context::NumericOperand::Binary64(f64::from_bits(*bits)),
            Self::Integer(value) => super::context::NumericOperand::Integer(value),
            Self::Decimal { coefficient, scale } => super::context::NumericOperand::Decimal {
                coefficient,
                scale: *scale,
            },
            Self::PowerOfTen(bits) => super::context::NumericOperand::PowerOfTen {
                exponent: f64::from_bits(*bits),
            },
            Self::Multiplicative(value) => super::context::NumericOperand::Multiplicative {
                anchor: f64::from_bits(value.anchor_bits),
                ratio: f64::from_bits(value.ratio_bits),
                index: &value.index_text,
            },
        }
    }
    pub(crate) fn validate(&self) -> Result<()> {
        match self {
            Self::Binary64(bits) | Self::PowerOfTen(bits) if !f64::from_bits(*bits).is_finite() => {
                Err(Error::Data(
                    "numeric presentation members must be finite operands".into(),
                ))
            }
            _ => Ok(()),
        }
    }
    pub(crate) fn negative(&self) -> bool {
        match self {
            Self::Binary64(bits) => bits >> 63 != 0,
            Self::Integer(value)
            | Self::Decimal {
                coefficient: value, ..
            } => value.is_negative(),
            Self::PowerOfTen(_) | Self::Multiplicative(_) => false,
        }
    }
    // Mixed columns can represent one number in different ways. Keep structural
    // equality for occurrence identity, but compare original values for collisions.
    pub(super) fn scientifically_equal(&self, other: &Self) -> Result<bool> {
        if self == other {
            return Ok(true);
        }
        match (self, other) {
            (Self::Binary64(a), Self::Binary64(b)) | (Self::PowerOfTen(a), Self::PowerOfTen(b)) => {
                Ok(a & !(1_u64 << 63) == 0 && b & !(1_u64 << 63) == 0)
            }
            (Self::Integer(_), Self::Integer(_))
            | (Self::PowerOfTen(_) | Self::Multiplicative(_), _)
            | (_, Self::PowerOfTen(_) | Self::Multiplicative(_)) => Ok(false),
            _ => {
                let format = ResolvedFormat::default();
                let a = self.ordinary_decimal(&format)?;
                let b = other.ordinary_decimal(&format)?;
                Ok((a.negative == b.negative || a.coefficient.bits() == 0)
                    && a.compare_abs(&b)?.is_eq())
            }
        }
    }

    pub(super) fn ordinary_decimal(&self, format: &ResolvedFormat<'_>) -> Result<ExactDecimal> {
        match self {
            Self::Binary64(bits) => super::decimal::finite_operand(f64::from_bits(*bits), format),
            Self::Integer(value) => ExactDecimal::scaled_integer(value, 0, format),
            Self::Decimal { coefficient, scale } => {
                ExactDecimal::scaled_integer(coefficient, *scale, format)
            }
            Self::PowerOfTen(_) | Self::Multiplicative(_) => Err(Error::Render(
                "ordinary numeric conversion received a symbolic operand".into(),
            )),
        }
    }

    pub(crate) fn format(
        &self,
        format: &ResolvedFormat<'_>,
        formatter: &mut PowerFormatter,
    ) -> Result<String> {
        match self {
            Self::Binary64(_) | Self::Integer(_) | Self::Decimal { .. } => {
                self.ordinary_decimal(format)?.format(format)
            }
            Self::PowerOfTen(bits) => Ok(formatter
                .format(
                    &Log10Operand::new(f64::from_bits(*bits), format.decimal_scale)?,
                    format,
                )?
                .text),
            Self::Multiplicative(value) => formatter.format_lattice(value, format),
        }
    }
}
