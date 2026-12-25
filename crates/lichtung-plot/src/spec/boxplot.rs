//! Boxplot quartile, whisker, notch, mean, and outlier declarations.

use crate::{Error, Result};

/// Sample quartile estimation algorithm for sampled boxplots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QuartileMethod {
    /// Type-7 linear interpolation, rank `(n - 1) * p` (default).
    #[default]
    Linear,
    /// Zero-based linear interpolation, rank `n * p - 0.5` clamped to `[0, n - 1]`.
    PlotlyLinear,
    /// Inclusive half-sample method (includes median in both halves for odd `n`; `n * p - 0.5` for even `n`).
    Inclusive,
    /// Exclusive half-sample method (excludes median from both halves for odd `n`; `n * p - 0.5` for even `n`).
    Exclusive,
}

impl QuartileMethod {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::PlotlyLinear => "plotly_linear",
            Self::Inclusive => "inclusive",
            Self::Exclusive => "exclusive",
        }
    }

    /// Parse a canonical quartile method name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "linear" => Some(Self::Linear),
            "plotly_linear" => Some(Self::PlotlyLinear),
            "inclusive" => Some(Self::Inclusive),
            "exclusive" => Some(Self::Exclusive),
            _ => None,
        }
    }
}

/// Whisker extent policy for sampled boxplots.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoxWhiskers {
    /// Most extreme observations within `[Q1 - factor * IQR, Q3 + factor * IQR]` (default: `1.5`).
    Iqr(f64),
    /// Theoretical fence endpoints `[Q1 - factor * IQR, Q3 + factor * IQR]` directly.
    TheoreticalFences(f64),
    /// Lower and upper sample percentiles on `[0, 100]`.
    Percentiles(f64, f64),
}

impl Default for BoxWhiskers {
    fn default() -> Self {
        Self::Iqr(1.5)
    }
}

impl BoxWhiskers {
    /// Tukey observed-whisker policy with a nonnegative finite IQR multiplier.
    pub fn iqr(factor: f64) -> Result<Self> {
        if !factor.is_finite() || factor < 0.0 {
            return Err(Error::Data(
                format!("boxplot whiskers: IQR factor must be finite and >= 0, got {factor}")
                    .into(),
            ));
        }
        Ok(Self::Iqr(factor))
    }

    /// Theoretical fence whiskers at `Q1 - 1.5 * IQR` and `Q3 + 1.5 * IQR`.
    #[must_use]
    pub const fn theoretical_fences() -> Self {
        Self::TheoreticalFences(1.5)
    }

    /// Theoretical fence whiskers with a custom nonnegative finite IQR multiplier.
    pub fn theoretical_fences_scale(factor: f64) -> Result<Self> {
        if !factor.is_finite() || factor < 0.0 {
            return Err(Error::Data(
                format!(
                    "boxplot whiskers: theoretical fence factor must be finite and >= 0, got {factor}"
                )
                .into(),
            ));
        }
        Ok(Self::TheoreticalFences(factor))
    }

    /// Percentile whiskers on `[0, 100]` with `lower <= upper`.
    pub fn percentiles(lower: f64, upper: f64) -> Result<Self> {
        if !(lower.is_finite()
            && upper.is_finite()
            && 0.0 <= lower
            && lower <= upper
            && upper <= 100.0)
        {
            return Err(Error::Data(
                format!(
                    "boxplot whiskers: percentiles must satisfy 0 <= lower <= upper <= 100, got ({lower}, {upper})"
                )
                .into(),
            ));
        }
        Ok(Self::Percentiles(lower, upper))
    }

    /// Canonical mode name.
    #[must_use]
    pub const fn kind_name(self) -> &'static str {
        match self {
            Self::Iqr(_) => "iqr",
            Self::TheoreticalFences(_) => "theoretical_fences",
            Self::Percentiles(_, _) => "percentiles",
        }
    }

    /// Validate parameters.
    pub fn validate(self) -> Result<()> {
        match self {
            Self::Iqr(f) => Self::iqr(f).map(|_| ()),
            Self::TheoreticalFences(f) => Self::theoretical_fences_scale(f).map(|_| ()),
            Self::Percentiles(lo, hi) => Self::percentiles(lo, hi).map(|_| ()),
        }
    }
}

/// Median confidence-interval notch policy for boxplots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BoxNotch {
    /// Do not draw notches.
    #[default]
    None,
    /// Asymptotic notch `median ± 1.57 * IQR / sqrt(n)` (sampled only).
    Asymptotic,
    /// Deterministic seeded percentile bootstrap 95% CI of the median (sampled only).
    Bootstrap {
        /// Positive number of bootstrap resamples.
        resamples: usize,
        /// Explicit seed combined with each group's original keys.
        seed: u64,
    },
    /// Draw caller-supplied notch bounds attached via `BoxSummary::notches`.
    Supplied,
}

impl BoxNotch {
    /// Asymptotic notch `median ± 1.57 * IQR / sqrt(n)`.
    #[must_use]
    pub const fn asymptotic() -> Self {
        Self::Asymptotic
    }

    /// Deterministic seeded percentile bootstrap 95% CI of the median.
    pub fn bootstrap(resamples: usize, seed: u64) -> Result<Self> {
        if resamples == 0 {
            return Err(Error::Data(
                "boxplot notch: bootstrap resamples must be positive".into(),
            ));
        }
        Ok(Self::Bootstrap { resamples, seed })
    }

    /// Require caller-supplied notch bounds from `BoxSummary::notches`.
    #[must_use]
    pub const fn supplied() -> Self {
        Self::Supplied
    }

    /// Canonical mode name.
    #[must_use]
    pub const fn kind_name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Asymptotic => "asymptotic",
            Self::Bootstrap { .. } => "bootstrap",
            Self::Supplied => "supplied",
        }
    }

    /// Validate parameters.
    pub fn validate(self) -> Result<()> {
        match self {
            Self::Bootstrap { resamples, seed } => Self::bootstrap(resamples, seed).map(|_| ()),
            Self::None | Self::Asymptotic | Self::Supplied => Ok(()),
        }
    }
}

/// Visual representation of the independent group mean mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BoxMeanStyle {
    /// Draw a point marker at the group mean (default when `show_means` is enabled).
    #[default]
    Point,
    /// Draw a horizontal line segment across the box at the group mean.
    Line,
}

impl BoxMeanStyle {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::Line => "line",
        }
    }

    /// Parse a canonical mean style name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "point" => Some(Self::Point),
            "line" => Some(Self::Line),
            _ => None,
        }
    }
}

/// Outlier display and severity classification mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BoxFliers {
    /// Display all identified outliers with a uniform marker (default).
    #[default]
    All,
    /// Distinguish ordinary outliers outside the inner fence from far outliers reaching `Q1 - 3*IQR` / `Q3 + 3*IQR`.
    Classified,
    /// Hide outlier markers while retaining scientific outlier results.
    None,
}

impl BoxFliers {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Classified => "classified",
            Self::None => "none",
        }
    }

    /// Parse a canonical fliers mode name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "all" => Some(Self::All),
            "classified" => Some(Self::Classified),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// Complete boxplot-specific configuration stored on `PlotDescriptionPayload`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct BoxplotSpec {
    pub(crate) quartile_method: Option<QuartileMethod>,
    pub(crate) whiskers: Option<BoxWhiskers>,
    pub(crate) auto_range: Option<bool>,
    /// `None` means unset: sampled defaults to no notch; supplied draws notches if attached.
    pub(crate) notch: Option<BoxNotch>,
    pub(crate) show_means: bool,
    pub(crate) mean_style: BoxMeanStyle,
    pub(crate) fliers: BoxFliers,
}

impl BoxplotSpec {
    /// Effective sample quartile method.
    #[must_use]
    pub(crate) fn effective_quartile_method(&self) -> QuartileMethod {
        self.quartile_method.unwrap_or_default()
    }

    /// Effective sample whisker policy.
    #[must_use]
    pub(crate) fn effective_whiskers(&self) -> BoxWhiskers {
        self.whiskers.unwrap_or_default()
    }

    /// Effective zero-IQR auto-range setting.
    #[must_use]
    pub(crate) fn effective_auto_range(&self) -> bool {
        self.auto_range.unwrap_or(false)
    }

    /// Whether any sample-only estimation option was explicitly authored.
    #[must_use]
    pub(crate) fn has_sample_estimation_options(&self) -> bool {
        self.quartile_method.is_some()
            || self.whiskers.is_some()
            || self.auto_range.is_some_and(|enabled| enabled)
    }

    /// Whether outlier markers are drawn (independent of `raw_overlay`).
    #[must_use]
    pub(crate) const fn show_fliers(&self) -> bool {
        !matches!(self.fliers, BoxFliers::None)
    }
}
