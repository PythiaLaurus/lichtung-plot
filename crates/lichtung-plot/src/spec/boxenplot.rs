//! Boxenplot (letter-value plot) depth, width, and flier declarations.

use crate::{Error, Result};

/// Maximum depth supported by binary64 paired tail probabilities `2^-(k+1)`
/// and `1 - 2^-(k+1)` while keeping all mirrored probabilities strictly distinct.
pub(crate) const MAX_BOXEN_DEPTH: usize = 52;

/// Default outlier proportion for [`KDepth::Proportion`].
pub const DEFAULT_OUTLIER_PROPORTION: f64 = 0.007;

/// Default significance level alpha for [`KDepth::Trustworthy`].
pub const DEFAULT_TRUST_ALPHA: f64 = 0.05;

/// Sample letter-value nesting depth rule for sampled boxenplots.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum KDepth {
    /// Tukey stopping rule: `k = max(1, trunc(log2(n)) - 3)` (default).
    #[default]
    Tukey,
    /// Full letter-value depth: `k = max(1, trunc(log2(n)) + 1)`, replacing the outermost layer with 0/100 percentiles.
    Full,
    /// Explicit positive layer count `k`.
    Count(usize),
    /// Tail-proportion rule: `k = max(1, trunc(log2(n)) - trunc(log2(n * p)) + 1)`.
    Proportion(f64),
    /// Normal-reference trustworthy rule: `k = max(1, trunc(log2(n / (2 * z^2))) + 1)` with `z = Phi^-1(1 - alpha / 2)`.
    Trustworthy(f64),
}

impl KDepth {
    /// Default Tukey depth rule.
    #[must_use]
    pub const fn tukey() -> Self {
        Self::Tukey
    }

    /// Full depth rule with 0/100 outermost layer.
    #[must_use]
    pub const fn full() -> Self {
        Self::Full
    }

    /// Explicit positive layer count `k` (`1..=52`).
    pub fn count(k: usize) -> Result<Self> {
        if k == 0 || k > MAX_BOXEN_DEPTH {
            return Err(Error::Data(
                format!("boxenplot k_depth: count must be in 1..={MAX_BOXEN_DEPTH}, got {k}")
                    .into(),
            ));
        }
        Ok(Self::Count(k))
    }

    /// Tail-proportion rule with `0 < outlier_prop < 1`.
    pub fn proportion(outlier_prop: f64) -> Result<Self> {
        if !(outlier_prop.is_finite() && 0.0 < outlier_prop && outlier_prop < 1.0) {
            return Err(Error::Data(
                format!(
                    "boxenplot k_depth: proportion must be finite and in (0, 1), got {outlier_prop}"
                )
                .into(),
            ));
        }
        Ok(Self::Proportion(outlier_prop))
    }

    /// Tail-proportion rule with the default proportion (`0.007`).
    #[must_use]
    pub const fn proportion_default() -> Self {
        Self::Proportion(DEFAULT_OUTLIER_PROPORTION)
    }

    /// Trustworthy rule with `0 < alpha < 1`.
    pub fn trustworthy(alpha: f64) -> Result<Self> {
        if !(alpha.is_finite() && 0.0 < alpha && alpha < 1.0) {
            return Err(Error::Data(
                format!("boxenplot k_depth: trust alpha must be finite and in (0, 1), got {alpha}")
                    .into(),
            ));
        }
        Ok(Self::Trustworthy(alpha))
    }

    /// Trustworthy rule with the default alpha (`0.05`).
    #[must_use]
    pub const fn trustworthy_default() -> Self {
        Self::Trustworthy(DEFAULT_TRUST_ALPHA)
    }

    /// Canonical mode name.
    #[must_use]
    pub const fn kind_name(self) -> &'static str {
        match self {
            Self::Tukey => "tukey",
            Self::Full => "full",
            Self::Count(_) => "count",
            Self::Proportion(_) => "proportion",
            Self::Trustworthy(_) => "trustworthy",
        }
    }

    /// Validate parameters.
    pub fn validate(self) -> Result<()> {
        match self {
            Self::Tukey | Self::Full => Ok(()),
            Self::Count(k) => Self::count(k).map(|_| ()),
            Self::Proportion(p) => Self::proportion(p).map(|_| ()),
            Self::Trustworthy(a) => Self::trustworthy(a).map(|_| ()),
        }
    }
}

/// Nested box width scaling rule for boxenplots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BoxenWidthMethod {
    /// Halving width per outer nesting level: `2^-j` (default).
    #[default]
    Exponential,
    /// Linearly decreasing width from innermost (`1.0`) to outermost (`1 / m`).
    Linear,
    /// Width proportional to adjacent band probability mass divided by actual band height, uniformly normalized.
    Area,
}

impl BoxenWidthMethod {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exponential => "exponential",
            Self::Linear => "linear",
            Self::Area => "area",
        }
    }

    /// Parse a canonical width method name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "exponential" => Some(Self::Exponential),
            "linear" => Some(Self::Linear),
            "area" => Some(Self::Area),
            _ => None,
        }
    }
}

/// Complete boxenplot-specific configuration stored on `PlotDescriptionPayload`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoxenplotSpec {
    pub(crate) k_depth: Option<KDepth>,
    pub(crate) width_method: BoxenWidthMethod,
    pub(crate) show_fliers: bool,
}

impl Default for BoxenplotSpec {
    fn default() -> Self {
        Self {
            k_depth: None,
            width_method: BoxenWidthMethod::Exponential,
            show_fliers: true,
        }
    }
}

impl BoxenplotSpec {
    pub(crate) fn effective_k_depth(&self) -> KDepth {
        self.k_depth.unwrap_or_default()
    }

    /// Whether the caller explicitly configured a sample-only depth rule.
    pub(crate) const fn has_sample_estimation_options(&self) -> bool {
        self.k_depth.is_some()
    }
}
