//! Explicit statistical calibration and Euclidean distance in data units.
use super::{dyadic, invalid, BigUint, DisplayMaps, Matrix, Sample, Shape};
use crate::{data::GroupKey, units::Unit, Result};

/// Statistical or metric interpretation of a data ellipse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EllipseMethod {
    /// Robust Student t iteration.
    StudentT,
    /// Reliability-weighted sample covariance.
    Norm,
    /// Distance from the declared or weighted center.
    Euclid,
}
impl EllipseMethod {
    /// Stable recipe name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::StudentT => "t",
            Self::Norm => "norm",
            Self::Euclid => "euclid",
        }
    }
}

/// Parameters for one statistically calibrated contour or distance circle.
#[derive(Clone, Debug)]
pub struct EllipseSpec(pub(crate) Policy);

#[derive(Clone, Debug)]
pub(crate) enum Policy {
    Student {
        level: f64,
        nu: f64,
        tolerance: f64,
        max_iterations: usize,
    },
    Normal(f64),
    Distance {
        radius: f64,
        unit: Option<Unit>,
        center: Option<[f64; 2]>,
    },
}
fn probability(p: f64) -> Result<f64> {
    if p > 0. && p < 1. {
        Ok(p)
    } else {
        Err(invalid("level must be strictly between zero and one"))
    }
}
fn positive(value: f64, name: &str) -> Result<f64> {
    if value.is_finite() && value > 0. {
        Ok(value)
    } else {
        Err(invalid(&format!("{name} must be positive and finite")))
    }
}
impl EllipseSpec {
    /// Robust t estimate with ν=5, absolute weight tolerance 0.01 and 25 iterations.
    pub fn student_t(level: f64) -> Result<Self> {
        Ok(Self(Policy::Student {
            level: probability(level)?,
            nu: 5.,
            tolerance: 0.01,
            max_iterations: 25,
        }))
    }
    /// Weighted normal scatter with finite-sample F scaling.
    pub fn norm(level: f64) -> Result<Self> {
        Ok(Self(Policy::Normal(probability(level)?)))
    }
    /// Radius in the original horizontal difference unit unless explicitly specified.
    pub fn euclid(radius: f64) -> Result<Self> {
        Ok(Self(Policy::Distance {
            radius: positive(radius, "radius")?,
            unit: None,
            center: None,
        }))
    }
    /// Set the Student t degrees-of-freedom parameter.
    pub fn nu(mut self, value: f64) -> Result<Self> {
        let Policy::Student { nu, .. } = &mut self.0 else {
            return Err(invalid("nu requires method t"));
        };
        *nu = positive(value, "nu")?;
        Ok(self)
    }
    /// Set the maximum permitted absolute change in each reweighting coefficient.
    pub fn tolerance(mut self, value: f64) -> Result<Self> {
        let Policy::Student { tolerance, .. } = &mut self.0 else {
            return Err(invalid("tolerance requires method t"));
        };
        *tolerance = positive(value, "tolerance")?;
        Ok(self)
    }
    /// Set a positive iteration limit for robust fitting.
    pub fn max_iterations(mut self, value: usize) -> Result<Self> {
        let Policy::Student { max_iterations, .. } = &mut self.0 else {
            return Err(invalid("max_iterations requires method t"));
        };
        if value == 0 {
            return Err(invalid("max_iterations must be positive"));
        }
        *max_iterations = value;
        Ok(self)
    }
    /// Supply a center in the original coordinate units for a distance circle.
    pub fn center(mut self, value: [f64; 2]) -> Result<Self> {
        let Policy::Distance { center, .. } = &mut self.0 else {
            return Err(invalid("a supplied center requires euclid"));
        };
        if !value.iter().all(|v| v.is_finite()) {
            return Err(invalid("center must be finite"));
        }
        *center = Some(value);
        Ok(self)
    }
    /// Declare the physical distance unit for a Euclidean radius.
    pub fn radius_unit(mut self, value: Unit) -> Result<Self> {
        let Policy::Distance { unit, .. } = &mut self.0 else {
            return Err(invalid("radius_unit requires euclid"));
        };
        *unit = Some(value);
        Ok(self)
    }
    /// Selected method.
    pub const fn method(&self) -> EllipseMethod {
        match self.0 {
            Policy::Student { .. } => EllipseMethod::StudentT,
            Policy::Normal(_) => EllipseMethod::Norm,
            Policy::Distance { .. } => EllipseMethod::Euclid,
        }
    }
    /// Actual coverage level, absent for distance circles.
    pub const fn level(&self) -> Option<f64> {
        match self.0 {
            Policy::Student { level, .. } | Policy::Normal(level) => Some(level),
            Policy::Distance { .. } => None,
        }
    }
    /// Actual declared radius, absent for probabilistic contours.
    pub const fn radius(&self) -> Option<f64> {
        if let Policy::Distance { radius, .. } = self.0 {
            Some(radius)
        } else {
            None
        }
    }
    /// Actual (ν, tolerance, iteration limit) for a robust fit.
    pub const fn solver(&self) -> Option<(f64, f64, usize)> {
        if let Policy::Student {
            nu,
            tolerance,
            max_iterations,
            ..
        } = self.0
        {
            Some((nu, tolerance, max_iterations))
        } else {
            None
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum EllipseMode {
    Scatter(f64),
    Data(EllipseSpec),
}
impl EllipseMode {
    pub(crate) fn center(&self) -> Option<[f64; 2]> {
        match self {
            Self::Data(EllipseSpec(Policy::Distance { center, .. })) => *center,
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct DataFit {
    pub spec: EllipseSpec,
    pub df: Option<(usize, usize)>,
    pub factor: Option<f64>,
    pub iterations: Option<usize>,
    pub radius_unit: Option<Unit>,
}

pub(super) enum Contour {
    Scatter(Shape, f64),
    Fitted(Shape, f64, DataFit),
    Circle([f64; 2], [f64; 2], DataFit),
}

fn rank_error(group: Option<&GroupKey>) -> crate::Error {
    invalid(&format!(
        "group {group:?}: positive-weight pairs have rank below two"
    ))
}
#[allow(
    clippy::cast_precision_loss,
    reason = "sample sizes are bounded by the observation allocation"
)]
pub(super) fn fit(
    sample: &Sample,
    group: Option<&GroupKey>,
    mode: &EllipseMode,
    source: [Option<&Unit>; 2],
    effective: &[Option<Unit>; 2],
    maps: DisplayMaps<'_>,
) -> Result<Contour> {
    let EllipseMode::Data(spec) = mode else {
        let EllipseMode::Scatter(k) = mode else {
            unreachable!()
        };
        return Ok(Contour::Scatter(sample.moments(group)?.display(maps)?, *k));
    };
    let mut fit = DataFit {
        spec: spec.clone(),
        df: None,
        factor: None,
        iterations: None,
        radius_unit: None,
    };
    if let Policy::Distance {
        radius,
        unit,
        center,
    } = &spec.0
    {
        let position = match center {
            Some(value) => maps.point(*value)?,
            None => sample.mean(group, maps)?,
        };
        let metric = if let Some(unit) = unit {
            Some(unit.clone())
        } else {
            source[0]
                .or(effective[0].as_ref())
                .map(Unit::difference)
                .transpose()?
        };
        let mut radii = [*radius; 2];
        for i in 0..2 {
            match (&metric, &effective[i]) {
                (None, None) => {}
                (Some(m), Some(axis)) => {
                    let conversion = m.converter_to(&axis.difference()?)?;
                    if !conversion.is_affine() {
                        return Err(invalid("radius requires a common linear distance unit"));
                    }
                    radii[i] = positive(conversion.convert(*radius)?, "converted radius")?;
                }
                _ => return Err(invalid("euclid requires compatible units on both axes")),
            }
        }
        fit.radius_unit = metric;
        return Ok(Contour::Circle(position, radii, fit));
    }
    let n = sample.pairs.len();
    if n < 4 {
        return Err(invalid(&format!(
            "group {group:?}: expected at least four valid pairs; got {n}"
        )));
    }
    let moments = sample.moments(group)?;
    if moments.relative_det <= 0. {
        return Err(rank_error(group));
    }
    let shape = if let Some(solver) = spec.solver() {
        let origin = DisplayMaps::default().center(moments.first, &moments.mass)?;
        let (robust, iterations) = sample.student(group, origin, solver, maps)?;
        fit.iterations = Some(iterations);
        robust
    } else {
        moments.display(maps)?
    };
    let level = spec.level().expect("statistical method");
    let d = (n - 1) as f64;
    // For d >= 3, the squared scale is 2p * (1 + (1/2 + 1/d)p + O(p²)).
    // Below this cutoff the correction is smaller than roundoff, while
    // dividing by d first can lose subnormal bits or round to zero.
    let squared = if level <= f64::EPSILON / 4. {
        2. * level
    } else {
        d * ((-2. / d) * (-level).ln_1p()).exp_m1()
    };
    let factor = positive(squared.sqrt(), "F scale")?;
    fit.df = Some((2, n - 1));
    fit.factor = Some(factor);
    Ok(Contour::Fitted(shape, factor, fit))
}

impl Sample {
    fn mean(&self, group: Option<&GroupKey>, maps: DisplayMaps<'_>) -> Result<[f64; 2]> {
        use crate::numeric::binary::units;
        use num_bigint::BigInt;
        let [mut total, mut first, mut second] = [const { BigInt::ZERO }; 3];
        for (i, point) in self.pairs.iter().enumerate() {
            if i.is_multiple_of(256) {
                crate::operation::checkpoint()?;
            }
            let w = units(self.weights.as_ref().map_or(1., |values| values[i]))?;
            first += &w * units(point[0])?;
            second += &w * units(point[1])?;
            total += w;
        }
        if total == BigInt::ZERO {
            return Err(invalid(&format!("group {group:?}: no positive mass")));
        }
        maps.center([first, second], &(total.magnitude() << 1074_usize))
    }
    // Normalize each coordinate independently. The triangular residual
    // decomposition avoids forming inverse matrices and raw squared distances.
    #[allow(clippy::cast_precision_loss, reason = "n counts allocated valid pairs")]
    fn student(
        &self,
        group: Option<&GroupKey>,
        origin: [f64; 2],
        (nu, tol, limit): (f64, f64, usize),
        display: DisplayMaps<'_>,
    ) -> Result<(Shape, usize)> {
        use crate::data::source::collect_source;
        let n = self.pairs.len() as f64;
        let weight = |i: usize| self.weights.as_ref().map_or(1., |w| w[i]);
        let mut scale = [0_f64; 2];
        let mut max_weight = 0_f64;
        for (i, p) in self.pairs.iter().enumerate() {
            if weight(i) > 0. {
                max_weight = max_weight.max(weight(i));
                for j in 0..2 {
                    scale[j] = scale[j].max((p[j] - origin[j]).abs());
                }
            }
        }
        let total: f64 = (0..self.pairs.len()).map(|i| weight(i) / max_weight).sum();
        let mut points = collect_source(
            self.pairs
                .iter()
                .enumerate()
                .filter(|(i, _)| weight(*i) > 0.)
                .map(|(i, p)| {
                    let base = n * (weight(i) / max_weight) / total;
                    Ok(WeightedPoint {
                        coords: [(p[0] - origin[0]) / scale[0], (p[1] - origin[1]) / scale[1]],
                        base,
                        mass: base * (1. + 2. / nu),
                    })
                }),
        )?;
        let mut center = [0.; 2];
        for iteration in 1..=limit {
            crate::operation::checkpoint()?;
            let (shape, total) = scatter(&points, center)?;
            let variance = shape[0][0] / total;
            let slope = shape[0][1] / shape[0][0];
            let mut residual = 0.;
            for p in &points {
                let delta = p.delta(center);
                let r = (-slope).mul_add(delta[0], delta[1]);
                residual += p.mass * r * r;
            }
            let residual = residual / total;
            if !(variance > 0. && residual > 0.) {
                return Err(rank_error(group));
            }
            let mut change = 0_f64;
            let mut sum = 0.;
            let mut next = [0.; 2];
            for (i, p) in points.iter_mut().enumerate() {
                if i.is_multiple_of(512) {
                    crate::operation::checkpoint()?;
                }
                let delta = p.delta(center);
                let r = (-slope).mul_add(delta[0], delta[1]);
                let distance = delta[0] * delta[0] / variance + r * r / residual;
                let mass = p.base * ((nu + 2.) / (nu + distance));
                change = change.max((mass - p.mass).abs());
                p.mass = mass;
                sum += mass;
                for (v, x) in next.iter_mut().zip(p.coords) {
                    *v += mass * x;
                }
            }
            center = next.map(|v| v / sum);
            if change <= tol {
                let (matrix, _) = scatter(&points, center)?;
                let mut fitted = Shape::supplied(center, matrix).map_err(|_| rank_error(group))?;
                if fitted.relative_det == 0. {
                    return Err(rank_error(group));
                }
                // Restore the original coordinate scales together with the
                // requested units. The iteration and rank test stay normalized.
                let position = |i: usize| -> Result<_> {
                    Ok(dyadic(scale[i])? * dyadic(center[i])? + (dyadic(origin[i])? << 1074_usize))
                };
                let entry = |i: usize, j: usize| -> Result<_> {
                    Ok(dyadic(matrix[i][j])? * dyadic(scale[i])? * dyadic(scale[j])?)
                };
                fitted.center = display.center(
                    [position(0)?, position(1)?],
                    &(BigUint::from(1u8) << 2148_usize),
                )?;
                fitted.matrix = display.covariance(
                    [entry(0, 0)?, entry(0, 1)?, entry(1, 1)?],
                    BigUint::from(self.pairs.len()) << 3222_usize,
                )?;
                return Ok((fitted, iteration));
            }
        }
        Err(invalid(&format!(
            "group {group:?}: t did not converge after {limit} iterations"
        )))
    }
}
struct WeightedPoint {
    coords: [f64; 2],
    base: f64,
    mass: f64,
}
impl WeightedPoint {
    fn delta(&self, center: [f64; 2]) -> [f64; 2] {
        [self.coords[0] - center[0], self.coords[1] - center[1]]
    }
}
fn scatter(points: &[WeightedPoint], center: [f64; 2]) -> Result<(Matrix, f64)> {
    let mut shape = [[0.; 2]; 2];
    let mut total = 0.;
    for (i, p) in points.iter().enumerate() {
        if i.is_multiple_of(512) {
            crate::operation::checkpoint()?;
        }
        let [x, y] = p.delta(center);
        shape[0][0] += p.mass * x * x;
        shape[0][1] += p.mass * x * y;
        shape[1][1] += p.mass * y * y;
        total += p.mass;
    }
    shape[1][0] = shape[0][1];
    Ok((shape, total))
}
