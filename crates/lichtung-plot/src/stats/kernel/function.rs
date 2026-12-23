//! Probability laws supplied as nonnegative functions of a standardized distance.
use super::Kernel;
use crate::{Error, Result};
use std::sync::Arc;

mod quadrature;
type Scalar = dyn Fn(f64) -> Result<f64> + Send + Sync + std::panic::RefUnwindSafe;

#[derive(Clone)]
struct Function(Arc<Scalar>);

impl PartialEq for Function {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl std::fmt::Debug for Function {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Function").finish_non_exhaustive()
    }
}

impl Function {
    fn call(&self, x: f64, role: &str) -> Result<f64> {
        crate::operation::checkpoint()?;
        let value = crate::operation::external(|| (self.0)(x))
            .map_err(|error| error.with_prefix(&format!("kernel {role} at {x}")))?;
        crate::operation::checkpoint()?;
        if value.is_finite() && value >= 0. {
            Ok(value)
        } else {
            Err(Error::Data(
                format!("kernel {role} at {x} must be finite and nonnegative, got {value}").into(),
            ))
        }
    }
}

/// A dimensionless shape with optional finite support and integral data.
/// Its integral must be positive and finite. A CDF describes the normalized law.
#[derive(Clone, Debug, PartialEq)]
pub struct KernelFunction {
    shape: Function,
    support: Option<(f64, f64)>,
    integral: Option<f64>,
    cdf: Option<Function>,
    atol: f64,
    rtol: f64,
    max_evals: usize,
}

impl Kernel {
    /// Define an unnormalized kernel on the real line, optionally narrowed by `support`.
    #[must_use]
    pub fn function<F>(shape: F) -> KernelFunction
    where
        F: Fn(f64) -> Result<f64> + Send + Sync + std::panic::RefUnwindSafe + 'static,
    {
        KernelFunction {
            shape: Function(Arc::new(shape)),
            support: None,
            integral: None,
            cdf: None,
            atol: 1e-11,
            rtol: 1e-9,
            max_evals: 16_384,
        }
    }
}
impl From<KernelFunction> for Kernel {
    fn from(value: KernelFunction) -> Self {
        Self::Function(Arc::new(value))
    }
}
impl KernelFunction {
    /// Set the finite interval outside which the shape vanishes.
    #[must_use]
    pub fn support(mut self, support: (f64, f64)) -> Self {
        self.support = Some(support);
        self
    }
    /// Supply the known positive integral of the shape.
    #[must_use]
    pub fn integral(mut self, area: f64) -> Self {
        self.integral = Some(area);
        self
    }
    /// Supply a normalized CDF, checked against the density at evaluated coordinates.
    #[must_use]
    pub fn cdf<F>(mut self, cdf: F) -> Self
    where
        F: Fn(f64) -> Result<f64> + Send + Sync + std::panic::RefUnwindSafe + 'static,
    {
        self.cdf = Some(Function(Arc::new(cdf)));
        self
    }
    /// Set absolute and relative tolerances for each numerical integral.
    /// Use shape units for normalization and probability for interval masses.
    #[must_use]
    pub fn tolerance(mut self, atol: f64, rtol: f64) -> Self {
        self.atol = atol;
        self.rtol = rtol;
        self
    }
    /// Set the maximum shape evaluations per numerical integral.
    #[must_use]
    pub fn max_evals(mut self, count: usize) -> Self {
        self.max_evals = count;
        self
    }
    /// Declared compact support, or `None` for the real line.
    #[must_use]
    pub const fn get_support(&self) -> Option<(f64, f64)> {
        self.support
    }
    /// Integral supplied by the author.
    #[must_use]
    pub const fn get_integral(&self) -> Option<f64> {
        self.integral
    }
    /// Whether a cumulative function is declared.
    #[must_use]
    pub const fn has_cdf(&self) -> bool {
        self.cdf.is_some()
    }
    /// Declared absolute and relative tolerances.
    #[must_use]
    pub const fn get_tolerance(&self) -> (f64, f64) {
        (self.atol, self.rtol)
    }
    /// Evaluation limit per numerical integral.
    #[must_use]
    pub const fn get_max_evals(&self) -> usize {
        self.max_evals
    }

    /// Check numerical parameters without invoking either callback.
    pub fn validate(&self) -> Result<()> {
        if self
            .support
            .is_some_and(|(a, b)| !a.is_finite() || !b.is_finite() || a >= b)
        {
            return Err(Error::Data(
                "kernel support must be finite and increasing".into(),
            ));
        }
        if self.integral.is_some_and(|v| !v.is_finite() || v <= 0.) {
            return Err(Error::Data(
                "kernel integral must be finite and positive".into(),
            ));
        }
        if !self.atol.is_finite()
            || !self.rtol.is_finite()
            || self.atol < 0.
            || self.rtol < 0.
            || self.atol.max(self.rtol) == 0.
            || self.max_evals == 0
        {
            return Err(Error::Data("kernel integration needs nonnegative finite tolerances, at least one positive, and positive max_evals".into()));
        }
        Ok(())
    }

    fn bounds(&self) -> (f64, f64) {
        self.support.unwrap_or((f64::NEG_INFINITY, f64::INFINITY))
    }
    fn integrate(&self, lo: f64, hi: f64, scale: f64) -> Result<f64> {
        quadrature::integrate(
            |x| Ok(self.shape.call(x, "shape")? / scale),
            lo,
            hi,
            self.atol,
            self.rtol,
            self.max_evals,
            self.support.is_none(),
        )
    }

    pub(crate) fn prepare(&self) -> Result<Law> {
        self.validate()?;
        let (lo, hi) = self.bounds();
        let area = match self.integral {
            Some(area) => area,
            None => self.integrate(lo, hi, 1.)?,
        };
        if !area.is_finite() || area <= 0. {
            return Err(Error::Data(
                format!("kernel integral on [{lo}, {hi}] must be finite and positive").into(),
            ));
        }
        let law = Law {
            shape: self.clone(),
            area,
        };
        if self.cdf.is_some() {
            if self.integral.is_some() {
                let actual = self.integrate(lo, hi, area)?;
                if (actual - 1.).abs() > self.atol + self.rtol * actual {
                    return Err(Error::Data(format!("kernel CDF and declared integral disagree with the shape on [{lo}, {hi}]").into()));
                }
            }
            if lo.is_finite() {
                law.check_cdf(lo, 0.)?;
                law.check_cdf(hi, 1.)?;
            }
            let middle = if lo.is_finite() { lo.midpoint(hi) } else { 0. };
            let mass = self.integrate(lo, middle, area)?;
            law.check_cdf(middle, mass)?;
        }
        Ok(law)
    }
}

#[derive(Debug)]
pub(crate) struct Law {
    shape: KernelFunction,
    area: f64,
}

impl Law {
    pub(crate) fn has_cdf(&self) -> bool {
        self.shape.has_cdf()
    }

    fn check_cdf(&self, x: f64, expected: f64) -> Result<f64> {
        if !x.is_finite() {
            return Ok(expected);
        }
        let Some(function) = self.shape.cdf.as_ref() else {
            return Ok(expected);
        };
        let value = function.call(x, "CDF")?;
        let error = self.shape.atol + self.shape.rtol * expected.abs() + 32. * f64::EPSILON;
        if !expected.is_finite() || value > 1. || (value - expected).abs() > error {
            return Err(Error::Data(format!("kernel CDF at {x} disagrees with the normalized shape: expected {expected}, got {value}").into()));
        }
        Ok(value)
    }
    pub(crate) fn checked_cdf(&self, x: f64) -> Result<Option<f64>> {
        if self.shape.cdf.is_none() {
            return Ok(None);
        }
        let (a, b) = self.shape.bounds();
        if x <= a {
            return Ok(Some(0.));
        }
        if x >= b {
            return Ok(Some(1.));
        }
        self.check_cdf(x, self.shape.integrate(a, x, self.area)?)
            .map(Some)
    }

    pub(crate) fn value(&self, x: f64) -> Result<f64> {
        let (a, b) = self.shape.bounds();
        if x < a || x > b || !x.is_finite() {
            return Ok(0.);
        }
        let value = self.shape.shape.call(x, "shape")? / self.area;
        if value.is_finite() {
            Ok(value)
        } else {
            Err(Error::Data(
                format!("normalized kernel is not representable at {x}").into(),
            ))
        }
    }
    pub(crate) fn mass(&self, lo: f64, hi: f64, width: f64) -> Result<f64> {
        let (a, b) = self.shape.bounds();
        let (left, right) = (lo.max(a), hi.min(b));
        if width <= 0. || left > right {
            return Ok(0.);
        }
        // Subtracting two distant standardized endpoints can distort
        // even a nonzero span. Integrate a local offset using the width
        // computed from the original coordinates, unless support clips it.
        let integral = if width.is_finite()
            && lo.is_finite()
            && hi.is_finite()
            && lo >= a
            && hi <= b
            && width <= lo.abs().min(hi.abs())
        {
            quadrature::integrate(
                |offset| self.value((lo + offset).min(hi)),
                0.,
                width,
                self.shape.atol,
                self.shape.rtol,
                self.shape.max_evals,
                false,
            )?
        } else {
            self.shape.integrate(left, right, self.area)?
        };
        if !integral.is_finite() || integral > 1. + self.shape.atol + self.shape.rtol {
            return Err(Error::Data(format!("kernel probability on [{left}, {right}] exceeds one; check the declared integral").into()));
        }
        // Integrate the requested interval directly. Even an accurate
        // user CDF can round both limits of a short interval to one.
        Ok(integral.min(1.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn improper_integrals_resolve_central_mass_and_long_tails() -> Result<()> {
        let f = Kernel::function(|x| Ok(1. / (1. + x * x)));
        let law = f.prepare()?;
        assert!((law.value(0.)? - std::f64::consts::FRAC_1_PI).abs() < 1e-12);
        let c = law.mass(f64::NEG_INFINITY, 1., f64::INFINITY)?;
        assert!((c - 0.75).abs() < 1e-12);
        let tail = law.mass(1e9, f64::INFINITY, f64::INFINITY)?;
        assert!((tail * 1e9 - std::f64::consts::FRAC_1_PI).abs() < 1e-10);
        let whole = law.mass(-1e12, 1e12, 2e12)?;
        assert!((whole - 1.).abs() < 1e-11);
        Ok(())
    }

    #[test]
    fn integral_applies_interval_width_before_overflowing_the_height_sum() -> Result<()> {
        let shape = Kernel::function(|_| Ok(1e308)).support((-0.25, 0.25));
        let law = shape.prepare()?;
        assert!((law.value(0.)? - 2.).abs() < 1e-14);
        assert!((law.mass(-0.25, 0., 0.25)? - 0.5).abs() < 1e-14);
        Ok(())
    }

    #[test]
    fn integration_budget_bounds_calls_and_rejects_invalid_shapes() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let budget = Kernel::function(move |u| {
            count.fetch_add(1, Ordering::Relaxed);
            Ok((-u.abs()).exp())
        })
        .max_evals(19);
        let Err(e) = budget.prepare() else {
            panic!("must reject incomplete estimate")
        };
        assert!(e.to_string().contains("max_evals"));
        assert_eq!(calls.load(Ordering::Relaxed), 19);
        for bad in [0., -1., f64::NAN, f64::INFINITY] {
            assert!(Kernel::function(move |_| Ok(bad))
                .support((-1., 1.))
                .prepare()
                .is_err());
        }
    }

    #[test]
    fn compact_cdf_is_checked_against_normalized_shape_at_actual_nodes() -> Result<()> {
        let f = Kernel::function(|x| {
            assert!((-1. ..=1.).contains(&x));
            Ok(3. * (1. - x.abs()))
        })
        .support((-1., 1.))
        .cdf(|x| Ok((x + 1.) * 0.5));
        let law = f.prepare()?;
        assert!((law.value(0.5)? - 0.5).abs() < 1e-14);
        assert!(law.value(2.)?.abs() < f64::EPSILON);
        assert!(law.checked_cdf(0.5).is_err());
        assert!(f.integral(2.).prepare().is_err());
        Ok(())
    }
}
