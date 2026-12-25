//! Exact rational-to-binary64 conversion, including signed affine coordinates.

use crate::{Error, Result};
use num_bigint::{BigInt, BigUint, Sign};

pub(crate) fn ensure_finite_polygon(points: &[[f64; 2]]) -> crate::Result<()> {
    for &[x, y] in points {
        crate::operation::check()?;
        if !x.is_finite() || !y.is_finite() {
            return Err(crate::Error::Data(
                "clipped polygon has non-finite coordinates".into(),
            ));
        }
    }
    Ok(())
}

/// A clipped face touching the window at a point or line has no area.
/// Sum signed products exactly to preserve thin faces far from the origin.
pub(crate) fn has_nonzero_area(points: &[[f64; 2]]) -> crate::Result<bool> {
    ensure_finite_polygon(points)?;
    if points.len() < 3 {
        return Ok(false);
    }
    let mut twice_area = BinarySum::new();
    let mut a = points[points.len() - 1];
    for &b in points {
        crate::operation::check()?;
        twice_area.add_product(a[0], b[1]);
        twice_area.add_product(-b[0], a[1]);
        a = b;
    }
    Ok(twice_area.finish() != BigInt::ZERO)
}

/// Integer units of the least positive binary64 subnormal, with no float arithmetic.
pub(crate) fn units(value: f64) -> Result<BigInt> {
    if !value.is_finite() {
        return Err(Error::Data("exact binary operand must be finite".into()));
    }
    let bits = value.to_bits();
    let exponent = usize::try_from((bits >> 52) & 0x7ff).expect("11 exponent bits");
    let fraction = bits & ((1_u64 << 52) - 1);
    let magnitude = if exponent == 0 {
        BigUint::from(fraction)
    } else {
        BigUint::from(fraction | (1_u64 << 52)) << (exponent - 1)
    };
    Ok(BigInt::from_biguint(
        if value.is_sign_negative() {
            Sign::Minus
        } else {
            Sign::Plus
        },
        magnitude,
    ))
}

/// Exact parameter on a segment; retain the ratio through ordering and interpolation.
pub(crate) struct SegmentParameter {
    numerator: BigInt,
    denominator: BigInt,
}

impl SegmentParameter {
    pub(crate) fn new(mut numerator: BigInt, mut denominator: BigInt) -> Self {
        if denominator < BigInt::ZERO {
            numerator = -numerator;
            denominator = -denominator;
        }
        Self {
            numerator,
            denominator,
        }
    }

    pub(crate) fn compare(&self, other: &Self) -> std::cmp::Ordering {
        (&self.numerator * &other.denominator).cmp(&(&other.numerator * &self.denominator))
    }

    pub(crate) fn interpolate(&self, first: &BigInt, delta: &BigInt) -> Result<f64> {
        let numerator = first * &self.denominator + delta * &self.numerator;
        signed_ratio(numerator, self.denominator.magnitude() << 1074_usize)
    }

    pub(crate) fn interpolate_scaled(
        &self,
        first: &BigInt,
        delta: &BigInt,
        divisor: &BigUint,
    ) -> Result<f64> {
        let numerator = first * &self.denominator + delta * &self.numerator;
        signed_ratio(numerator, self.denominator.magnitude() * divisor)
    }
}

/// Interpolate finite endpoints at a binary64 fraction in [0, 1], rounding once.
pub(crate) fn lerp(lower: f64, upper: f64, fraction: f64) -> f64 {
    debug_assert!(lower.is_finite() && upper.is_finite() && (0.0..=1.0).contains(&fraction));
    linear_combination(lower, upper, fraction)
        .expect("a convex combination of finite samples is finite")
}

/// Evaluate lower + fraction * (upper - lower), allowing finite extrapolation.
pub(crate) fn linear_combination(lower: f64, upper: f64, fraction: f64) -> Result<f64> {
    if fraction.to_bits() == 0.5_f64.to_bits() {
        return Ok(lower.midpoint(upper));
    }
    // FastTwoSum: subtract the larger-magnitude addend first to recover
    // the rounding error of the span. An exact span admits a single FMA.
    let span = upper - lower;
    let (large, small) = if lower.abs() > upper.abs() {
        (-lower, upper)
    } else {
        (upper, -lower)
    };
    if span.is_finite() && (span - large) - small == 0. {
        return Ok(fraction.mul_add(span, lower));
    }
    // Preserve both products and the offset through cancellation, even
    // if the span would overflow or 1 - fraction would round to 1.
    let mut sum = BinarySum::new();
    sum.add_product(1., lower);
    sum.add_product(-fraction, lower);
    sum.add_product(fraction, upper);
    signed_ratio(sum.finish(), BigUint::from(1_u8) << 2148)
}

pub(crate) fn affine(lower: f64, upper: f64, index: usize, denominator: usize) -> Result<f64> {
    if index == 0 {
        return Ok(lower);
    }
    if index == denominator {
        return Ok(upper);
    }
    let numerator = units(lower)? * (denominator - index) + units(upper)? * index;
    signed_ratio(numerator, BigUint::from(denominator) << 1074)
}

pub(crate) fn signed_ratio(numerator: BigInt, denominator: BigUint) -> Result<f64> {
    let (sign, magnitude) = numerator.into_parts();
    let negative = sign == Sign::Minus;
    let value = rounded_ratio(magnitude, denominator)?;
    Ok(if negative { -value } else { value })
}

/// One nearest-even conversion, with exact subnormal cells and binade carries.
pub(super) fn rounded_ratio(mut numerator: BigUint, mut denominator: BigUint) -> Result<f64> {
    if denominator.bits() == 0 {
        return Err(arithmetic_error());
    }
    if numerator.bits() == 0 {
        return Ok(0.0);
    }
    let mut exponent = i64::try_from(numerator.bits()).map_err(|_| arithmetic_error())?
        - i64::try_from(denominator.bits()).map_err(|_| arithmetic_error())?;
    let below = if exponent >= 0 {
        numerator < (&denominator << usize::try_from(exponent).map_err(|_| arithmetic_error())?)
    } else {
        (&numerator << usize::try_from(-exponent).map_err(|_| arithmetic_error())?) < denominator
    };
    exponent -= i64::from(below);
    if exponent > 1023 {
        return Err(Error::Render(
            "exact numeric position exceeds finite binary64".into(),
        ));
    }
    let shift = 52 - exponent.max(-1022);
    if shift >= 0 {
        numerator <<= usize::try_from(shift).map_err(|_| arithmetic_error())?;
    } else {
        denominator <<= usize::try_from(-shift).map_err(|_| arithmetic_error())?;
    }
    let mut significand =
        u64::try_from(&numerator / &denominator).map_err(|_| arithmetic_error())?;
    let remainder = (&numerator % &denominator) << 1;
    if remainder > denominator || (remainder == denominator && !significand.is_multiple_of(2)) {
        significand += 1;
    }
    let bits = if exponent < -1022 {
        significand
    } else {
        (u64::try_from(exponent + 1023).map_err(|_| arithmetic_error())? << 52) + significand
            - (1_u64 << 52)
    };
    let value = f64::from_bits(bits);
    if !value.is_finite() {
        return Err(Error::Render(
            "exact numeric position exceeds finite binary64".into(),
        ));
    }
    Ok(value)
}

fn arithmetic_error() -> Error {
    Error::Render("binary rational scratch arithmetic overflow".into())
}

/// Exact binary64 arithmetic mean without cancellation or overflow.
pub(crate) fn exact_mean(values: &[f64]) -> Result<f64> {
    let mut sum = BinarySum::new();
    for (idx, &v) in values.iter().enumerate() {
        if idx % 1024 == 0 {
            crate::operation::checkpoint()?;
        }
        sum.add_value(v);
    }
    signed_ratio(sum.finish(), BigUint::from(values.len()) << 1074)
        .map_err(|_| Error::Data("group mean exceeds finite binary64 representation".into()))
}

/// Accumulator for finite binary64 values or products, in a common binary
/// unit. Each of the 66 base-2^64 digits has room for the carried sum of
/// every term in an addressable slice of f64 (fewer than 2^61 entries).
pub(crate) struct BinarySum([i128; 66]);

impl BinarySum {
    pub(crate) const fn new() -> Self {
        Self([0; 66])
    }

    /// Add a product in exact units of 2^-2148. Both operands must be finite.
    pub(crate) fn add_product(&mut self, x: f64, y: f64) {
        let (left, left_shift) = parts(x);
        let (right, right_shift) = parts(y);
        self.add(left * right, left_shift + right_shift);
    }

    /// Add a single value in exact units of 2^-1074. Do not mix units.
    pub(crate) fn add_value(&mut self, x: f64) {
        let (a, i) = parts(x);
        self.add(a, i);
    }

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

    pub(crate) fn finish(self) -> BigInt {
        self.0
            .into_iter()
            .rev()
            .fold(BigInt::ZERO, |sum, digit| (sum << 64) + digit)
    }

    /// Exact sign of the accumulated sum without heap allocation.
    pub(crate) fn cmp_zero(&self) -> std::cmp::Ordering {
        let mut carry = 0_i128;
        let mut non_zero_low = false;
        let mask = i128::from(u64::MAX);
        for &limb in &self.0[..65] {
            let total = limb + carry;
            if (total & mask) != 0 {
                non_zero_low = true;
            }
            carry = total >> 64;
        }
        let top = self.0[65] + carry;
        match top.cmp(&0) {
            std::cmp::Ordering::Less => std::cmp::Ordering::Less,
            std::cmp::Ordering::Greater => std::cmp::Ordering::Greater,
            std::cmp::Ordering::Equal => {
                if non_zero_low {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Equal
                }
            }
        }
    }
}

fn parts(value: f64) -> (i128, usize) {
    debug_assert!(value.is_finite());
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
