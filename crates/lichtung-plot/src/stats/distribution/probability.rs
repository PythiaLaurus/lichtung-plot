//! Integrated mass and finite-domain boundary corrections for one-dimensional KDE.

use super::{kernel_shape, Evaluator};
use crate::data::source::reserve_source;
use crate::numeric::binary::{signed_ratio, units, BinarySum};
use crate::stats::{DensityBoundary, Kernel, SupportNorm};
use crate::{Error, Result};
use num_bigint::BigUint;
use std::f64::consts::{PI, SQRT_2};

/// The actual probability curve and optional cumulative mass on the same grid.
pub(crate) struct Evaluation {
    pub(crate) density: Vec<f64>,
    pub(crate) cumulative: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Distribution<'a> {
    pub(crate) weights: Option<&'a [f64]>,
    pub(crate) share: Option<(f64, f64)>,
    pub(crate) support: Option<(f64, f64)>,
    pub(crate) boundary: DensityBoundary,
    pub(crate) norm: SupportNorm,
    pub(crate) cumulative: bool,
    pub(crate) decreasing: bool,
}

fn standardized(x: f64, sample: f64, bandwidth: f64) -> f64 {
    let delta = x - sample;
    if delta.is_finite() {
        delta / bandwidth
    } else {
        x / bandwidth - sample / bandwidth
    }
}

// Integrate on the positive half-axis. Keeping the shorter tail avoids
// subtracting two CDF values rounded to one. Compact supports use factored
// differences so a narrow interval near +1 retains its probability.
fn positive(kernel: &Evaluator, lo: f64, hi: f64, width: f64) -> f64 {
    if width <= 0. || !lo.is_finite() {
        return 0.;
    }
    if matches!(kernel, Evaluator::Gaussian) {
        use statrs::function::erf::{erf, erfc};
        // A CDF difference loses significant digits for close endpoints.
        // Integrate the normal density about the midpoint through order
        // four. At this cutoff the omitted relative term is below 1e-15.
        if hi < 40. && width * hi.max(1.) <= 0.01 {
            let m = lo.midpoint(hi);
            let square = m * m;
            let w2 = width * width;
            let correction =
                1. + w2 * ((square - 1.) / 24. + w2 * ((square - 6.) * square + 3.) / 1920.);
            return width * ((-0.5 * square).exp() / (2. * PI).sqrt()) * correction;
        }
        if hi <= 0.5 {
            return 0.5 * (erf(hi / SQRT_2) - erf(lo / SQRT_2));
        }
        return 0.5 * (erfc(lo / SQRT_2) - erfc(hi / SQRT_2));
    }
    if lo >= 1. {
        return 0.;
    }
    let width = if hi > 1. { 1. - lo } else { width };
    let hi = hi.min(1.);
    match kernel {
        Evaluator::Uniform => width * 0.5,
        Evaluator::Triangular => width * 0.5 * ((1. - lo) + (1. - hi)),
        Evaluator::Epanechnikov => {
            let average =
                (1. - lo) * (1. + lo) + (1. - hi) * (1. + hi) + (1. - lo) + lo * (1. - hi);
            width * 0.25 * average
        }
        Evaluator::Gaussian | Evaluator::Function(_) => unreachable!(),
    }
}

// Obtain the standardized width from the original interval. Subtracting
// standardized coordinates can lose it entirely at a large sample offset.
fn probability(kernel: &Evaluator, lo: f64, hi: f64, width: f64, reflected: bool) -> Result<f64> {
    if let Evaluator::Function(law) = kernel {
        return if reflected {
            law.mass(-hi, -lo, width)
        } else {
            law.mass(lo, hi, width)
        };
    }
    Ok(if lo >= 0. {
        positive(kernel, lo, hi, width)
    } else if hi <= 0. {
        positive(kernel, -hi, -lo, width)
    } else {
        positive(kernel, 0., -lo, -lo) + positive(kernel, 0., hi, hi)
    })
}

#[derive(Clone, Copy)]
struct Component {
    sample: f64,
    image: Option<f64>,
    weight: f64,
    left: f64,
    right: f64,
    previous_cdf: Option<f64>,
}

impl Component {
    // Evaluate the image about b via (x-b) + (sample-b). Constructing
    // 2*b-sample in the original units can overflow even on a legal support.
    fn coordinate(self, x: f64, h: f64) -> f64 {
        self.image.map_or_else(
            || standardized(x, self.sample, h),
            |b| standardized(x, b, h) + standardized(self.sample, b, h),
        )
    }

    // The original component advances along the kernel. Its reflection
    // traverses the same CDF in reverse. Validate each sampled coordinate,
    // even for a non-cumulative plot.
    fn checked_cdf(&mut self, kernel: &Evaluator, z: f64) -> Result<Option<f64>> {
        let Evaluator::Function(law) = kernel else {
            return Ok(None);
        };
        let u = if self.image.is_some() { -z } else { z };
        let Some(current) = law.checked_cdf(u)? else {
            return Ok(None);
        };
        if self.previous_cdf.is_some_and(|previous| {
            if self.image.is_some() {
                current > previous
            } else {
                current < previous
            }
        }) {
            return Err(Error::Data(
                format!("kernel CDF is not monotone at {u}").into(),
            ));
        }
        self.previous_cdf = Some(current);
        Ok(Some(current))
    }

    fn new(sample: f64, image: Option<f64>, range: (f64, f64), h: f64, finite: bool) -> Self {
        let mut component = Self {
            sample,
            image,
            weight: 1.,
            left: f64::NEG_INFINITY,
            right: f64::INFINITY,
            previous_cdf: None,
        };
        if finite {
            component.left = component.coordinate(range.0, h);
            component.right = component.coordinate(range.1, h);
        }
        component
    }
}

// Keep the common unweighted summation order. When weights are supplied,
// avoid forming rounded w / max(w) or w * p: either may underflow before
// conditioning or dividing by a very narrow bandwidth.
struct MixtureSum {
    raw: f64,
    weighted: Option<BinarySum>,
}

impl MixtureSum {
    fn new(weighted: bool) -> Self {
        Self {
            raw: 0.,
            weighted: weighted.then(BinarySum::new),
        }
    }
    fn add(&mut self, weight: f64, value: f64) {
        if let Some(sum) = &mut self.weighted {
            sum.add_product(weight, value);
        } else {
            self.raw += value;
        }
    }
    fn finish(self) -> MixtureMass {
        MixtureMass {
            raw: self.raw,
            exact: self.weighted.map(|sum| sum.finish().into_parts().1),
        }
    }
}

struct MixtureMass {
    raw: f64,
    exact: Option<BigUint>,
}

impl MixtureMass {
    fn ratio(
        self,
        total: &Self,
        normalizer: f64,
        h: f64,
        share: Option<(f64, f64)>,
    ) -> Result<f64> {
        if let (Some(numerator), Some(denominator)) = (self.exact, &total.exact) {
            let mut numerator = numerator << 2148_usize;
            let mut denominator =
                denominator * units(normalizer)?.magnitude() * units(h)?.magnitude();
            if let Some((mass, pool)) = share {
                numerator *= units(mass)?.magnitude();
                denominator *= units(pool)?.magnitude();
            }
            return signed_ratio(numerator.into(), denominator)
                .map_err(|_| Error::Data("weighted density exceeds finite binary64".into()));
        }
        if let Some((mass, pool)) = share {
            return signed_ratio(
                (units(self.raw)? * units(mass)?) << 2148_usize,
                units(total.raw)?.magnitude()
                    * units(pool)?.magnitude()
                    * units(normalizer)?.magnitude()
                    * units(h)?.magnitude(),
            );
        }
        let ratio = self.raw / total.raw;
        Ok(if ratio.is_finite() {
            (ratio / normalizer) / h
        } else {
            (self.raw / (h * total.raw)) / normalizer
        })
    }
}

impl Distribution<'_> {
    fn components(
        self,
        samples: &[f64],
        range: (f64, f64),
        h: f64,
        kernel: &Evaluator,
    ) -> Result<(Vec<Component>, MixtureMass, bool)> {
        let reflect = self.boundary == DensityBoundary::Reflect;
        let finite = reflect || self.norm == SupportNorm::WithinSupport;
        let mut components = Vec::new();
        reserve_source(
            &mut components,
            samples
                .len()
                .checked_mul(if reflect { 3 } else { 1 })
                .ok_or_else(|| Error::Data("density: too many reflected samples".into()))?,
        )?;
        let mut mass = MixtureSum::new(self.weights.is_some());
        let width = standardized(range.1, range.0, h);
        for (i, &sample) in samples.iter().enumerate() {
            crate::operation::check()?;
            if reflect && !(range.0..=range.1).contains(&sample) {
                return Err(Error::Data(
                    format!("reflect requires observations inside support {range:?}; got {sample}")
                        .into(),
                ));
            }
            let images = [None, Some(range.0), Some(range.1)];
            for &image in &images[..if reflect { 3 } else { 1 }] {
                let mut component = Component::new(sample, image, range, h, finite);
                if let Some(weights) = self.weights {
                    component.weight = weights[i];
                }
                mass.add(
                    component.weight,
                    if finite {
                        probability(
                            kernel,
                            component.left,
                            component.right,
                            width,
                            component.image.is_some(),
                        )?
                    } else {
                        1.
                    },
                );
                components.push(component);
            }
        }
        let mass = mass.finish();
        if mass
            .exact
            .as_ref()
            .map_or(!mass.raw.is_finite() || mass.raw <= 0., |m| m.bits() == 0)
        {
            return Err(Error::Data(
                "density: support has no representable positive probability mass".into(),
            ));
        }
        Ok((components, mass, finite))
    }

    pub(crate) fn evaluate(
        self,
        samples: &[f64],
        grid: &[f64],
        h: f64,
        kernel: &Kernel,
    ) -> Result<Evaluation> {
        self.evaluate_fitted(samples, grid, h, &Evaluator::prepare(kernel)?)
    }
    pub(crate) fn evaluate_fitted(
        self,
        samples: &[f64],
        grid: &[f64],
        h: f64,
        kernel: &Evaluator,
    ) -> Result<Evaluation> {
        if self.weights.is_none()
            && self.share.is_none()
            && !self.cumulative
            && !matches!(kernel, Evaluator::Function(f) if f.has_cdf())
            && self.boundary == DensityBoundary::Truncate
            && self.norm == SupportNorm::WholeDensity
        {
            return Ok(Evaluation {
                density: super::fitted_kde(samples, grid, h, kernel)?,
                cumulative: None,
            });
        }
        #[cfg(test)]
        super::KDE_CALLS.with(|count| count.set(count.get() + 1));
        let range = self.support.unwrap_or((grid[0], grid[grid.len() - 1]));
        let (mut components, mass, finite) = self.components(samples, range, h, kernel)?;
        let normalizer = kernel.normalizer();
        let mut density = Vec::new();
        reserve_source(&mut density, grid.len())?;
        let mut cumulative = self.cumulative.then(Vec::new);
        if let Some(values) = &mut cumulative {
            reserve_source(values, grid.len())?;
        }
        for &x in grid {
            let mut sum = MixtureSum::new(self.weights.is_some());
            let mut integral = MixtureSum::new(self.cumulative && self.weights.is_some());
            let span = if !finite {
                f64::INFINITY
            } else if self.decreasing {
                standardized(range.1, x, h)
            } else {
                standardized(x, range.0, h)
            };
            for chunk in components.chunks_mut(1024) {
                crate::operation::checkpoint()?;
                for component in chunk {
                    let z = component.coordinate(x, h);
                    let cdf = component.checked_cdf(kernel, z)?;
                    let reflected = component.image.is_some();
                    sum.add(component.weight, kernel_shape(kernel, z, reflected)?);
                    if self.cumulative {
                        let mass = if self.decreasing {
                            probability(kernel, z, component.right, span, reflected)?
                        } else if let Some(mass) = cdf.filter(|_| !finite) {
                            mass
                        } else {
                            probability(kernel, component.left, z, span, reflected)?
                        };
                        integral.add(component.weight, mass);
                    }
                }
            }
            let y = sum.finish().ratio(&mass, normalizer, h, self.share)?;
            if !y.is_finite() || y < 0. || !integral.raw.is_finite() {
                return Err(Error::Data(
                    format!("density: invalid estimate at {x}").into(),
                ));
            }
            density.push(y);
            if let Some(values) = &mut cumulative {
                let share = self.share.map_or(1., |(weight, pool)| weight / pool);
                values.push(
                    integral
                        .finish()
                        .ratio(&mass, 1., 1., self.share)?
                        .clamp(0., share),
                );
            }
        }
        Ok(Evaluation {
            density,
            cumulative,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangular_density_distinguishes_full_and_conditional_probability() -> Result<()> {
        let grid = [-1., 0., 1.];
        let mut policy = Distribution {
            cumulative: true,
            ..Distribution::default()
        };
        let curve = policy.evaluate(&[0.], &grid, 2., &Kernel::Triangular)?;
        assert_eq!(curve.density, [0.25, 0.5, 0.25]);
        assert_eq!(curve.cumulative.unwrap(), [0.125, 0.5, 0.875]);
        policy.norm = SupportNorm::WithinSupport;
        let curve = policy.evaluate(&[0.], &grid, 2., &Kernel::Triangular)?;
        assert!((curve.density[1] - 2. / 3.).abs() < 1e-15);
        assert_eq!(curve.cumulative.unwrap(), [0., 0.5, 1.]);
        policy.share = Some((1., 4.));
        let contribution = policy.evaluate(&[0.], &grid, 2., &Kernel::Triangular)?;
        assert!((contribution.density[1] - 1. / 6.).abs() < 1e-15);
        assert_eq!(contribution.cumulative.unwrap(), [0., 0.125, 0.25]);
        policy.share = None;
        // Interior evaluation nodes must not truncate the conditioning interval.
        policy.support = Some((-2., 2.));
        let interior = policy.evaluate(&[0.], &grid, 2., &Kernel::Triangular)?;
        assert_eq!(interior.density, [0.25, 0.5, 0.25]);
        assert_eq!(interior.cumulative.unwrap(), [0.125, 0.5, 0.875]);
        assert!(policy
            .evaluate(&[4.], &grid, 2., &Kernel::Triangular)
            .is_err());
        Ok(())
    }

    #[test]
    fn conditioning_preserves_mass_at_extreme_bandwidths_and_offsets() -> Result<()> {
        let policy = Distribution {
            norm: SupportNorm::WithinSupport,
            cumulative: true,
            ..Distribution::default()
        };
        let weighted = Distribution {
            weights: Some(&[1e-240, 1e200]),
            ..policy
        };
        let rare = weighted.evaluate(&[0., 10.], &[-1., 0., 1.], 2., &Kernel::Triangular)?;
        assert!((rare.density[0] - 1. / 3.).abs() < 1e-15);
        assert_eq!(rare.cumulative.unwrap(), [0., 0.5, 1.]);
        let tiny = policy.evaluate(&[0.], &[-0.01, 0., 0.01], 1e308, &Kernel::Gaussian)?;
        assert!((tiny.density[1] - 50.).abs() < 1e-10);
        let distant = policy.evaluate(&[1e150], &[-0.3, 0., 0.3], 1e155, &Kernel::Triangular)?;
        assert!((distant.density[0] - 1. / 0.6).abs() < 1e-12);
        assert_eq!(distant.cumulative.unwrap(), [0., 0.5, 1.]);
        let flat = Kernel::function(|_| Ok(1.)).support((-2., 2.)).into();
        let offset = policy.evaluate(&[-1e16], &[0., 1., 2.], 1e16, &flat)?;
        assert!((offset.density[0] - 0.5).abs() < 1e-14);
        assert!((offset.cumulative.unwrap()[1] - 0.5).abs() < 1e-14);
        let tail = policy.evaluate(&[0.], &[9., 9. + 5e-11, 9. + 1e-10], 1., &Kernel::Gaussian)?;
        assert!((tail.density[1] * ((9. + 1e-10) - 9.) - 1.).abs() < 1e-11);
        Ok(())
    }

    #[test]
    fn reflected_mass_uses_the_physical_boundary_and_respects_direction() -> Result<()> {
        let policy = Distribution {
            boundary: DensityBoundary::Reflect,
            cumulative: true,
            decreasing: true,
            ..Distribution::default()
        };
        let grid = [0., 0.5, 1., 2.];
        let curve = policy.evaluate(&[0.], &grid, 1., &Kernel::Epanechnikov)?;
        assert_eq!(curve.density, [1.5, 1.125, 0., 0.]);
        assert_eq!(curve.cumulative.unwrap(), [1., 0.3125, 0., 0.]);
        assert!(policy
            .evaluate(&[-0.1], &grid, 1., &Kernel::Gaussian)
            .is_err());
        // When both images extend beyond the opposite edge, their combined
        // mass still has to normalize to one within the domain.
        let broad = policy.evaluate(&[1.], &grid, 5., &Kernel::Uniform)?;
        assert!((broad.density[0] - 0.5).abs() < 1e-15);
        assert!((broad.cumulative.unwrap()[1] - 0.75).abs() < 1e-15);
        Ok(())
    }

    #[test]
    fn reflection_reverses_an_asymmetric_law_and_its_integral() -> Result<()> {
        let policy = Distribution {
            boundary: DensityBoundary::Reflect,
            cumulative: true,
            ..Distribution::default()
        };
        // On [-1,1] take K(u)=(1+u)/2. A sample at the lower
        // boundary gives K(x)+K(-x)=1 across the first unit.
        let kernel = Kernel::function(|x| Ok(1. + x))
            .support((-1., 1.))
            .cdf(|x| Ok(0.25 * (x + 1.).powi(2)))
            .into();
        let grid = [0., 0.25, 0.75, 1., 2.];
        let curve = policy.evaluate(&[0.], &grid, 1., &kernel)?;
        for (y, want) in curve.density.iter().zip([1., 1., 1., 1., 0.]) {
            assert!((y - want).abs() < 1e-12);
        }
        for (p, want) in curve
            .cumulative
            .unwrap()
            .iter()
            .zip([0., 0.25, 0.75, 1., 1.])
        {
            assert!((p - want).abs() < 1e-12);
        }
        Ok(())
    }
}
