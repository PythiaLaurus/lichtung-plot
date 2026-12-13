//! Exact signed metrics, with inline arithmetic for ordinary CSS sizes.

#![allow(
    clippy::many_single_char_names,
    reason = "rational arithmetic uses numerator/denominator pairs and Euclidean remainders"
)]

use super::TextPlanError;
use num_bigint::BigInt;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ExactRational {
    Small(i128, i128),
    Wide(Arc<(BigInt, BigInt)>),
    Tracked(Arc<Tracked>),
}

#[derive(Debug)]
pub(super) struct Tracked {
    value: ExactRational,
    slope: ExactRational,
    constant: ExactRational,
    trace: Arc<super::font_fit::stability::Stability>,
}
impl PartialEq for Tracked {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}
impl Eq for Tracked {}

impl Tracked {
    fn observed(
        &self,
        mode: u8,
        resource: &'static str,
        decision: impl Fn(i64) -> i64,
    ) -> Result<i64, TextPlanError> {
        let result = self.value.rounded(mode, resource)?;
        self.trace.observe(decision(result), |size| {
            let metric = self
                .slope
                .multiply(&ExactRational::design(1, size, 1024)?)?
                .add(&self.constant, resource)?;
            Ok(decision(metric.rounded(mode, resource)?))
        })?;
        Ok(result)
    }
}

impl ExactRational {
    pub const ZERO: Self = Self::Small(0, 1);

    pub fn new(n: i128, d: i128) -> Result<Self, TextPlanError> {
        if d <= 0 {
            return Err(TextPlanError::Arithmetic("rational denominator"));
        }
        let divisor = gcd(n.unsigned_abs(), d.unsigned_abs());
        let divisor =
            i128::try_from(divisor).map_err(|_| TextPlanError::Arithmetic("rational divisor"))?;
        Ok(Self::Small(n / divisor, d / divisor))
    }

    fn wide(mut n: BigInt, mut d: BigInt) -> Result<Self, TextPlanError> {
        if d <= BigInt::ZERO {
            return Err(TextPlanError::Arithmetic("rational denominator"));
        }
        let (mut a, mut b) = (n.magnitude().clone(), d.magnitude().clone());
        while b.bits() != 0 {
            let r = &a % &b;
            (a, b) = (b, r);
        }
        let divisor = BigInt::from(a);
        n /= &divisor;
        d /= divisor;
        if let (Ok(n), Ok(d)) = (i128::try_from(&n), i128::try_from(&d)) {
            return Ok(Self::Small(n, d));
        }
        Ok(Self::Wide(Arc::new((n, d))))
    }

    pub(super) fn parts(&self) -> (BigInt, BigInt) {
        match self {
            Self::Small(n, d) => ((*n).into(), (*d).into()),
            Self::Wide(pair) => pair.as_ref().clone(),
            Self::Tracked(tracked) => tracked.value.parts(),
        }
    }

    pub fn design(design: i64, size: f64, em: u16) -> Result<Self, TextPlanError> {
        if !size.is_finite() || size <= 0.0 {
            return Err(TextPlanError::InvalidFontSize);
        }
        if design == 0 {
            return Self::new(0, em.into());
        }
        let bits = size.to_bits();
        let exponent = i32::try_from((bits >> 52) & 0x7ff).expect("eleven-bit exponent");
        let mantissa = (bits & ((1_u64 << 52) - 1)) | if exponent == 0 { 0 } else { 1_u64 << 52 };
        let power = if exponent == 0 {
            -1074
        } else {
            exponent - 1023 - 52
        } + 10;
        let mut n = i128::from(design) * i128::from(mantissa);
        let mut d = i128::from(em);
        if power < 0 {
            let cancel = n.unsigned_abs().trailing_zeros().min(power.unsigned_abs());
            n >>= cancel;
            if let Some(denominator) = 1_i128
                .checked_shl(power.unsigned_abs() - cancel)
                .filter(|&v| v > 0)
                .and_then(|p| d.checked_mul(p))
            {
                return Self::new(n, denominator);
            }
            return Self::wide(n.into(), BigInt::from(d) << (power.unsigned_abs() - cancel));
        }
        let cancel = d.unsigned_abs().trailing_zeros().min(power.unsigned_abs());
        d >>= cancel;
        if let Some(numerator) = 1_i128
            .checked_shl(power.unsigned_abs() - cancel)
            .filter(|&v| v > 0)
            .and_then(|p| n.checked_mul(p))
        {
            return Self::new(numerator, d);
        }
        Self::wide(BigInt::from(n) << (power.unsigned_abs() - cancel), d.into())
    }

    pub fn negated(&self) -> Result<Self, TextPlanError> {
        if let Self::Tracked(value) = self {
            return Ok(Self::Tracked(Arc::new(Tracked {
                value: value.value.negated()?,
                slope: value.slope.negated()?,
                constant: value.constant.negated()?,
                trace: Arc::clone(&value.trace),
            })));
        }
        if let Self::Small(n, d) = self {
            if let Some(n) = n.checked_neg() {
                return Ok(Self::Small(n, *d));
            }
        }
        let (n, d) = self.parts();
        Self::wide(-n, d)
    }

    #[expect(
        clippy::only_used_in_recursion,
        reason = "the consuming metric label follows affine decomposition; wide exact addition cannot overflow"
    )]
    pub fn add(&self, other: &Self, resource: &'static str) -> Result<Self, TextPlanError> {
        if let Self::Tracked(value) = self {
            let (rhs, slope, constant) = match other {
                Self::Tracked(rhs) => (&rhs.value, rhs.slope.clone(), rhs.constant.clone()),
                _ => (other, Self::ZERO, other.clone()),
            };
            return Ok(Self::Tracked(Arc::new(Tracked {
                value: value.value.add(rhs, resource)?,
                slope: value.slope.add(&slope, resource)?,
                constant: value.constant.add(&constant, resource)?,
                trace: Arc::clone(&value.trace),
            })));
        }
        if matches!(other, Self::Tracked(_)) {
            return other.add(self, resource);
        }
        if let (Self::Small(a, b), Self::Small(c, d)) = (self, other) {
            let g = i128::try_from(gcd(b.unsigned_abs(), d.unsigned_abs()))
                .expect("positive denominators");
            if let (Some(n), Some(d)) = (
                a.checked_mul(d / g)
                    .and_then(|a| c.checked_mul(b / g).and_then(|c| a.checked_add(c))),
                b.checked_mul(d / g),
            ) {
                return Self::new(n, d);
            }
        }
        let (a, b) = self.parts();
        let (c, d) = other.parts();
        Self::wide(a * &d + c * &b, b * d)
    }

    fn rounded(&self, mode: u8, resource: &'static str) -> Result<i64, TextPlanError> {
        if let Self::Tracked(value) = self {
            return value.observed(mode, resource, std::convert::identity);
        }
        if let Self::Small(n, d) = self {
            let q = n.div_euclid(*d);
            let r = n.rem_euclid(*d);
            let increment = if mode == 0 {
                false
            } else if mode == 1 {
                r != 0
            } else {
                r > d - r || (r == d - r && q % 2 != 0)
            };
            return q
                .checked_add(i128::from(increment))
                .and_then(|v| i64::try_from(v).ok())
                .ok_or(TextPlanError::Arithmetic(resource));
        }
        let (n, d) = self.parts();
        let mut q = &n / &d;
        let mut r = &n % &d;
        if r < BigInt::ZERO {
            q -= 1;
            r += &d;
        }
        let increment = if mode == 0 {
            false
        } else if mode == 1 {
            r != BigInt::ZERO
        } else {
            let twice = &r << 1;
            twice > d || (twice == d && &q % 2 != BigInt::ZERO)
        };
        if increment {
            q += 1;
        }
        i64::try_from(q).map_err(|_| TextPlanError::Arithmetic(resource))
    }
    /// Smallest integer count whose scaled value covers this target.
    /// Preserve both boundaries of the discrete choice during fit trials.
    pub(super) fn covering_units(&self, unit: &Self) -> Result<i64, TextPlanError> {
        if !unit.greater(&Self::ZERO) {
            return Err(TextPlanError::Arithmetic("math construction scale"));
        }
        let (a, b) = self.parts();
        let (c, d) = unit.parts();
        let n = Self::wide(a * d, b * c)?
            .ceil_i64("math construction length")?
            .max(0);
        if matches!(self, Self::Tracked(_)) || matches!(unit, Self::Tracked(_)) {
            for edge in [n - 1, n] {
                self.add(
                    &unit.multiply(&Self::Small(-i128::from(edge), 1))?,
                    "stretch threshold",
                )?
                .ceil_i64("stretch threshold")?;
            }
        }
        Ok(n)
    }

    // A prefix proposal or path pen can only affect line selection
    // by crossing its assigned capacity. Certify that comparison, rather
    // than visiting every intervening quantum of irrelevant ink motion.
    fn compared(&self, limit: i64, mode: u8, resource: &'static str) -> Result<i64, TextPlanError> {
        let Self::Tracked(value) = self else {
            return self.rounded(mode, resource);
        };
        value.observed(mode, resource, |rounded| i64::from(rounded > limit))
    }

    pub(super) fn proposal_exceeds(&self, limit: i64) -> Result<bool, TextPlanError> {
        Ok(self.compared(limit, 1, "proposal width")? > limit)
    }

    pub(super) fn path_advance(&self, limit: i64) -> Result<i64, TextPlanError> {
        self.compared(limit, 2, "line logical advance")
    }

    pub fn floor_i64(&self, resource: &'static str) -> Result<i64, TextPlanError> {
        self.rounded(0, resource)
    }
    pub fn ceil_i64(&self, resource: &'static str) -> Result<i64, TextPlanError> {
        self.rounded(1, resource)
    }
    pub fn nearest_even_i64(&self, resource: &'static str) -> Result<i64, TextPlanError> {
        self.rounded(2, resource)
    }

    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        if let (Self::Small(a, b), Self::Small(c, d)) = (self, other) {
            if let (Some(a), Some(b)) = (a.checked_mul(*d), c.checked_mul(*b)) {
                return a.cmp(&b);
            }
        }
        let (a, b) = self.parts();
        let (c, d) = other.parts();
        (a * d).cmp(&(c * b))
    }
    pub fn min(self, other: Self) -> Self {
        if self.cmp(&other).is_le() {
            self
        } else {
            other
        }
    }
    pub fn max(self, other: Self) -> Self {
        if self.cmp(&other).is_ge() {
            self
        } else {
            other
        }
    }

    pub(super) fn multiply(&self, other: &Self) -> Result<Self, TextPlanError> {
        // Multiplication by an inherited em factor must preserve the
        // certificate of each rounded mixed fixed/relative metric.
        if let Self::Tracked(value) = self {
            if matches!(other, Self::Tracked(_)) {
                return Err(TextPlanError::Arithmetic("nonlinear font fit metric"));
            }
            return Ok(Self::Tracked(Arc::new(Tracked {
                value: value.value.multiply(other)?,
                slope: value.slope.multiply(other)?,
                constant: value.constant.multiply(other)?,
                trace: Arc::clone(&value.trace),
            })));
        }
        if matches!(other, Self::Tracked(_)) {
            return other.multiply(self);
        }
        if let (Self::Small(a, b), Self::Small(c, d)) = (self, other) {
            if let (Some(n), Some(d)) = (a.checked_mul(*c), b.checked_mul(*d)) {
                return Self::new(n, d);
            }
        }
        let (a, b) = self.parts();
        let (c, d) = other.parts();
        Self::wide(a * c, b * d)
    }
    pub(super) fn tracked_design(
        design: i64,
        size: f64,
        em: u16,
        trace: &Arc<super::font_fit::stability::Stability>,
    ) -> Result<Self, TextPlanError> {
        Ok(Self::Tracked(Arc::new(Tracked {
            value: Self::design(design, size, em)?,
            slope: Self::design(design, 1.0, em)?,
            constant: Self::ZERO,
            trace: Arc::clone(trace),
        })))
    }
    pub(super) fn greater(&self, other: &Self) -> bool {
        self.cmp(other).is_gt()
    }
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let r = a % b;
        (a, b) = (b, r);
    }
    a.max(1)
}
