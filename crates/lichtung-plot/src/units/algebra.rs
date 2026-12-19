//! Positive algebraic scales and independent physical and semantic powers.
use super::{error, Result};
use num_bigint::BigInt;
use num_rational::{BigRational as Q, Ratio};
use num_traits::{One, Zero};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) type Power = Ratio<i64>;
pub(super) const MAX_ROOT: i64 = 32;
const MAX_BITS: u64 = 65_536;

// Every operation consumes two already checked powers; even the unreduced
// numerator and denominator fit i64 before normalization.
pub(super) fn checked(power: Power) -> Result<Power> {
    if power.numer().unsigned_abs() > 4096 || *power.denom() > MAX_ROOT {
        return Err(error(
            "unit power exceeds the supported numerator or root degree",
        ));
    }
    Ok(power)
}

/// An integral or fractional scientific exponent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitPower(pub(super) i32, pub(super) i32);

impl From<i32> for UnitPower {
    fn from(n: i32) -> Self {
        Self(n, 1)
    }
}
impl From<(i32, i32)> for UnitPower {
    fn from((n, d): (i32, i32)) -> Self {
        Self(n, d)
    }
}

impl UnitPower {
    pub(super) fn ratio(self) -> Result<Power> {
        if self.1 <= 0 {
            return Err(error("unit exponent needs a positive denominator"));
        }
        checked(Power::new(self.0.into(), self.1.into()))
    }
}

/// Additional quantity constraints, independent of physical dimension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum QuantityKind {
    /// Ordinary measurement with no additional named restriction.
    Ordinary,
    /// Temperature reading.
    Temperature,
    /// Temperature interval.
    TemperatureDifference,
    /// Cyclic frequency.
    Frequency,
    /// Radioactive decay activity.
    Activity,
    /// Energy or work.
    Energy,
    /// Moment of force.
    Torque,
    /// Absorbed radiation dose.
    AbsorbedDose,
    /// Equivalent radiation dose.
    EquivalentDose,
    /// Active power.
    Power,
    /// Apparent power.
    ApparentPower,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(super) struct Powers<K: Ord>(pub BTreeMap<K, Power>);

impl<K: Ord> Powers<K> {
    pub fn add(&mut self, key: K, power: Power) -> Result<()> {
        let combined = checked(self.0.get(&key).copied().unwrap_or_default() + power)?;
        if combined.is_zero() {
            self.0.remove(&key);
        } else {
            self.0.insert(key, combined);
        }
        Ok(())
    }
}

/// Physical dimensions, retaining angle, count and information separately.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DimensionSignature(pub(super) Powers<String>);

impl DimensionSignature {
    /// Exact (numerator, denominator) by base symbol, e.g. `kg`, `mol`, `angle`.
    pub fn exponent(&self, symbol: &str) -> (i64, i64) {
        self.0 .0.get(symbol).copied().unwrap_or_default().into()
    }

    /// Nonzero exponents in canonical key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, (i64, i64))> + '_ {
        self.0
             .0
            .iter()
            .map(|(key, &value)| (key.as_str(), value.into()))
    }
}

// Value = radicand^(1/degree) * pi^pi * m_u^mass. A single positive
// radicand permits exact cross-cancellation before any numerical evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Scale {
    pub radicand: Q,
    pub degree: i64,
    pub pi: Power,
    pub mass: Power,
}

impl Default for Scale {
    fn default() -> Self {
        Self::rational(Q::one())
    }
}

fn bounded_pow(q: &Q, exponent: i64) -> Result<Q> {
    if q.is_one() {
        return Ok(Q::one());
    }
    if q.numer()
        .bits()
        .max(q.denom().bits())
        .saturating_mul(exponent.unsigned_abs())
        > MAX_BITS
    {
        return Err(error(
            "unit scale power exceeds the integer arithmetic budget",
        ));
    }
    Ok(q.pow(i32::try_from(exponent).map_err(|_| error("unit exponent exceeds range"))?))
}

impl Scale {
    pub fn rational(radicand: Q) -> Self {
        Self {
            radicand,
            degree: 1,
            pi: Power::zero(),
            mass: Power::zero(),
        }
    }

    pub fn as_rational(&self) -> Option<&Q> {
        (self.degree == 1 && self.pi.is_zero() && self.mass.is_zero()).then_some(&self.radicand)
    }

    pub fn multiply(&mut self, other: &Self, power: Power) -> Result<()> {
        self.pi = checked(self.pi + other.pi * power)?;
        self.mass = checked(self.mass + other.mass * power)?;
        if other.radicand.is_one() || power.is_zero() {
            return Ok(());
        }
        let exponent = power / other.degree;
        let ratio = Power::new(self.degree, *exponent.denom());
        let degree = self.degree * ratio.denom();
        if degree > MAX_ROOT * MAX_ROOT {
            return Err(error("combined root degree exceeds arithmetic budget"));
        }
        let mut q = bounded_pow(&self.radicand, *ratio.denom())?
            * bounded_pow(&other.radicand, ratio.numer() * exponent.numer())?;
        if q.numer().bits().max(q.denom().bits()) > MAX_BITS {
            return Err(error("unit scale exceeds arithmetic budget"));
        }
        let mut degree = degree;
        for prime in [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31] {
            while degree % prime == 0 {
                let n = u32::try_from(prime).expect("small positive prime");
                let a = q.numer().nth_root(n);
                let b = q.denom().nth_root(n);
                if a.pow(n) != *q.numer() || b.pow(n) != *q.denom() {
                    break;
                }
                q = Q::new_raw(a, b);
                degree /= prime;
            }
        }
        if degree > MAX_ROOT {
            return Err(error("combined root degree exceeds 32"));
        }
        self.radicand = q;
        self.degree = degree;
        Ok(())
    }

    pub fn quotient(&self, other: &Self) -> Result<Self> {
        let mut result = self.clone();
        result.multiply(other, -Power::one())?;
        Ok(result)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Form {
    pub dimension: DimensionSignature,
    pub kinds: Powers<QuantityKind>,
    pub scale: Scale,
    pub offset: Q,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            dimension: DimensionSignature::default(),
            kinds: Powers(BTreeMap::new()),
            scale: Scale::default(),
            offset: Q::zero(),
        }
    }
}

impl Form {
    pub fn kind(&self) -> QuantityKind {
        if self.dimension.iter().eq([("K", (1, 1))]) && self.kinds.0.is_empty() {
            return QuantityKind::TemperatureDifference;
        }
        if self.kinds.0.len() == 1 {
            let (&kind, power) = self.kinds.0.first_key_value().expect("one restriction");
            if power.is_one() && kind.matches(&self.dimension) {
                return kind;
            }
        }
        QuantityKind::Ordinary
    }

    pub fn combine(&mut self, other: &Self, power: Power) -> Result<()> {
        if !other.offset.is_zero() {
            return Err(error(
                "temperature points with offsets cannot be compounded; use a difference unit",
            ));
        }
        for (key, &p) in &other.dimension.0 .0 {
            self.dimension.0.add(key.clone(), p * power)?;
        }
        for (&key, &p) in &other.kinds.0 {
            if key != QuantityKind::Temperature {
                self.kinds.add(key, p * power)?;
            }
        }
        self.scale.multiply(&other.scale, power)
    }
}

impl QuantityKind {
    pub(super) fn matches(self, dimension: &DimensionSignature) -> bool {
        let bases: &[(&str, i64)] = match self {
            Self::Temperature | Self::TemperatureDifference => &[("K", 1)],
            Self::Frequency | Self::Activity => &[("s", -1)],
            Self::Energy | Self::Torque => &[("kg", 1), ("m", 2), ("s", -2)],
            Self::Power | Self::ApparentPower => &[("kg", 1), ("m", 2), ("s", -3)],
            Self::AbsorbedDose | Self::EquivalentDose => &[("m", 2), ("s", -2)],
            Self::Ordinary => return false,
        };
        dimension.iter().eq(bases.iter().map(|&(k, p)| (k, (p, 1))))
    }
}

pub(super) fn integer(n: i64) -> Q {
    Q::from_integer(BigInt::from(n))
}
