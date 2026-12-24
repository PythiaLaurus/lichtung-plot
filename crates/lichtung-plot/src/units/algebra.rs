//! Positive algebraic scales and independent physical and semantic powers.
mod factors;
use super::{error, logarithmic::Base, Result};
use num_bigint::BigInt;
use num_rational::{BigRational as Q, Ratio};
use num_traits::{One, Zero};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) type Power = Ratio<i64>;
// Prefer the direct integer algorithm for ordinary scales. Above this
// crossover, retain the factor exactly and evaluate it only after cancellation.
pub(super) const SPAN: u64 = (f64::MAX_EXP - f64::MIN_EXP) as u64 + f64::MANTISSA_DIGITS as u64;
pub(super) const EAGER_BITS: u64 = SPAN * (f64::MANTISSA_DIGITS as u64 + 1);

// Both components round-trip through the signed i32 public power syntax.
// Symmetric range permits division to negate an exponent; two such fractions
// can be multiplied or added without overflowing i64 before normalization.
pub(super) fn checked(power: Power) -> Result<Power> {
    if power.numer().unsigned_abs() > i32::MAX as u64 || *power.denom() > i64::from(i32::MAX) {
        return Err(error(
            "unit exponent exceeds the signed 32-bit representation",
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
    /// Temperature field whose producer did not identify points or intervals.
    TemperatureUnspecified,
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
    /// Angular momentum or action.
    Action,
    /// Enzyme catalytic activity.
    CatalyticActivity,
    /// Entropy.
    Entropy,
    /// Ionizing radiation exposure.
    Exposure,
    /// Heart beat rate.
    HeartRate,
    /// Mass per unit length.
    LinearMassDensity,
    /// Luminance.
    Luminance,
    /// Magnetic dipole moment.
    MagneticMoment,
    /// Magnetomotive force.
    MagnetomotiveForce,
    /// Volumetric flux through a membrane.
    MembraneFlux,
    /// Entropy per amount of substance.
    MolarEntropy,
    /// Permeability of a porous medium.
    Permeability,
    /// Radiant energy per area.
    RadiantExposure,
    /// Electric field normalized by number density.
    ReducedElectricField,
    /// Sedimentation coefficient.
    SedimentationCoefficient,
    /// Length per unit mass.
    SpecificLength,
    /// Relative deformation.
    Strain,
    /// Volume per unit time.
    VolumeFlowRate,
    /// Spatial frequency in inverse length.
    Wavenumber,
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

// Value = radicand^(1/degree) times powers of pi, ln(base) and symbolic factors. A positive
// radicand permits exact cross-cancellation before any numerical evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Scale {
    pub radicand: Q,
    pub degree: i64,
    pub pi: Power,
    pub logarithms: Powers<Base>,
    pub symbols: Powers<String>,
    pub deferred: BTreeMap<Q, Power>,
}

impl Default for Scale {
    fn default() -> Self {
        Self::rational(Q::one())
    }
}

fn small_power(q: &Q, exponent: i64) -> bool {
    exponent.unsigned_abs() <= 1
        || q.is_one()
        || q.numer()
            .bits()
            .max(q.denom().bits())
            .saturating_mul(exponent.unsigned_abs())
            <= EAGER_BITS
}

impl Scale {
    pub fn rational(radicand: Q) -> Self {
        Self {
            radicand,
            degree: 1,
            pi: Power::zero(),
            logarithms: Powers(BTreeMap::new()),
            symbols: Powers::default(),
            deferred: BTreeMap::new(),
        }
    }

    pub fn as_rational(&self) -> Option<&Q> {
        (self.degree == 1
            && self.deferred.is_empty()
            && self.pi.is_zero()
            && self.logarithms.0.is_empty()
            && self.symbols.0.is_empty())
        .then_some(&self.radicand)
    }

    pub fn multiply(&mut self, other: &Self, power: Power) -> Result<()> {
        self.pi = checked(self.pi + checked(other.pi * power)?)?;
        for (&base, &p) in &other.logarithms.0 {
            self.logarithms.add(base, checked(p * power)?)?;
        }
        for (identity, &p) in &other.symbols.0 {
            self.symbols.add(identity.clone(), checked(p * power)?)?;
        }
        for (base, &exponent) in &other.deferred {
            crate::operation::check()?;
            self.multiply_power(base, checked(exponent * power)?)?;
        }
        if !other.radicand.is_one() {
            self.multiply_power(&other.radicand, checked(power / other.degree)?)?;
        }
        Ok(())
    }

    fn multiply_power(&mut self, base: &Q, exponent: Power) -> Result<()> {
        let exponent = if let Some(previous) = self.deferred.remove(base) {
            checked(previous + exponent)?
        } else {
            exponent
        };
        if exponent.is_zero() {
            return Ok(());
        }
        let ratio = Power::new(self.degree, *exponent.denom());
        let degree = self.degree * ratio.denom();
        let left = *ratio.denom();
        let right = ratio.numer() * exponent.numer();
        if degree > i64::from(i32::MAX)
            || !small_power(&self.radicand, left)
            || !small_power(base, right)
        {
            self.deferred.insert(base.clone(), exponent);
            return Ok(());
        }
        let mut q = self
            .radicand
            .pow(i32::try_from(left).expect("checked degree"))
            * base.pow(i32::try_from(right).expect("small integer power"));
        let mut degree = if q.is_one() { 1 } else { degree };
        let mut prime = 2_i64;
        let mut remaining = degree;
        while remaining > 1 {
            crate::operation::check()?;
            if prime * prime > remaining {
                prime = remaining;
            }
            if remaining % prime != 0 {
                prime += 1;
                continue;
            }
            while remaining % prime == 0 {
                remaining /= prime;
            }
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
            prime += 1;
        }
        self.radicand = q;
        self.degree = degree;
        Ok(())
    }

    pub fn quotient(&self, other: &Self) -> Result<Self> {
        let mut result = self.clone();
        result.multiply(other, -Power::one())?;
        result.cancel_factors()?;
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
            self.dimension.0.add(key.clone(), checked(p * power)?)?;
        }
        for (&key, &p) in &other.kinds.0 {
            if key != QuantityKind::Temperature {
                self.kinds.add(key, checked(p * power)?)?;
            }
        }
        self.scale.multiply(&other.scale, power)
    }
}

impl QuantityKind {
    pub(super) fn matches(self, dimension: &DimensionSignature) -> bool {
        super::catalog::matches_kind(self, dimension)
    }
}

pub(super) fn integer(n: i64) -> Q {
    Q::from_integer(BigInt::from(n))
}
