//! Exact sums of binary64 values and products. One finite value is an
//! integer multiple of 2^-1074, with at most 2098 bits in that unit.
//! Accumulate base-2^64 digits separately; even the longest addressable
//! f64 slice has fewer than 2^61 entries, so signed i128 bins never wrap.
//! Only the five completed sums require arbitrary-precision arithmetic.

use crate::{Error, Result};
use num_bigint::BigInt;

use crate::numeric::binary::BinarySum;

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
        let [mut sx, mut sy, mut xx, mut xy, mut yy] = [const { BinarySum::new() }; 5];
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
            sx.add_value(x_value);
            sy.add_value(y_value);
            xx.add_product(x_value, x_value);
            xy.add_product(x_value, y_value);
            yy.add_product(y_value, y_value);
        }
        if min >= max {
            return Err(Error::Data(
                "ols: x has zero variance; slope is undefined".into(),
            ));
        }
        let n = x.len();
        let [sx, sy, xx, xy, yy] = [sx, sy, xx, xy, yy].map(BinarySum::finish);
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
