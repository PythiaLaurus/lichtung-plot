//! Mapping statistics of an already fitted model. A residual can be
//! negative even when observations must be positive. Only positions are
//! restricted to the physical domain of the selected equivalency.

use super::{calculus, error, math, Converter, One, Result, Zero, Q};
use math::Bounds;
use num_bigint::{BigInt, BigUint};
use num_traits::Signed;

fn finite(value: f64) -> Result<Q> {
    Q::from_float(value).ok_or_else(|| error("non-finite model parameter"))
}

// All supported affine relations have positive slope. Evaluate at one,
// which belongs even to the strictly positive spectral domain.
fn factor(map: Option<&Converter>, bits: usize) -> Result<Bounds> {
    match map {
        None => Ok((Q::one(), Q::one())),
        Some(map) if map.is_affine() => map.local_slope(1., bits),
        Some(_) => Err(error("a nonlinear change of coordinates cannot preserve a straight line or a constant difference")),
    }
}

fn origin(map: Option<&Converter>, bits: usize) -> Result<Bounds> {
    let Some(map) = map else {
        return Ok((Q::zero(), Q::zero()));
    };
    let from = &map.source().0;
    let to = &map.target().0;
    if from.log.is_some() {
        return calculus::evaluate(
            from.log.as_ref(),
            to.log.as_ref(),
            &map.0.scale,
            &Q::zero(),
            bits,
        );
    }
    if from.form.offset == to.form.offset {
        return Ok((Q::zero(), Q::zero()));
    }
    let offset = (&from.form.offset - &to.form.offset)
        / to.form
            .scale
            .as_rational()
            .ok_or_else(|| error("non-rational temperature offset"))?;
    Ok((offset.clone(), offset))
}

impl Converter {
    pub(crate) fn model_value(
        &self,
        numerator: BigInt,
        denominator: &BigUint,
        difference: bool,
    ) -> Result<f64> {
        if !difference {
            self.validate(numerator.is_positive(), numerator.is_negative())?;
        }
        if let Some(map) = &self.0.affine {
            return map.apply_ratio(numerator, denominator, difference);
        }
        let q = Q::new(numerator, denominator.clone().into());
        if difference {
            math::certify(|bits| Ok(calculus::times(factor(Some(self), bits)?, &q)))
        } else {
            self.evaluate(q)
        }
    }

    // A band endpoint is center ± sqrt(variance). Test its physical domain
    // exactly, then enclose the entire affine expression before rounding.
    pub(crate) fn model_band(
        &self,
        band: crate::numeric::affine::RootInterval,
    ) -> Result<(f64, f64)> {
        crate::operation::check()?;
        if self.0.domain != super::Domain::Finite {
            let square = band.center.magnitude().pow(2) * &band.divisor;
            self.validate(
                band.center.is_positive() && square > band.square,
                band.center.is_negative() || square < band.square,
            )?;
        }
        let distinct = !band.square.is_zero();
        let (lower, upper) = if let Some(map) = &self.0.affine {
            map.interval(band)?
        } else {
            let variance = Q::new(
                band.square.into(),
                (band.divisor * band.denominator.pow(2)).into(),
            );
            let center = Q::new(band.center, band.denominator.into());
            self.enclose_band(&center, &variance)?
        };
        if distinct && lower.partial_cmp(&upper) == Some(std::cmp::Ordering::Equal) {
            return Err(error("confidence-band interval collapses after conversion"));
        }
        Ok((lower, upper))
    }

    fn enclose_band(&self, center: &Q, variance: &Q) -> Result<(f64, f64)> {
        let width = Q::new(variance.numer().sqrt(), variance.denom().sqrt());
        let rational = &width * &width == *variance;
        let endpoint = |upper: bool| {
            math::certify(|bits| {
                let (lo, hi) = if rational {
                    (width.clone(), width.clone())
                } else {
                    math::root(variance, 2, bits)?
                };
                let source = if upper {
                    (center + lo, center + hi)
                } else {
                    (center - hi, center - lo)
                };
                let (a, b) = calculus::multiply_positive(source, factor(Some(self), bits)?);
                let (c, d) = origin(Some(self), bits)?;
                Ok((a + c, b + d))
            })
        };
        Ok((endpoint(false)?, endpoint(true)?))
    }

    pub(crate) fn signed_difference(&self, value: f64) -> Result<f64> {
        if self.source().0.log.is_none()
            && self.source().0.form.offset == self.target().0.form.offset
            && value.is_finite()
        {
            if let Some(exact) = &self.0.affine {
                return exact.apply(value);
            }
        }
        let q = finite(value)?;
        if q.is_zero() && self.is_affine() {
            return Ok(value);
        }
        math::certify(|bits| Ok(calculus::times(factor(Some(self), bits)?, &q)))
    }

    /// Map a covariance by both coordinate slopes before rounding. Offsets
    /// affect the center alone, even when one axis is a temperature.
    pub(crate) fn covariance(
        x: Option<&Self>,
        y: Option<&Self>,
        numerator: BigInt,
        denominator: BigUint,
    ) -> Result<f64> {
        if x.is_none() && y.is_none() {
            return crate::numeric::binary::signed_ratio(numerator, denominator);
        }
        let value = Q::new(numerator, denominator.into());
        math::certify(|bits| {
            let product = calculus::multiply_positive(factor(x, bits)?, factor(y, bits)?);
            Ok(calculus::times(product, &value))
        })
    }

    pub(crate) fn squared_difference(&self, q: &Q) -> Result<f64> {
        math::certify(|bits| {
            let (lo, hi) = factor(Some(self), bits)?;
            Ok(calculus::times((lo.pow(2), hi.pow(2)), q))
        })
    }

    /// Map y = m x + b into the two display coordinates. Form both
    /// coefficients before rounding, including the shift of the x origin.
    pub(crate) fn affine_model(
        x: Option<&Self>,
        y: Option<&Self>,
        intercept: f64,
        slope: f64,
    ) -> Result<(f64, f64)> {
        if x.is_none() && y.is_none() {
            return Ok((intercept, slope));
        }
        Self::affine_model_exact(x, y, &finite(intercept)?, &finite(slope)?)
    }

    /// An OLS line may only have representable coefficients after conversion.
    pub(crate) fn affine_model_exact(
        x: Option<&Self>,
        y: Option<&Self>,
        b: &Q,
        m: &Q,
    ) -> Result<(f64, f64)> {
        let ratio = |bits| -> Result<Bounds> {
            let (xl, xh) = factor(x, bits)?;
            let (yl, yh) = factor(y, bits)?;
            Ok((yl / xh, yh / xl))
        };
        if x == y && m.is_one() {
            let shift = math::certify(|bits| Ok(calculus::times(factor(y, bits)?, b)))?;
            return Ok((shift, 1.));
        }
        let new_slope = math::certify(|bits| Ok(calculus::times(ratio(bits)?, m)))?;
        let new_intercept = math::certify(|bits| {
            let (bl, bh) = calculus::times(factor(y, bits)?, b);
            let (yl, yh) = origin(y, bits)?;
            let (xl, xh) = origin(x, bits)?;
            let (sl, sh) = calculus::times((xl, xh), m);
            let (low, high) = calculus::multiply_positive((sl, sh), ratio(bits)?);
            Ok((bl + yl - high, bh + yh - low))
        })?;
        Ok((new_intercept, new_slope))
    }
}
