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
