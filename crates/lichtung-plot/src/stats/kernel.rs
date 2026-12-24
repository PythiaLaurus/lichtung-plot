//! One-dimensional density kernels and bandwidth policies.

mod function;
pub use function::KernelFunction;
pub(crate) use function::Law;

/// Kernel of the actual density computation.
///
/// Each built-in shape is a normalized probability density on its support.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Kernel {
    /// Standard Gaussian kernel on the whole real line.
    Gaussian,
    /// Epanechnikov kernel `3/4 (1 - u^2)` on `[-1, 1]`.
    Epanechnikov,
    /// Triangular kernel `1 - |u|` on `[-1, 1]`.
    Triangular,
    /// Uniform kernel `1/2` on `[-1, 1]`.
    Uniform,
    /// A process-local, nonnegative shape normalized by its integral.
    Function(std::sync::Arc<KernelFunction>),
}

impl Kernel {
    /// Canonical scientific name of the kernel.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Gaussian => "gaussian",
            Self::Epanechnikov => "epanechnikov",
            Self::Triangular => "triangular",
            Self::Uniform => "uniform",
            Self::Function(_) => "function",
        }
    }
}

/// Bandwidth selection for a one-dimensional density estimate.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub enum Bandwidth {
    /// Scott factor `sd * n_eff^(-1/5)` with the sample standard deviation.
    #[default]
    Scott,
    /// Silverman factor `sd * (3 * n_eff / 4)^(-1/5)`.
    Silverman,
    /// Explicit bandwidth in the original measurement unit.
    Absolute(f64),
    /// Absolute width in input units, selected from the observations.
    Function(BandwidthFunction),
    /// Dimensionless multiplier of the sample standard deviation.
    FactorFunction(BandwidthFunction),
}

/// A group-local selection of either a width in input units or an SD factor.
#[derive(Clone)]
pub struct BandwidthFunction(std::sync::Arc<super::summary::SampleFn<f64>>);

impl std::fmt::Debug for BandwidthFunction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BandwidthFunction").finish_non_exhaustive()
    }
}

impl PartialEq for BandwidthFunction {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for BandwidthFunction {}
impl std::hash::Hash for BandwidthFunction {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(std::sync::Arc::as_ptr(&self.0), state);
    }
}

impl BandwidthFunction {
    pub(crate) fn apply(&self, sample: &super::SampleView<'_>) -> crate::Result<f64> {
        let width = super::summary::call(self.0.as_ref(), sample)?;
        if width.is_finite() && width > 0. {
            Ok(width)
        } else {
            Err(crate::Error::Data(
                format!("bandwidth function must return a positive finite value, got {width}")
                    .into(),
            ))
        }
    }
}

impl Bandwidth {
    /// Compute a positive absolute width in the input unit for each observed group.
    #[must_use]
    pub fn function<F>(callback: F) -> Self
    where
        F: Fn(&super::SampleView<'_>) -> crate::Result<f64>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    {
        Self::Function(BandwidthFunction(std::sync::Arc::new(callback)))
    }
    /// Compute a positive factor multiplying the group's sample standard deviation.
    #[must_use]
    pub fn factor_function<F>(callback: F) -> Self
    where
        F: Fn(&super::SampleView<'_>) -> crate::Result<f64>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    {
        Self::FactorFunction(BandwidthFunction(std::sync::Arc::new(callback)))
    }
    pub(crate) fn custom(&self) -> bool {
        matches!(self, Self::Function(_) | Self::FactorFunction(_))
    }
}

/// A fit has evaluated any author function before computing the scale.
#[derive(Debug, Clone, Copy)]
pub(crate) enum WidthRule {
    Scott,
    Silverman,
    Absolute(f64),
    Factor(f64),
}

/// Interpretation of the finite evaluation interval for a sample density.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DensityBoundary {
    /// Restrict evaluations, keeping every observation in the estimator.
    #[default]
    Truncate,
    /// Reflect observations about each explicit physical boundary and normalize inside it.
    Reflect,
}

/// Probability mass used to normalize the evaluated density and its integral.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SupportNorm {
    /// Retain the entire distribution, including mass outside a truncated interval.
    #[default]
    WholeDensity,
    /// Condition the distribution on the finite evaluation interval.
    WithinSupport,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct DensityDomain {
    pub(crate) support: Option<(f64, f64)>,
    pub(crate) boundary: DensityBoundary,
    pub(crate) norm: SupportNorm,
    pub(crate) cumulative: bool,
}
