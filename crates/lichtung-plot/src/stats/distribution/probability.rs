//! Integrated mass and finite-domain boundary corrections for one-dimensional KDE.

use super::kernel_shape;
use crate::stats::{DensityBoundary, Kernel, SupportNorm};
use crate::{Error, Result};
use std::f64::consts::{PI, SQRT_2};

/// The actual probability curve and optional cumulative mass on the same grid.
pub(crate) struct Evaluation {
    pub(crate) density: Vec<f64>,
    pub(crate) cumulative: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Distribution {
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
fn positive(kernel: Kernel, lo: f64, hi: f64, width: f64) -> f64 {
    if width <= 0. || !lo.is_finite() {
        return 0.;
    }
    if kernel == Kernel::Gaussian {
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
        Kernel::Uniform => width * 0.5,
        Kernel::Triangular => width * 0.5 * ((1. - lo) + (1. - hi)),
        Kernel::Epanechnikov => {
            let average =
                (1. - lo) * (1. + lo) + (1. - hi) * (1. + hi) + (1. - lo) + lo * (1. - hi);
            width * 0.25 * average
        }
        Kernel::Gaussian => unreachable!(),
    }
}

// Obtain the standardized width from the original interval. Subtracting
// standardized coordinates can lose it entirely at a large sample offset.
fn probability(kernel: Kernel, lo: f64, hi: f64, width: f64) -> f64 {
    if lo >= 0. {
        positive(kernel, lo, hi, width)
    } else if hi <= 0. {
        positive(kernel, -hi, -lo, width)
    } else {
        positive(kernel, 0., -lo, -lo) + positive(kernel, 0., hi, hi)
    }
}

#[derive(Clone, Copy)]
struct Component {
    sample: f64,
    image: Option<f64>,
    left: f64,
    right: f64,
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

    fn new(sample: f64, image: Option<f64>, range: (f64, f64), h: f64, finite: bool) -> Self {
        let mut component = Self {
            sample,
            image,
            left: f64::NEG_INFINITY,
            right: f64::INFINITY,
        };
        if finite {
            component.left = component.coordinate(range.0, h);
            component.right = component.coordinate(range.1, h);
        }
        component
    }
}

impl Distribution {
    fn components(
        self,
        samples: &[f64],
        range: (f64, f64),
        h: f64,
        kernel: Kernel,
    ) -> Result<(Vec<Component>, f64, bool)> {
        use crate::data::source::reserve_source;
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
        let mut mass = 0.;
        let width = standardized(range.1, range.0, h);
        for &sample in samples {
            crate::operation::check()?;
            if reflect && !(range.0..=range.1).contains(&sample) {
                return Err(Error::Data(
                    format!("reflect requires observations inside support {range:?}; got {sample}")
                        .into(),
                ));
            }
            let images = [None, Some(range.0), Some(range.1)];
            for &image in &images[..if reflect { 3 } else { 1 }] {
                let component = Component::new(sample, image, range, h, finite);
                mass += if finite {
                    probability(kernel, component.left, component.right, width)
                } else {
                    1.
                };
                components.push(component);
            }
        }
        if !mass.is_finite() || mass <= 0. {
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
        kernel: Kernel,
    ) -> Result<Evaluation> {
        use crate::data::source::reserve_source;
        if !self.cumulative
            && self.boundary == DensityBoundary::Truncate
            && self.norm == SupportNorm::WholeDensity
        {
            return Ok(Evaluation {
                density: super::density_kde(samples, grid, h, kernel)?,
                cumulative: None,
            });
        }
        #[cfg(test)]
        super::KDE_CALLS.with(|count| count.set(count.get() + 1));
        let range = (grid[0], grid[grid.len() - 1]);
        let (components, mass, finite) = self.components(samples, range, h, kernel)?;
        let normalizer = if kernel == Kernel::Gaussian {
            (2. * PI).sqrt()
        } else {
            1.
        };
        let mut density = Vec::new();
        reserve_source(&mut density, grid.len())?;
        let mut cumulative = self.cumulative.then(Vec::new);
        if let Some(values) = &mut cumulative {
            reserve_source(values, grid.len())?;
        }
        for &x in grid {
            let mut sum = 0.;
            let mut integral = 0.;
            let span = if !finite {
                f64::INFINITY
            } else if self.decreasing {
                standardized(range.1, x, h)
            } else {
                standardized(x, range.0, h)
            };
            for chunk in components.chunks(1024) {
                crate::operation::checkpoint()?;
                for &component in chunk {
                    let z = component.coordinate(x, h);
                    sum += kernel_shape(kernel, z);
                    if self.cumulative {
                        integral += if self.decreasing {
                            probability(kernel, z, component.right, span)
                        } else {
                            probability(kernel, component.left, z, span)
                        };
                    }
                }
            }
            let ratio = sum / mass;
            let y = if ratio.is_finite() {
                (ratio / normalizer) / h
            } else {
                (sum / (h * mass)) / normalizer
            };
            if !y.is_finite() || y < 0. || !integral.is_finite() {
                return Err(Error::Data(
                    format!("density: invalid estimate at {x}").into(),
                ));
            }
            density.push(y);
            if let Some(values) = &mut cumulative {
                values.push((integral / mass).clamp(0., 1.));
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
        let curve = policy.evaluate(&[0.], &grid, 2., Kernel::Triangular)?;
        assert_eq!(curve.density, [0.25, 0.5, 0.25]);
        assert_eq!(curve.cumulative.unwrap(), [0.125, 0.5, 0.875]);
        policy.norm = SupportNorm::WithinSupport;
        let curve = policy.evaluate(&[0.], &grid, 2., Kernel::Triangular)?;
        assert!((curve.density[1] - 2. / 3.).abs() < 1e-15);
        assert_eq!(curve.cumulative.unwrap(), [0., 0.5, 1.]);
        assert!(policy
            .evaluate(&[4.], &grid, 2., Kernel::Triangular)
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
        let tiny = policy.evaluate(&[0.], &[-0.01, 0., 0.01], 1e308, Kernel::Gaussian)?;
        assert!((tiny.density[1] - 50.).abs() < 1e-10);
        let distant = policy.evaluate(&[1e150], &[-0.3, 0., 0.3], 1e155, Kernel::Triangular)?;
        assert!((distant.density[0] - 1. / 0.6).abs() < 1e-12);
        assert_eq!(distant.cumulative.unwrap(), [0., 0.5, 1.]);
        let tail = policy.evaluate(&[0.], &[9., 9. + 5e-11, 9. + 1e-10], 1., Kernel::Gaussian)?;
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
        let curve = policy.evaluate(&[0.], &grid, 1., Kernel::Epanechnikov)?;
        assert_eq!(curve.density, [1.5, 1.125, 0., 0.]);
        assert_eq!(curve.cumulative.unwrap(), [1., 0.3125, 0., 0.]);
        assert!(policy
            .evaluate(&[-0.1], &grid, 1., Kernel::Gaussian)
            .is_err());
        // When both images extend beyond the opposite edge, their combined
        // mass still has to normalize to one within the domain.
        let broad = policy.evaluate(&[1.], &grid, 5., Kernel::Uniform)?;
        assert!((broad.density[0] - 0.5).abs() < 1e-15);
        assert!((broad.cumulative.unwrap()[1] - 0.75).abs() < 1e-15);
        Ok(())
    }
}
