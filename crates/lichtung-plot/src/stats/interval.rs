//! Uncertainty policies for statistics computed from repeated observations.
use super::{
    cell::validate_sample_statistic, Bootstrap, ErrorBar, ErrorBarKind, IntervalFunction,
    SampleView, Summary,
};
use crate::{data::source::collect_source, Error, Result};

/// Interpretation of a requested sequence of probability masses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IntervalMethod {
    /// Equal tails, using type 7 for unweighted samples and the empirical inverse CDF for weighted samples.
    Quantile,
    /// Shortest single closed empirical interval. Equal widths favor the lower endpoint.
    Hdi,
}

/// Probability masses in declaration order. A level identifies one real interval per cell.
#[derive(Clone, Debug)]
pub struct IntervalLevels {
    levels: std::sync::Arc<[f64]>,
    method: IntervalMethod,
}

impl IntervalLevels {
    /// Probability masses in the order supplied by the caller.
    pub fn levels(&self) -> &[f64] {
        &self.levels
    }
    /// Estimator used for all levels in this declaration.
    pub const fn method(&self) -> IntervalMethod {
        self.method
    }
}

/// Intervals for a summary statistic. All bounds are absolute coordinates.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub enum DisplayInterval {
    /// Compute only the center.
    #[default]
    None,
    /// Sample standard deviation times a positive scale.
    SD(f64),
    /// Standard error of a mean times a positive scale.
    SE(f64),
    /// Lower and upper percentiles on a scale from zero to one hundred.
    Percentile(f64, f64),
    /// Two-sided percentile interval, resampling the selected estimator.
    Bootstrap {
        /// Probability strictly between zero and one.
        level: f64,
        /// Positive number of resamples.
        resamples: usize,
        /// Seed combined with the cell's original keys.
        seed: u64,
    },
    /// A process-local function over the original sample and its observed estimate.
    Function(IntervalFunction),
    /// A separate long table of intervals, even for a single requested mass.
    Levels(IntervalLevels),
}

impl DisplayInterval {
    /// Compute absolute bounds, or return `None` to omit a cell's interval.
    pub fn function<F>(function: F) -> Self
    where
        F: Fn(&SampleView<'_>) -> Result<Option<(f64, f64)>>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    {
        Self::Function(IntervalFunction(std::sync::Arc::new(function)))
    }

    /// Request distinct probability masses in `(0, 1]`. Each has its own row in the interval domain.
    pub fn levels(levels: impl IntoIterator<Item = f64>, method: IntervalMethod) -> Result<Self> {
        let mut seen = std::collections::HashSet::new();
        let levels = collect_source(levels.into_iter().map(|level| {
            if !(0.0 < level && level <= 1.0) {
                return Err(Error::Data(
                    format!("interval level {level} must lie in (0, 1]").into(),
                ));
            }
            seen.try_reserve(1)
                .map_err(|e| Error::Render(format!("interval levels: {e}").into()))?;
            if !seen.insert(level.to_bits()) {
                return Err(Error::Data(
                    format!("duplicate interval level {level}").into(),
                ));
            }
            Ok(level)
        }))?;
        if levels.is_empty() {
            return Err(Error::Data(
                "at least one interval level is required".into(),
            ));
        }
        Ok(Self::Levels(IntervalLevels {
            levels: levels.into(),
            method,
        }))
    }

    /// Check policy parameters independently of the input data.
    pub fn validate(&self) -> Result<()> {
        self.policy(&Summary::Mean).map(|_| ())
    }

    /// Single-interval estimators and resampling use the same cell program as sample bars.
    /// Quantile pairs and multiple levels read the ordered sample after reduction.
    pub(super) fn policy(&self, statistic: &Summary) -> Result<ErrorBar> {
        let policy: ErrorBar = match self {
            Self::None | Self::Levels(_) => ErrorBar::hidden(),
            Self::SD(scale) => ErrorBar::standard_deviation().scale(*scale)?.into(),
            Self::SE(scale) => ErrorBar::standard_error().scale(*scale)?.into(),
            Self::Percentile(lo, hi) => {
                if !(0. <= *lo && lo <= hi && *hi <= 100.) {
                    return Err(Error::Data(
                        "percentile endpoints must satisfy 0 <= lower <= upper <= 100".into(),
                    ));
                }
                ErrorBar::hidden()
            }
            Self::Bootstrap {
                level,
                resamples,
                seed,
            } => ErrorBar::confidence_interval()
                .level(*level)?
                .bootstrap(Bootstrap::new().resamples(*resamples)?.seed(*seed))
                .into(),
            Self::Function(function) => ErrorBar(ErrorBarKind::Function(function.clone())),
        };
        validate_sample_statistic(statistic, policy.kind())?;
        Ok(policy)
    }
}
