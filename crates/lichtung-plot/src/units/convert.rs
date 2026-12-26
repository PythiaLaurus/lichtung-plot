//! Compilation of checked physical relations, separate from axis geometry.
mod model;

use super::{
    algebra::{integer, Scale},
    calculus, error, math, QuantityKind, Result, Unit,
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
        crate::operation::check()?;
        let a = &source.0.form;
        let b = &target.0.form;
        let logarithmic = source.0.log.is_some() || target.0.log.is_some();
        if logarithmic && equivalency.is_some() {
            return Err(error("apply a physical equivalency in linear units"));
        }
        let (mut scale, reciprocal, domain) = if let Some(relation) = equivalency {
            physical(source, target, relation)?
        } else if source.is_compatible(target) {
            (
                Scale::default(),
                false,
                if source.0.log.is_none() && target.0.log.is_some() {
                    Domain::Positive
                } else {
                    Domain::Finite
                },
            )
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
        let mut offset = if a.offset == b.offset {
            Q::zero()
        } else {
            (&a.offset - &b.offset)
                / b.scale
                    .as_rational()
                    .ok_or_else(|| error("non-rational temperature offset"))?
        };
        // A reference change by an integral power of the common base
        // is exactly affine. Compile the shift once (e.g. dBm to dBW).
        let factor = match (&source.0.log, &target.0.log) {
            (None, None) if !reciprocal => scale.as_rational().cloned(),
            (Some(from), Some(to)) if from.base == to.base => scale
                .as_rational()
                .and_then(|q| to.base.power_index(q))
                .map(|index| {
                    offset = index * &to.factor;
                    &to.factor / &from.factor
                }),
            _ => None,
        };
        let affine = if let Some(factor) = factor {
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
        !self.0.reciprocal && (self.source().0.log.is_some() == self.target().0.log.is_some())
    }

    fn validate(&self, positive: bool, negative: bool) -> Result<()> {
        if matches!(self.0.domain, Domain::Positive) && !positive
            || matches!(self.0.domain, Domain::Nonnegative) && negative
        {
            return Err(error("measurement outside physical conversion domain"));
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
            if value == 0.
                && (self.source().0.log.is_none()
                    || self.target().0.log.is_some()
                        && self.0.scale.as_rational().is_some_and(One::is_one))
            {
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

    /// Convert an exact rational ordinate, rounding only the final result.
    pub(crate) fn convert_ratio(&self, value: &Q) -> Result<f64> {
        let apply = || {
            crate::operation::check()?;
            let zero = Q::zero();
            self.validate(value > &zero, value < &zero)?;
            if let Some(map) = &self.0.affine {
                return map.apply_ratio(value.numer().clone(), value.denom().magnitude(), false);
            }
            if value == &zero
                && (self.source().0.log.is_none()
                    || self.target().0.log.is_some()
                        && self.0.scale.as_rational().is_some_and(One::is_one))
            {
                return Ok(0.);
            }
            self.evaluate(value.clone())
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
        crate::operation::check()?;
        self.validate(
            !value.is_negative() && !value.magnitude_be().is_empty(),
            value.is_negative(),
        )?;
        if let Some(map) = &self.0.affine {
            return map.apply(value);
        }
        self.evaluate(Q::from_integer(value.to_bigint()))
    }

    /// Add or subtract a reading after expressing it in the left operand's unit.
    /// Keep the conversion and the sum in one rounding step: near cancellation
    /// an intermediate binary64 reading can lose the entire difference.
    pub(crate) fn combine(&self, left: Q, right: Q, subtract: bool) -> Result<f64> {
        if !self.is_affine() {
            return Err(error(
                "addition requires an affine change of representation",
            ));
        }
        if let Some(map) = &self.0.affine {
            let converted = map.rational(right);
            return math::rounded(&if subtract {
                left - converted
            } else {
                left + converted
            });
        }
        math::certify(|bits| {
            let (lo, hi) = calculus::evaluate(
                self.source().0.log.as_ref(),
                self.target().0.log.as_ref(),
                &self.0.scale,
                &right,
                bits,
            )?;
            Ok(if subtract {
                (&left - hi, &left - lo)
            } else {
                (&left + lo, &left + hi)
            })
        })
    }

    /// Round a certified exact rational to finite binary64, rejecting overflow and nonzero underflow.
    pub(crate) fn round_rational(value: &Q) -> Result<f64> {
        math::rounded(value)
    }

    /// Compute `convert(value) - convert(reference)` in a common display unit in one certified
    /// rounding step, without intermediate binary64 rounding or offset leakage.
    pub(crate) fn difference_in_target(
        value_conv: &Self,
        value: &Q,
        reference_conv: &Self,
        reference: &Q,
    ) -> Result<f64> {
        crate::operation::check()?;
        value_conv.validate(value > &Q::zero(), value < &Q::zero())?;
        reference_conv.validate(reference > &Q::zero(), reference < &Q::zero())?;
        if let (Some(v_map), Some(r_map)) = (&value_conv.0.affine, &reference_conv.0.affine) {
            let diff = v_map.rational(value.clone()) - r_map.rational(reference.clone());
            return math::rounded(&diff);
        }
        math::certify(|bits| {
            let (v_lo, v_hi) = if let Some(v_map) = &value_conv.0.affine {
                let exact = v_map.rational(value.clone());
                (exact.clone(), exact)
            } else {
                let arg = if value_conv.0.reciprocal {
                    value.recip()
                } else {
                    value.clone()
                };
                calculus::evaluate(
                    value_conv.source().0.log.as_ref(),
                    value_conv.target().0.log.as_ref(),
                    &value_conv.0.scale,
                    &arg,
                    bits,
                )?
            };
            let (r_lo, r_hi) = if let Some(r_map) = &reference_conv.0.affine {
                let exact = r_map.rational(reference.clone());
                (exact.clone(), exact)
            } else {
                let arg = if reference_conv.0.reciprocal {
                    reference.recip()
                } else {
                    reference.clone()
                };
                calculus::evaluate(
                    reference_conv.source().0.log.as_ref(),
                    reference_conv.target().0.log.as_ref(),
                    &reference_conv.0.scale,
                    &arg,
                    bits,
                )?
            };
            Ok((v_lo - r_hi, v_hi - r_lo))
        })
    }

    /// Compute dimensionless relative change `(convert(value) - reference) / reference`
    /// on compatible ratio scales in one certified rounding step.
    /// Caller must verify that both units are ratio scales and `reference != 0`.
    pub(crate) fn relative_change(&self, value: &Q, reference: &Q) -> Result<f64> {
        crate::operation::check()?;
        if reference.is_zero() {
            return Err(error("relative change requires a nonzero reference"));
        }
        if let Some(map) = &self.0.affine {
            let v_in_ref = map.rational(value.clone());
            let ratio = (&v_in_ref - reference) / reference;
            return math::rounded(&ratio);
        }
        let inv_ref = reference.recip();
        math::certify(|bits| {
            let (v_lo, v_hi) = calculus::evaluate(
                self.source().0.log.as_ref(),
                self.target().0.log.as_ref(),
                &self.0.scale,
                value,
                bits,
            )?;
            let (d_lo, d_hi) = (v_lo - reference, v_hi - reference);
            Ok(calculus::times((d_lo, d_hi), &inv_ref))
        })
    }

    fn evaluate(&self, mut value: Q) -> Result<f64> {
        if self.0.reciprocal {
            value = value.recip();
        }
        math::certify(|bits| {
            calculus::evaluate(
                self.source().0.log.as_ref(),
                self.target().0.log.as_ref(),
                &self.0.scale,
                &value,
                bits,
            )
        })
    }

    fn local_slope(&self, at: f64, bits: usize) -> Result<math::Bounds> {
        let x = Q::from_float(at).ok_or_else(|| error("derivative requires a finite position"))?;
        self.validate(at > 0., at < 0.)?;
        if self.is_decreasing() {
            return Ok(calculus::times(self.0.scale.bounds(bits)?, &(-x.pow(-2))));
        }
        calculus::slope(
            self.source().0.log.as_ref(),
            self.target().0.log.as_ref(),
            &self.0.scale,
            &x,
            bits,
        )
    }

    /// Signed derivative of the physical transformation at a source position.
    pub fn derivative(&self, at: f64) -> Result<f64> {
        math::certify(|bits| self.local_slope(at, bits))
    }

    /// First-order propagation of a standard uncertainty. For finite intervals
    /// use [`Self::convert_interval`] to transform both endpoints instead.
    pub fn propagate_uncertainty(&self, at: f64, uncertainty: f64) -> Result<f64> {
        calculus::propagate(uncertainty, false, |bits| self.local_slope(at, bits))
    }

    pub(crate) fn convert_density_ratio(&self, at: f64, density: &Q) -> Result<f64> {
        if density < &Q::zero() {
            return Err(error(
                "uncertainty or density must be finite and nonnegative",
            ));
        }
        calculus::propagate_ratio(density, true, |bits| self.local_slope(at, bits))
    }

    /// Convert a continuous nonnegative density per source unit to a density
    /// per target unit at this source position, multiplying by |dx/dy|.
    pub fn convert_density(&self, at: f64, density: f64) -> Result<f64> {
        if !density.is_finite() || density < 0. {
            return Err(error(
                "uncertainty or density must be finite and nonnegative",
            ));
        }
        let ratio = Q::from_float(density).expect("finite density");
        self.convert_density_ratio(at, &ratio)
    }

    /// Convert a nonnegative density in `source_height` through this position's
    /// Jacobian and into `target_height` in a single certified rounding step.
    pub(crate) fn convert_density_between(
        &self,
        at: f64,
        density: f64,
        source_height: Option<&Self>,
        target_height: &Self,
    ) -> Result<f64> {
        if !density.is_finite() || density < 0. {
            return Err(error(
                "uncertainty or density must be finite and nonnegative",
            ));
        }
        let ratio = Q::from_float(density).expect("finite density");
        let mut combined_scale = target_height.0.scale.clone();
        if let Some(source) = source_height {
            combined_scale.multiply(&source.0.scale, One::one())?;
        }
        calculus::propagate_ratio(&ratio, false, |bits| {
            use num_traits::Signed;
            let slope = self.local_slope(at, bits)?;
            let abs_slope = if slope.1.is_negative() {
                (-slope.1, -slope.0)
            } else {
                slope
            };
            if !abs_slope.0.is_positive() {
                return Err(error("singular physical derivative"));
            }
            let inv_slope = calculus::inverse(abs_slope);
            let scale = combined_scale.bounds(bits)?;
            Ok((inv_slope.0 * scale.0, inv_slope.1 * scale.1))
        })
    }

    /// Preserve the mass in a finite bin from an exact rational density.
    /// The two boundaries must remain distinct in the destination.
    pub(crate) fn convert_bin_density_ratio(&self, range: (f64, f64), density: &Q) -> Result<f64> {
        if range.0 >= range.1 {
            return Err(error("density bin must have positive width"));
        }
        self.convert_interval(range)?;
        if density < &Q::zero() {
            return Err(error(
                "uncertainty or density must be finite and nonnegative",
            ));
        }
        if self.is_affine() {
            return self.convert_density_ratio(range.0, density);
        }
        let left = Q::from_float(range.0).expect("finite boundary");
        let right = Q::from_float(range.1).expect("finite boundary");
        calculus::propagate_ratio(density, true, |bits| {
            if self.is_decreasing() {
                // |(k/b-k/a)/(b-a)|=k/(a*b).
                return Ok(calculus::times(
                    self.0.scale.bounds(bits)?,
                    &(&left * &right).recip(),
                ));
            }
            let evaluate = |x: &Q| {
                calculus::evaluate(
                    self.source().0.log.as_ref(),
                    self.target().0.log.as_ref(),
                    &self.0.scale,
                    x,
                    bits,
                )
            };
            let (left_lo, left_hi) = evaluate(&left)?;
            let (right_lo, right_hi) = evaluate(&right)?;
            Ok(calculus::times(
                (right_lo - left_hi, right_hi - left_lo),
                &(&right - &left).recip(),
            ))
        })
    }

    /// Preserve the mass in a finite bin. Its new average density uses
    /// the ratio of physical widths, even for decreasing transformations.
    /// The two boundaries must remain distinct in the destination.
    pub fn convert_bin_density(&self, range: (f64, f64), density: f64) -> Result<f64> {
        if !density.is_finite() || density < 0. {
            return Err(error(
                "uncertainty or density must be finite and nonnegative",
            ));
        }
        let ratio = Q::from_float(density).expect("finite density");
        self.convert_bin_density_ratio(range, &ratio)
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
