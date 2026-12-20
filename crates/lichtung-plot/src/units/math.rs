//! Directed bounds for positive algebraic factors, pi and logarithms. Each endpoint
//! remains rational until the existing binary64 nearest-even conversion.
use super::{
    algebra::{Power, Scale, EAGER_BITS, SPAN},
    error, Result,
};
use crate::numeric::binary::signed_ratio;
use num_bigint::BigInt;
use num_rational::BigRational as Q;
use num_traits::{One, Signed, Zero};

pub(super) type Bounds = (Q, Q);

pub(super) fn rounded(q: &Q) -> Result<f64> {
    let value = signed_ratio(q.numer().clone(), q.denom().magnitude().clone())?;
    if value == 0. && !q.is_zero() {
        return Err(error("nonzero unit result underflows binary64"));
    }
    Ok(value)
}

pub(super) fn certify(mut enclose: impl FnMut(usize) -> Result<Bounds>) -> Result<f64> {
    // Double from a guard-word above the target significand through the
    // full binary64 span plus a second span for affine cancellation.
    let mut bits = (f64::MANTISSA_DIGITS as usize).next_power_of_two() * 2;
    while bits as u64 <= 2 * SPAN {
        crate::operation::check()?;
        let (lo, hi) = enclose(bits)?;
        if lo == hi {
            return rounded(&lo);
        }
        match (rounded(&lo), rounded(&hi)) {
            (Ok(a), Ok(b)) if a.to_bits() == b.to_bits() => return Ok(a),
            // Failed endpoints prove failure only when both lie in the
            // same underflow or overflow region. Otherwise refine again.
            (Err(a), Err(_))
                if lo.signum() == hi.signum() && (lo.abs() < Q::one()) == (hi.abs() < Q::one()) =>
            {
                return Err(a)
            }
            _ => {}
        }
        bits *= 2;
    }
    Err(error(
        "unit conversion cannot certify a finite representable result within the precision budget",
    ))
}

// Alternating atan(1/q) series. Round each term outwards in fixed point;
// once the next term is smaller than one quantum, it bounds the whole tail.
fn atan(q: u32, unit: &BigInt) -> (BigInt, BigInt) {
    let mut power = BigInt::from(q);
    let (mut low, mut high) = (BigInt::ZERO, BigInt::ZERO);
    for i in 0_u32.. {
        let term = unit / (&power * (2 * i + 1));
        if i % 2 == 0 {
            low += &term;
            high += &term + 1;
        } else {
            low -= &term + 1;
            high -= &term;
        }
        if term.is_zero() {
            break;
        }
        power *= q * q;
    }
    (low, high)
}

pub(super) fn pi(bits: usize) -> Bounds {
    let unit = BigInt::one() << (bits + 16);
    let (a, b) = atan(5, &unit);
    let (c, d) = atan(239, &unit);
    (
        Q::new(a * 16 - d * 4, unit.clone()),
        Q::new(b * 16 - c * 4, unit),
    )
}

// floor((a/b)^(1/n) * 2^shift) via integer division followed by integer
// nth root. Extra fractional bits cover even tiny positive radicands.
pub(super) fn root(q: &Q, n: i64, bits: usize) -> Result<Bounds> {
    if n == 1 {
        return Ok((q.clone(), q.clone()));
    }
    let degree = usize::try_from(n).map_err(|_| error("invalid root degree"))?;
    let shift =
        bits + usize::try_from(q.denom().bits()).map_err(|_| error("oversized radicand"))? / degree;
    let expanded = shift
        .checked_mul(degree)
        .ok_or_else(|| error("root precision exceeds the expanded power representation"))?;
    let floor =
        ((q.numer() << expanded) / q.denom()).nth_root(u32::try_from(n).expect("checked root"));
    let unit = BigInt::one() << shift;
    Ok((Q::new(floor.clone(), unit.clone()), Q::new(floor + 1, unit)))
}

fn power((low, high): Bounds, exponent: Power, bits: usize) -> Result<Bounds> {
    let p = i32::try_from(*exponent.numer()).expect("checked exponent");
    let (a, b) = if p < 0 { (high, low) } else { (low, high) };
    Ok((
        root(&a.pow(p), *exponent.denom(), bits)?.0,
        root(&b.pow(p), *exponent.denom(), bits)?.1,
    ))
}

impl Scale {
    // Integer root extraction appends roughly degree * bits zero bits.
    // Logarithmic enclosures use space proportional to precision instead.
    pub(super) fn needs_log_bounds(&self, bits: usize) -> bool {
        let span = (bits as u64 + 16).saturating_mul(
            self.degree
                .unsigned_abs()
                .max(self.pi.numer().unsigned_abs())
                .max(self.pi.denom().unsigned_abs()),
        );
        !self.deferred.is_empty()
            || span > EAGER_BITS
            || self.logarithms.0.values().any(|power| {
                (bits as u64 + 16).saturating_mul(
                    power
                        .numer()
                        .unsigned_abs()
                        .max(power.denom().unsigned_abs()),
                ) > EAGER_BITS
            })
    }

    pub fn bounds(&self, bits: usize) -> Result<Bounds> {
        if !self.symbols.0.is_empty() {
            return Err(error("uncancelled symbolic unit factors"));
        }
        if self.needs_log_bounds(bits) {
            return self.power_bounds(None, None, &Q::one(), bits);
        }
        let (mut low, mut high) = root(&self.radicand, self.degree, bits)?;
        if !self.pi.is_zero() {
            let (a, b) = power(pi(bits), self.pi, bits)?;
            low *= a;
            high *= b;
        }
        for (&base, &exponent) in &self.logarithms.0 {
            let (a, b) = power(base.ln(bits)?, exponent, bits)?;
            low *= a;
            high *= b;
        }
        Ok((low, high))
    }
}
