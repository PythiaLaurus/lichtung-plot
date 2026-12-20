//! Exact sums of binary64 values and products. One finite value is an
//! integer multiple of 2^-1074, with at most 2098 bits in that unit.
//! Accumulate base-2^64 digits separately; even the longest addressable
//! f64 slice has fewer than 2^61 entries, so signed i128 bins never wrap.
//! Only the five completed sums require arbitrary-precision arithmetic.

use crate::{Error, Result};
use num_bigint::BigInt;

struct Sum([i128; 66]);

impl Sum {
    fn add(&mut self, mantissa: i128, shift: usize) {
        // At most 106 significant bits, starting anywhere in the first
        // digit. The signed high digit carries the sign of the whole term.
        let slot = shift / 64;
        let offset = shift % 64;
        let mask = i128::from(u64::MAX);
        let high = mantissa >> (64 - offset);
        self.0[slot] += (mantissa << offset) & mask;
        self.0[slot + 1] += high & mask;
        self.0[slot + 2] += high >> 64;
    }

    fn finish(self) -> BigInt {
        self.0
            .into_iter()
            .rev()
            .fold(BigInt::ZERO, |sum, digit| (sum << 64) + digit)
    }
}

fn parts(value: f64) -> (i128, usize) {
    let bits = value.to_bits();
    let exponent = usize::try_from((bits >> 52) & 0x7ff).expect("11 exponent bits");
    let fraction = bits & ((1 << 52) - 1);
    let significand = i128::from(fraction | (u64::from(exponent != 0) << 52));
    let signed = if value.is_sign_negative() {
        -significand
    } else {
        significand
    };
    (signed, exponent.saturating_sub(1))
}

#[derive(Debug, Clone)]
pub(super) struct Moments {
    pub(super) x_range: (f64, f64),
    pub(super) sum_x: BigInt,
    pub(super) xx: BigInt,
    pub(super) xy: BigInt,
    pub(super) yy: BigInt,
    pub(super) intercept_numerator: BigInt,
}

impl Moments {
    pub(super) fn collect(x: &[f64], y: &[f64]) -> Result<Self> {
        let [mut sx, mut sy, mut xx, mut xy, mut yy] = [const { Sum([0; 66]) }; 5];
        let (mut min, mut max) = (x[0], x[0]);
        for (index, (&x_value, &y_value)) in x.iter().zip(y).enumerate() {
            super::check_row(index)?;
            if !x_value.is_finite() || !y_value.is_finite() {
                return Err(Error::Data(
                    "ols: x and y must contain only finite values".into(),
                ));
            }
            min = min.min(x_value);
            max = max.max(x_value);
            let (u, x_shift) = parts(x_value);
            let (v, y_shift) = parts(y_value);
            sx.add(u, x_shift);
            sy.add(v, y_shift);
            xx.add(u * u, 2 * x_shift);
            xy.add(u * v, x_shift + y_shift);
            yy.add(v * v, 2 * y_shift);
        }
        if min >= max {
            return Err(Error::Data(
                "ols: x has zero variance; slope is undefined".into(),
            ));
        }
        let n = x.len();
        let [sx, sy, xx, xy, yy] = [sx, sy, xx, xy, yy].map(Sum::finish);
        // n times each centered product sum. Subtract before any rounding,
        // including when the mean lies between adjacent binary64 values.
        Ok(Self {
            x_range: (min, max),
            intercept_numerator: &xx * &sy - &xy * &sx,
            xx: xx * n - &sx * &sx,
            xy: xy * n - &sx * &sy,
            yy: yy * n - &sy * &sy,
            sum_x: sx,
        })
    }
}
