//! Evaluate captured observations with fixed-size arithmetic in the usual
//! case. Retain two rounding remainders per coefficient: one can be consumed
//! by cancellation against the intercept or an almost exact fitted value.
//! Fall back to the rational model if a rounding boundary remains in doubt.

use super::OlsFit;
use crate::numeric::binary::{signed_ratio, units};
use crate::Result;
use num_bigint::BigInt;

fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let sum = a + b;
    let part = sum - a;
    (sum, (a - (sum - part)) + (b - part))
}

pub(super) struct Tails {
    intercept: [f64; 2],
    slope: [f64; 2],
    exact: bool,
}

impl Tails {
    pub(super) fn new(fit: &OlsFit) -> Result<Self> {
        let m = &fit.moments;
        let intercept = &m.intercept_numerator - units(fit.intercept)? * &m.xx;
        let slope = (&m.xy << 1074_usize) - units(fit.slope)? * &m.xx;
        let denominator = m.xx.magnitude() << 1074_usize;
        let split = |tail: BigInt| -> Result<_> {
            let first = signed_ratio(tail.clone(), denominator.clone())?;
            let second = signed_ratio(tail - units(first)? * &m.xx, denominator.clone())?;
            Ok([first, second])
        };
        Ok(Self {
            exact: intercept == BigInt::ZERO && slope == BigInt::ZERO,
            intercept: split(intercept)?,
            slope: split(slope)?,
        })
    }

    pub(super) fn evaluate(&self, fit: &OlsFit, x: f64, y: f64) -> Option<(f64, f64)> {
        if self.exact {
            let (delta, tail) = two_sum(y, -fit.intercept);
            if tail == 0. {
                let value = fit.slope.mul_add(x, fit.intercept);
                let residual = (-fit.slope).mul_add(x, delta);
                return (value.is_finite() && residual.is_finite()).then_some((value, residual));
            }
        }

        // Keep the rounded product, sum and their errors separate. Fold
        // only the smallest terms with ordinary rounding.
        let product = fit.slope * x;
        let (value, addition) = two_sum(fit.intercept, product);
        let (mid, e1) = two_sum(addition, fit.slope.mul_add(x, -product));
        let (mid, e2) = two_sum(mid, self.intercept[0]);
        let partial = self.slope[0] * x;
        let (mid, e3) = two_sum(mid, partial);
        let (value, mid) = two_sum(value, mid);
        let small = [
            e1,
            e2,
            e3,
            self.slope[0].mul_add(x, -partial),
            self.intercept[1],
            self.slope[1] * x,
        ];
        let low = small.iter().sum::<f64>();
        let magnitude = small.iter().map(|v| v.abs()).sum::<f64>();

        // Compute y - fitted before rounding either quantity for readback.
        let (residual, subtraction) = two_sum(y, -value);
        let (rest, last) = two_sum(subtraction, -mid);
        let (residual, rest) = two_sum(residual, rest);

        // Allow for both coefficient remainders, multiplication, and up to
        // six final additions. Include absolute error for gradual underflow.
        let error =
            16. * f64::EPSILON * (magnitude + last.abs()) + f64::from_bits(16) * x.abs().max(1.);
        let round = |high: f64, middle: f64, tail: f64| {
            let lo = high + (middle + (tail - error).next_down()).next_down();
            let hi = high + (middle + (tail + error).next_up()).next_up();
            (lo.is_finite() && lo.to_bits() == hi.to_bits()).then_some(lo)
        };
        Some((round(value, mid, low)?, round(residual, rest, last - low)?))
    }
}
