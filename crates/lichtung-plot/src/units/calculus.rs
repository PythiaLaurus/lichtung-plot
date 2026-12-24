//! Interval evaluation of levels and Jacobians. Positive exponential series
//! use outward fixed-point rounding; exact powers are handled before refinement.
use super::{
    algebra::{integer, Power, Scale, SPAN},
    error,
    logarithmic::{Base, Log},
    math::{self, Bounds},
    Result,
};
use crate::numeric::logarithm;
use num_bigint::BigInt;
use num_rational::BigRational as Q;
use num_traits::{One, Signed, ToPrimitive, Zero};

fn exact(value: Q) -> Bounds {
    (value.clone(), value)
}

pub(super) fn times((a, b): Bounds, x: &Q) -> Bounds {
    if x.is_negative() {
        (b * x, a * x)
    } else {
        (a * x, b * x)
    }
}

fn positive_product((a, b): Bounds, (c, d): Bounds) -> Bounds {
    (a * c, b * d)
}
pub(super) fn inverse((a, b): Bounds) -> Bounds {
    (b.recip(), a.recip())
}

pub(super) fn multiply_positive((a, b): Bounds, (c, d): Bounds) -> Bounds {
    let lo = if a.is_negative() { &d } else { &c };
    let hi = if b.is_negative() { &c } else { &d };
    (a * lo, b * hi)
}

// For 0 <= x <= 1/2, once the current upper term is <= 1 quantum,
// the remaining tail is <= that term by the geometric series bound.
// Exact argument halving and directed squaring extend to larger x.
fn exp(x: &Q, bits: usize) -> Result<Bounds> {
    if x.is_zero() {
        return Ok(exact(Q::one()));
    }
    if x.is_negative() {
        return Ok(inverse(exp(&(-x), bits)?));
    }
    let mut divisor = x.denom().clone();
    let twice = x.numer() << 1usize;
    let mut shifts = 0;
    while divisor < twice {
        divisor <<= 1usize;
        shifts += 1;
    }
    let unit = BigInt::one() << (bits + shifts + 2);
    let mut lo = unit.clone();
    let mut hi = lo.clone();
    let mut low_term = lo.clone();
    let mut high_term = lo.clone();
    for i in 1usize.. {
        crate::operation::check()?;
        let denominator = &divisor * i;
        low_term = low_term * x.numer() / &denominator;
        high_term = logarithm::ceil(&(high_term * x.numer()), &denominator);
        lo += &low_term;
        hi += &high_term;
        if high_term <= BigInt::one() {
            hi += high_term;
            break;
        }
    }
    for _ in 0..shifts {
        lo = &lo * &lo / &unit;
        hi = logarithm::ceil(&(&hi * &hi), &unit);
    }
    Ok((Q::new(lo, unit.clone()), Q::new(hi, unit)))
}

fn log10(x: &Q, bits: usize) -> Result<Bounds> {
    let bound = logarithm::rational(x.numer().magnitude(), x.denom().magnitude(), bits)?;
    let divisor = BigInt::one() << bits;
    Ok((
        Q::new(bound.lower, divisor.clone()),
        Q::new(bound.upper, divisor),
    ))
}

impl Base {
    // log10(e) is enclosed by monotonicity, using the certified rational
    // logarithm already used for geometric ticks. No platform libm calls.
    fn decimal(self, bits: usize) -> Result<Bounds> {
        match self {
            Self::Ten => Ok(exact(Q::one())),
            Self::Two => log10(&integer(2), bits),
            Self::Natural => {
                let (lo, hi) = exp(&Q::one(), bits)?;
                Ok((log10(&lo, bits)?.0, log10(&hi, bits)?.1))
            }
        }
    }

    pub(super) fn ln(self, bits: usize) -> Result<Bounds> {
        if self == Self::Natural {
            return Ok(exact(Q::one()));
        }
        Ok(positive_product(
            self.decimal(bits)?,
            inverse(Self::Natural.decimal(bits)?),
        ))
    }

    pub(super) fn power_index(self, x: &Q) -> Option<Q> {
        if x.is_one() {
            return Some(Q::zero());
        }
        let (m, sign) = if x.denom().is_one() {
            (x.numer(), 1)
        } else if x.numer().is_one() {
            (x.denom(), -1)
        } else {
            return None;
        };
        let n = match self {
            Self::Natural => return None,
            Self::Two => m.trailing_zeros().filter(|&n| n + 1 == m.bits())?,
            Self::Ten => {
                let digits = m.to_str_radix(10);
                let zeros = digits.strip_prefix('1')?;
                if !zeros.bytes().all(|b| b == b'0') {
                    return None;
                }
                u64::try_from(zeros.len()).ok()?
            }
        };
        Some(Q::from_integer(BigInt::from(n) * sign))
    }

    fn log(self, (lo, hi): Bounds, bits: usize) -> Result<Bounds> {
        if !lo.is_positive() {
            return Err(error("logarithmic input must be positive"));
        }
        if lo == hi {
            if let Some(index) = self.power_index(&lo) {
                return Ok(exact(index));
            }
        }
        let (a, b) = log10(&lo, bits)?;
        let high = if lo == hi { b } else { log10(&hi, bits)?.1 };
        Ok(multiply_positive((a, high), inverse(self.decimal(bits)?)))
    }

    fn exponential(self, x: &Q, scale: Bounds, bits: usize) -> Result<Bounds> {
        if x.is_zero() {
            return Ok(scale);
        }
        // Every base is >= 2. Beyond this interval even the full numerator
        // or denominator bit length of the scale cannot restore the result.
        let limit = if x.is_positive() {
            scale.0.denom().bits()
        } else {
            scale.1.numer().bits()
        };
        if x.abs() > Q::from_integer(BigInt::from(limit) + SPAN) {
            return Err(error("logarithmic level exceeds binary64 range"));
        }
        if self != Self::Natural && x.is_integer() {
            let n = x
                .numer()
                .to_i32()
                .ok_or_else(|| error("level exponent exceeds integer representation"))?;
            return Ok(times(
                scale,
                &integer(if self == Self::Ten { 10 } else { 2 }).pow(n),
            ));
        }
        let (a, b) = times(self.ln(bits)?, x);
        let (lo, hi) = exp(&a, bits)?;
        let high = if a == b { hi } else { exp(&b, bits)?.1 };
        Ok(positive_product(scale, (lo, high)))
    }
}

fn log_slope(from: &Log, to: &Log, bits: usize) -> Result<Bounds> {
    let factor = &to.factor / &from.factor;
    if from.base == to.base {
        return Ok(exact(factor));
    }
    Ok(times(
        positive_product(from.base.decimal(bits)?, inverse(to.base.decimal(bits)?)),
        &factor,
    ))
}

impl Scale {
    /// Combine the logarithms of all factors before exponentiating. Even a
    /// nonrepresentable intermediate power can contribute a finite result.
    pub(super) fn power_bounds(
        &self,
        from: Option<&Log>,
        to: Option<&Log>,
        x: &Q,
        bits: usize,
    ) -> Result<Bounds> {
        if !self.symbols.0.is_empty() {
            return Err(error("uncancelled symbolic unit factors"));
        }
        let base = to.map_or(Base::Ten, |dest| dest.base);
        let term = |bounds, exponent: Power| -> Result<Bounds> {
            let power = Q::new((*exponent.numer()).into(), (*exponent.denom()).into());
            Ok(times(base.log(bounds, bits)?, &power))
        };
        let (mut lo, mut hi) = term(exact(self.radicand.clone()), Power::new(1, self.degree))?;
        for (factor, &exponent) in &self.deferred {
            crate::operation::check()?;
            let (a, b) = term(exact(factor.clone()), exponent)?;
            lo += a;
            hi += b;
        }
        if !self.pi.is_zero() {
            let (a, b) = term(math::pi(bits), self.pi)?;
            lo += a;
            hi += b;
        }
        for (&log_base, &exponent) in &self.logarithms.0 {
            let (a, b) = term(log_base.ln(bits)?, exponent)?;
            lo += a;
            hi += b;
        }
        if let Some(source) = from {
            let slope = if source.base == base {
                exact(Q::one())
            } else {
                positive_product(source.base.decimal(bits)?, inverse(base.decimal(bits)?))
            };
            let (a, b) = times(slope, &(x / &source.factor));
            lo += a;
            hi += b;
        } else if to.is_some() {
            let (a, b) = base.log(exact(x.clone()), bits)?;
            lo += a;
            hi += b;
        }
        if let Some(dest) = to {
            return Ok(times((lo, hi), &dest.factor));
        }
        let multiplicand = if from.is_none() { x.clone() } else { Q::one() };
        if multiplicand.is_zero() {
            return Ok(exact(multiplicand));
        }
        let scale = exact(multiplicand.abs());
        let (lower, upper) = base.exponential(&lo, scale.clone(), bits)?;
        let upper = if lo == hi {
            upper
        } else {
            base.exponential(&hi, scale, bits)?.1
        };
        Ok(if multiplicand.is_negative() {
            (-upper, -lower)
        } else {
            (lower, upper)
        })
    }
}

pub(super) fn evaluate(
    from: Option<&Log>,
    to: Option<&Log>,
    scale: &Scale,
    x: &Q,
    bits: usize,
) -> Result<Bounds> {
    if scale.needs_log_bounds(bits) {
        return scale.power_bounds(from, to, x, bits);
    }
    let factor = scale.bounds(bits)?;
    match (from, to) {
        (None, None) => Ok(times(factor, x)),
        (None, Some(dest)) => Ok(times(dest.base.log(times(factor, x), bits)?, &dest.factor)),
        (Some(source), None) => source.base.exponential(&(x / &source.factor), factor, bits),
        (Some(source), Some(dest)) => {
            let (lo, hi) = times(log_slope(source, dest, bits)?, x);
            let (shift_lo, shift_hi) = times(dest.base.log(factor, bits)?, &dest.factor);
            Ok((lo + shift_lo, hi + shift_hi))
        }
    }
}

pub(super) fn slope(
    from: Option<&Log>,
    to: Option<&Log>,
    scale: &Scale,
    x: &Q,
    bits: usize,
) -> Result<Bounds> {
    match (from, to) {
        (None, None) => scale.bounds(bits),
        (None, Some(dest)) => Ok(times(inverse(dest.base.ln(bits)?), &(&dest.factor / x))),
        (Some(source), None) => {
            let y = evaluate(from, to, scale, x, bits)?;
            Ok(times(
                positive_product(y, source.base.ln(bits)?),
                &source.factor.recip(),
            ))
        }
        (Some(source), Some(dest)) => log_slope(source, dest, bits),
    }
}

/// Apply an absolute Jacobian to an already exact ordinate, rounding only once.
pub(super) fn propagate_ratio(
    value: &Q,
    invert: bool,
    mut derivative: impl FnMut(usize) -> Result<Bounds>,
) -> Result<f64> {
    if value.is_negative() {
        return Err(error(
            "uncertainty or density must be finite and nonnegative",
        ));
    }
    math::certify(|bits| {
        let range = derivative(bits)?;
        let positive = if range.1.is_negative() {
            (-range.1, -range.0)
        } else {
            range
        };
        if !positive.0.is_positive() {
            return Err(error("singular physical derivative"));
        }
        Ok(times(
            if invert { inverse(positive) } else { positive },
            value,
        ))
    })
}

/// Apply an absolute Jacobian, with the ordinate still exact at the final rounding.
pub(super) fn propagate(
    value: f64,
    invert: bool,
    derivative: impl FnMut(usize) -> Result<Bounds>,
) -> Result<f64> {
    if !value.is_finite() || value < 0. {
        return Err(error(
            "uncertainty or density must be finite and nonnegative",
        ));
    }
    let x = Q::from_float(value).expect("finite ordinate");
    propagate_ratio(&x, invert, derivative)
}
