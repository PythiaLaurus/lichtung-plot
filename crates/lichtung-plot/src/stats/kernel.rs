//! Built-in one-dimensional density kernels and bandwidth policies.

/// Kernel of the actual density computation.
///
/// Each built-in shape is a normalized probability density on its support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
}

impl Kernel {
    /// Canonical scientific name of the kernel.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gaussian => "gaussian",
            Self::Epanechnikov => "epanechnikov",
            Self::Triangular => "triangular",
            Self::Uniform => "uniform",
        }
    }
}

/// Built-in bandwidth selection for a one-dimensional density estimate.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub enum Bandwidth {
    /// Scott factor `sd * n_eff^(-1/5)` with the sample standard deviation.
    #[default]
    Scott,
    /// Silverman factor `sd * (3 * n_eff / 4)^(-1/5)`.
    Silverman,
    /// Explicit bandwidth in the original measurement unit.
    Absolute(f64),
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
