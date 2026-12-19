//! Compilation of checked physical relations, separate from axis geometry.
use super::{
    algebra::{integer, Scale},
    error, math, QuantityKind, Result, Unit,
};
use crate::{data::ExactInteger, numeric::affine::ExactAffine};
use num_rational::BigRational as Q;
use num_traits::{One, Zero};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A scoped physical relation. No equivalency is implicit in compatibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Equivalency {
    /// Vacuum wavelength, cyclic frequency and photon energy.
    Spectral,
    /// Cyclic frequency and angular frequency.
    FrequencyAngularFrequency,
    /// Period and cyclic frequency.
    PeriodFrequency,
    /// Rest mass and energy.
    MassEnergy,
}
impl Equivalency {
    /// Vacuum spectral conversion, using exact SI c and h.
    pub const fn spectral() -> Self {
        Self::Spectral
    }
    /// Relation ω = 2π f.
    pub const fn frequency_angular_frequency() -> Self {
        Self::FrequencyAngularFrequency
    }
    /// Relation f = 1/T for positive periods and frequencies.
    pub const fn period_frequency() -> Self {
        Self::PeriodFrequency
    }
    /// Relation E = mc² for nonnegative rest mass and energy.
    pub const fn mass_energy() -> Self {
        Self::MassEnergy
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Domain {
    Finite,
    Positive,
    Nonnegative,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    source: Unit,
    target: Unit,
    equivalency: Option<Equivalency>,
}

struct Plan {
    request: Request,
    affine: Option<ExactAffine>,
    scale: Scale,
    reciprocal: bool,
    domain: Domain,
}

/// A reusable transformation compiled from two resolved units.
#[derive(Clone)]
pub struct Converter(Arc<Plan>);

impl PartialEq for Converter {
    fn eq(&self, other: &Self) -> bool {
        self.0.request == other.0.request
    }
}
impl std::fmt::Debug for Converter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.request.fmt(f)
    }
}
impl Serialize for Converter {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.0.request.serialize(s)
    }
}
impl<'de> Deserialize<'de> for Converter {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let request = Request::deserialize(d)?;
        Self::new(&request.source, &request.target, request.equivalency)
            .map_err(serde::de::Error::custom)
    }
}

impl Converter {
    pub(super) fn new(
        source: &Unit,
        target: &Unit,
        equivalency: Option<Equivalency>,
    ) -> Result<Self> {
        let a = &source.0.form;
        let b = &target.0.form;
        let (mut scale, reciprocal, domain) = if let Some(relation) = equivalency {
            physical(source, target, relation)?
        } else if source.is_compatible(target) {
            (Scale::default(), false, Domain::Finite)
        } else {
            return Err(error(format!(
                "incompatible units {:?} and {:?}: dimension or quantity kind differs",
                source.expression(),
                target.expression()
            )));
        };
        scale.multiply(&a.scale, if reciprocal { (-1).into() } else { 1.into() })?;
        scale = scale.quotient(&b.scale)?;
        if !scale.symbols.0.is_empty() {
            return Err(error(format!(
                "uncancelled symbolic factors {:?} have no approved numerical evaluation",
                scale.symbols.0.keys()
            )));
        }
        let offset = if a.offset == b.offset {
            Q::zero()
        } else {
            (&a.offset - &b.offset)
                / b.scale
                    .as_rational()
                    .ok_or_else(|| error("non-rational temperature offset"))?
        };
        let affine = if let Some(factor) = scale.as_rational().filter(|_| !reciprocal) {
            Some(ExactAffine::new(
                factor.numer() * offset.denom(),
                offset.numer() * factor.denom(),
                (factor.denom() * offset.denom()).into_parts().1,
            )?)
        } else {
            if !offset.is_zero() {
                return Err(error("unsupported nonlinear offset"));
            }
            None
        };
        let request = Request {
            source: source.clone(),
            target: target.clone(),
            equivalency,
        };
        Ok(Self(Arc::new(Plan {
            request,
            affine,
            scale,
            reciprocal,
            domain,
        })))
    }

    /// Original unit.
    pub fn source(&self) -> &Unit {
        &self.0.request.source
    }
    /// Destination unit.
    pub fn target(&self) -> &Unit {
        &self.0.request.target
    }
    /// Inverse relation with the same physical convention.
    pub fn inverse(&self) -> Result<Self> {
        Self::new(self.target(), self.source(), self.0.request.equivalency)
    }
    /// Whether the transformation reverses interval orientation.
    pub fn is_decreasing(&self) -> bool {
        self.0.reciprocal
    }
    /// Whether a single constant derivative applies to the whole domain.
    pub fn is_affine(&self) -> bool {
        !self.0.reciprocal
    }

    fn validate(&self, positive: bool, negative: bool) -> Result<()> {
        if matches!(self.0.domain, Domain::Positive) && !positive
            || matches!(self.0.domain, Domain::Nonnegative) && negative
        {
            return Err(error("measurement outside physical equivalency domain"));
        }
        Ok(())
    }
    /// Convert a finite binary64 measurement, rounding only the final result.
    pub fn convert(&self, value: f64) -> Result<f64> {
        let apply = || {
            crate::operation::check()?;
            if !value.is_finite() {
                return Err(error("unit conversion requires a finite input"));
            }
            self.validate(value > 0., value < 0.)?;
            if let Some(map) = &self.0.affine {
                return map.apply(value);
            }
            if value == 0. {
                return Ok(value);
            }
            self.evaluate(Q::from_float(value).expect("finite measurement"))
        };
        apply().map_err(|e| {
            e.with_prefix(&format!(
                "{value} {} to {}",
                self.source().expression(),
                self.target().expression()
            ))
        })
    }

    /// Convert a retained integer measurement without first rounding it.
    pub fn convert_integer(&self, value: &ExactInteger) -> Result<f64> {
        self.validate(
            !value.is_negative() && !value.magnitude_be().is_empty(),
            value.is_negative(),
        )?;
        if let Some(map) = &self.0.affine {
            return map.apply(value);
        }
        self.evaluate(Q::from_integer(value.to_bigint()))
    }

    fn evaluate(&self, mut value: Q) -> Result<f64> {
        if self.0.reciprocal {
            value = value.recip();
        }
        math::certify(|bits| {
            let (left, right) = self.0.scale.bounds(bits)?;
            Ok((left * &value, right * &value))
        })
    }

    /// Map a closed, ordered interval; restore ascending order after a
    /// decreasing conversion and reject distinct endpoints that collapse.
    pub fn convert_interval(&self, range: (f64, f64)) -> Result<(f64, f64)> {
        if range.0 > range.1 {
            return Err(error("unit interval must be ordered"));
        }
        let (a, b) = (self.convert(range.0)?, self.convert(range.1)?);
        if range.0 < range.1 && a.partial_cmp(&b) == Some(std::cmp::Ordering::Equal) {
            return Err(error("unit interval collapses after conversion"));
        }
        Ok(if self.is_decreasing() { (b, a) } else { (a, b) })
    }
}

fn physical(source: &Unit, target: &Unit, relation: Equivalency) -> Result<(Scale, bool, Domain)> {
    let c = integer(299_792_458);
    let h = integer(662_607_015) / integer(10).pow(42);
    let freq = |u: &Unit| u.kind() == QuantityKind::Frequency;
    let energy = |u: &Unit| u.kind() == QuantityKind::Energy;
    let ordinary = |u: &Unit, key: &str| {
        u.0.form.kinds.0.is_empty() && u.dimension().iter().eq([(key, (1, 1))])
    };
    let angular = |u: &Unit| {
        u.0.form.kinds.0.is_empty() && u.dimension().iter().eq([("angle", (1, 1)), ("s", (-1, 1))])
    };
    let mut scale = Scale::default();
    let (reciprocal, domain) = match relation {
        Equivalency::Spectral => {
            let spectral = |u: &Unit| {
                if ordinary(u, "m") {
                    Ok((c.clone(), true))
                } else if freq(u) {
                    Ok((Q::one(), false))
                } else if energy(u) {
                    Ok((h.recip(), false))
                } else {
                    Err(error(
                        "spectral equivalency requires vacuum wavelength, frequency or energy",
                    ))
                }
            };
            let (a, reverse_a) = spectral(source)?;
            let (b, reverse_b) = spectral(target)?;
            if source.is_compatible(target) {
                return Err(error(
                    "spectral equivalency requires distinct spectral quantities",
                ));
            }
            scale.radicand = if reverse_b { b / a } else { a / b };
            (reverse_a != reverse_b, Domain::Positive)
        }
        Equivalency::FrequencyAngularFrequency
            if freq(source) && angular(target) || angular(source) && freq(target) =>
        {
            let direction = if freq(source) { 1 } else { -1 };
            scale.radicand = integer(2).pow(direction);
            scale.pi = i64::from(direction).into();
            (false, Domain::Finite)
        }
        Equivalency::PeriodFrequency
            if freq(source) && ordinary(target, "s") || ordinary(source, "s") && freq(target) =>
        {
            (true, Domain::Positive)
        }
        Equivalency::MassEnergy
            if ordinary(source, "kg") && energy(target)
                || energy(source) && ordinary(target, "kg") =>
        {
            scale.radicand = c.pow(if energy(source) { -2 } else { 2 });
            (false, Domain::Nonnegative)
        }
        _ => {
            return Err(error(format!(
                "invalid {relation:?} relation from {} to {}",
                source.expression(),
                target.expression()
            )))
        }
    };
    Ok((scale, reciprocal, domain))
}
