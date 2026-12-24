//! Exact positive affine maps for measured values and origin-aligned ticks.
//!
//! Store (a*x + b)/d once, including any common factors introduced by the
//! source and target. Neither coefficient is first rounded to binary64.

use super::binary::{signed_ratio, units};
use crate::{data::ExactInteger, Error, Result};
use num_bigint::{BigInt, BigUint, Sign};

pub(crate) struct ExactAffine {
    multiplier: BigInt,
    offset: BigInt,
    denominator: BigUint,
}

/// (center ± sqrt(square / divisor)) / denominator. The denominator
/// includes the 2^1074 binary64 grid factor, even after an affine map.
pub(crate) struct RootInterval {
    pub(crate) center: BigInt,
    pub(crate) denominator: BigUint,
    pub(crate) square: BigUint,
    pub(crate) divisor: BigUint,
}

impl RootInterval {
    pub(crate) fn endpoints(self) -> Result<(f64, f64)> {
        self.round_with(signed_ratio)
    }

    fn round_with(self, round: fn(BigInt, BigUint) -> Result<f64>) -> Result<(f64, f64)> {
        // In units of the smallest subnormal every rounding boundary is a
        // multiple of 1/2. Multiplying by the remaining integer denominator
        // preserves that property. Keep exact half steps and one extra bit
        // for a strict interior point so addition preserves ties.
        debug_assert!(self.denominator.trailing_zeros().is_some_and(|n| n >= 1074));
        let four_square = self.square << 2_usize;
        let twice = (&four_square / &self.divisor).sqrt();
        let between = &twice * &twice * self.divisor != four_square;
        let width = BigInt::from((twice << 1_usize) + u8::from(between));
        let center = self.center << 2_usize;
        let denominator = self.denominator << 2_usize;
        Ok((
            round(&center - &width, denominator.clone())?,
            round(center + width, denominator)?,
        ))
    }
}

pub(crate) enum Input {
    Integer(BigInt),
    Binary64(f64),
}

impl From<BigInt> for Input {
    fn from(value: BigInt) -> Self {
        Self::Integer(value)
    }
}

impl From<&ExactInteger> for Input {
    fn from(value: &ExactInteger) -> Self {
        Self::Integer(value.to_bigint())
    }
}

impl From<f64> for Input {
    fn from(value: f64) -> Self {
        Self::Binary64(value)
    }
}

impl ExactAffine {
    pub(crate) fn new(multiplier: BigInt, offset: BigInt, denominator: BigUint) -> Result<Self> {
        if multiplier.sign() != Sign::Plus || denominator == BigUint::ZERO {
            return Err(Error::Data("affine scale must be positive".into()));
        }
        Ok(Self {
            multiplier,
            offset,
            denominator,
        })
    }

    pub(crate) fn rational(&self, input: num_rational::BigRational) -> num_rational::BigRational {
        let (n, d) = input.into_raw();
        num_rational::BigRational::new(
            n * &self.multiplier + &d * &self.offset,
            d * BigInt::from(self.denominator.clone()),
        )
    }

    pub(crate) fn apply(&self, value: impl Into<Input>) -> Result<f64> {
        let (numerator, denominator) = match value.into() {
            Input::Integer(x) => (
                &self.multiplier * x + &self.offset,
                self.denominator.clone(),
            ),
            Input::Binary64(x) => {
                if x == 0.0 && self.offset == BigInt::ZERO {
                    return Ok(x);
                }
                // x = units(x) / 2^1074. Remove powers shared with that
                // denominator before multiplying or aligning the offset.
                let magnitude = units(x)?;
                let cancel = magnitude.trailing_zeros().unwrap_or(1074).min(1074);
                let shift = 1074 - cancel;
                (
                    &self.multiplier * (magnitude >> cancel) + (&self.offset << shift),
                    &self.denominator << shift,
                )
            }
        };
        Self::finish(numerator, denominator)
    }

    /// Apply the compiled map before rounding a rational model output.
    pub(crate) fn apply_ratio(
        &self,
        mut numerator: BigInt,
        denominator: &BigUint,
        difference: bool,
    ) -> Result<f64> {
        numerator *= &self.multiplier;
        if !difference && self.offset != BigInt::ZERO {
            numerator += &self.offset * BigInt::from(denominator.clone());
        }
        Self::finish(numerator, denominator * &self.denominator)
    }

    /// Scale the radicand before taking the root. This keeps the exact
    /// binary grid and avoids normalizing large rationals at every sample.
    pub(crate) fn interval(&self, mut values: RootInterval) -> Result<(f64, f64)> {
        values.center *= &self.multiplier;
        if self.offset != BigInt::ZERO {
            values.center += &self.offset * BigInt::from(values.denominator.clone());
        }
        values.denominator *= &self.denominator;
        values.square *= self.multiplier.magnitude().pow(2);
        values.round_with(Self::finish)
    }

    fn finish(numerator: BigInt, denominator: BigUint) -> Result<f64> {
        let exact_zero = numerator == BigInt::ZERO;
        let result = signed_ratio(numerator, denominator)?;
        if result == 0.0 && !exact_zero {
            return Err(Error::Data(
                "nonzero affine result underflows binary64".into(),
            ));
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::float_cmp,
        reason = "the results must be correctly rounded, with no tolerance"
    )]

    use super::*;

    fn map(a: i64, b: i64, d: u64) -> ExactAffine {
        ExactAffine::new(a.into(), b.into(), d.into()).unwrap()
    }

    #[test]
    fn original_integer_and_binary_operands_survive_until_final_rounding() {
        let third = map(1, 0, 3);
        let integer = ExactInteger::from((1_u64 << 53) + 1);
        assert_eq!(third.apply(&integer).unwrap(), 3_002_399_751_580_331.0);
        let tenth = map(1, 0, 10);
        assert_eq!(tenth.apply(3.0).unwrap().to_bits(), 0.3_f64.to_bits());
        assert_eq!(tenth.apply(-0.0).unwrap().to_bits(), (-0.0_f64).to_bits());
        // The binary64 operand 0.1 is strictly greater than the fraction 1/10.
        assert_eq!(map(10, -1, 1).apply(0.1).unwrap(), 2.0_f64.powi(-54));
        let celsius = map(5, -160, 9);
        assert_eq!(celsius.apply(32.0).unwrap().to_bits(), 0);
        assert_eq!(celsius.apply(-40.0).unwrap(), -40.0);
    }

    #[test]
    fn final_range_and_subnormal_ties_are_decided_on_the_exact_result() {
        let tenth = map(1, 0, 10);
        assert!(tenth.apply(f64::from_bits(5)).is_err());
        for bits in [15, 25] {
            assert_eq!(tenth.apply(f64::from_bits(bits)).unwrap().to_bits(), 2);
        }
        assert_eq!(
            map(1000, 0, 1).apply(f64::from_bits(1)).unwrap().to_bits(),
            1000
        );
        assert_eq!(map(1, 0, 1000).apply(1e308).unwrap(), 1e305);
        let max_integer: BigInt = (BigInt::from(1_u8) << 1024) - (BigInt::from(1_u8) << 971);
        let cancel = ExactAffine::new(2.into(), -max_integer, 1_u8.into()).unwrap();
        assert_eq!(cancel.apply(f64::MAX).unwrap(), f64::MAX);
        assert!(map(2, 0, 1).apply(f64::MAX).is_err());
        assert!(tenth.apply(f64::NAN).is_err());
        assert!(ExactAffine::new(1.into(), 0.into(), BigUint::ZERO).is_err());
        assert!(ExactAffine::new((-1).into(), 0.into(), 1_u8.into()).is_err());
    }
}
