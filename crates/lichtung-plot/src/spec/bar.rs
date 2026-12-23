//! Typed ordinary-bar inputs and generated error-bar specifications.

use super::estimate::Bounds;
use crate::stats::{IntervalFunction, SampleView, Summary};
use crate::{CategoryValues, Error, NumericValues};

const DEFAULT_LEVEL: f64 = 0.95;
const DEFAULT_RESAMPLES: usize = 1_000;
const MAX_RESAMPLES: usize = 1_000_000;

/// Closed owned input for an ordinary vertical or horizontal bar plot.
#[derive(Debug, Clone)]
pub struct BarInput {
    pub(crate) source: BarSource,
}

#[derive(Debug, Clone)]
pub(crate) enum BarSource {
    Samples {
        weights: Option<std::sync::Arc<crate::stats::FitWeights>>,
        values: NumericValues,
        error_bar: ErrorBar,
        statistic: Summary,
    },
    Estimates {
        values: NumericValues,
        bounds: Option<Bounds>,
    },
    Intervals {
        values: NumericValues,
        bounds: Bounds,
    },
}

impl BarInput {
    /// Use raw observations, rendering each cell's selected summary statistic.
    ///
    /// The default statistic is the arithmetic mean. The default error bar is a
    /// deterministic two-sided 95% percentile bootstrap confidence interval with
    /// 1,000 resamples and seed zero.
    #[must_use]
    pub fn samples(values: NumericValues) -> BarSamples {
        BarSamples {
            values,
            error_bar: ErrorBar::confidence_interval().into(),
            statistic: Summary::Mean,
        }
    }

    /// Use one precomputed estimate per category, group, and facet cell.
    #[must_use]
    pub fn estimates(values: NumericValues) -> Self {
        Self {
            source: BarSource::Estimates {
                values,
                bounds: None,
            },
        }
    }

    /// Use one precomputed estimate and error bars per cell.
    /// The finite endpoints must bracket the estimate, inclusively.
    #[must_use]
    pub fn estimates_with_error_bars(values: NumericValues, bounds: Bounds) -> Self {
        Self {
            source: BarSource::Estimates {
                values,
                bounds: Some(bounds),
            },
        }
    }

    /// Supply an estimate and an independently located interval per cell.
    ///
    /// All three positions must be finite, with `lower <= upper`. For example,
    /// the central 50% of observations can exclude their arithmetic mean.
    /// Endpoints inherit the estimate's unit unless they declare their own.
    /// No interval, confidence level or sample count is inferred.
    #[must_use]
    pub fn estimates_with_intervals(
        values: NumericValues,
        lower: NumericValues,
        upper: NumericValues,
    ) -> Self {
        Self {
            source: BarSource::Intervals {
                values,
                bounds: Bounds::new(lower, upper),
            },
        }
    }

    pub(crate) const fn has_independent_intervals(&self) -> bool {
        matches!(self.source, BarSource::Intervals { .. })
    }

    pub(crate) const fn custom_summary(&self) -> bool {
        matches!(self.statistic(), Some(Summary::Function(_)))
    }

    /// A callback can change the physical quantity (e.g. length to variance).
    pub(crate) fn position_column(&self) -> Option<&NumericValues> {
        (!self.custom_summary()).then(|| self.values())
    }

    pub(crate) const fn values(&self) -> &NumericValues {
        match &self.source {
            BarSource::Samples { values, .. }
            | BarSource::Estimates { values, .. }
            | BarSource::Intervals { values, .. } => values,
        }
    }

    pub(crate) const fn bounds(&self) -> Option<&Bounds> {
        match &self.source {
            BarSource::Samples { .. } | BarSource::Estimates { bounds: None, .. } => None,
            BarSource::Estimates {
                bounds: Some(bounds),
                ..
            }
            | BarSource::Intervals { bounds, .. } => Some(bounds),
        }
    }

    pub(crate) const fn error_bar(&self) -> Option<&ErrorBar> {
        match &self.source {
            BarSource::Samples { error_bar, .. } => Some(error_bar),
            BarSource::Estimates { .. } | BarSource::Intervals { .. } => None,
        }
    }

    pub(crate) const fn statistic(&self) -> Option<&Summary> {
        match &self.source {
            BarSource::Samples { statistic, .. } => Some(statistic),
            BarSource::Estimates { .. } | BarSource::Intervals { .. } => None,
        }
    }

    pub(crate) fn weights(&self) -> Option<&crate::stats::FitWeights> {
        match &self.source {
            BarSource::Samples { weights, .. } => weights.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn set_weights(
        &mut self,
        binding: Option<(crate::stats::FitWeights, crate::stats::WeightKind)>,
        rows: Option<&crate::data::SourceRows>,
    ) -> crate::Result<()> {
        let BarSource::Samples {
            weights, values, ..
        } = &mut self.source
        else {
            return Err(Error::Data("weights require raw bar samples".into()));
        };
        *weights = if let Some((column, kind)) = binding {
            if kind == crate::stats::WeightKind::Precision {
                return Err(Error::Data("bar samples accept case or frequency weights; precision requires a fitted model".into()));
            }
            column.validate(kind, values.len(), rows)?;
            Some(crate::data::source::source_arc(column)?)
        } else {
            None
        };
        Ok(())
    }

    pub(crate) const fn is_samples(&self) -> bool {
        matches!(&self.source, BarSource::Samples { .. })
    }
}

/// Raw bar samples with sample-only generated error-bar configuration.
#[derive(Debug, Clone)]
pub struct BarSamples {
    values: NumericValues,
    error_bar: ErrorBar,
    statistic: Summary,
}

impl BarSamples {
    /// Replace the generated error-bar specification while retaining raw samples.
    #[must_use]
    pub fn error_bar(mut self, error_bar: impl Into<ErrorBar>) -> Self {
        self.error_bar = error_bar.into();
        self
    }

    /// Select the summary statistic computed from each sample cell.
    #[must_use]
    pub fn statistic(mut self, statistic: Summary) -> Self {
        self.statistic = statistic;
        self
    }
}

impl From<BarSamples> for BarInput {
    fn from(samples: BarSamples) -> Self {
        Self {
            source: BarSource::Samples {
                weights: None,
                values: samples.values,
                error_bar: samples.error_bar,
                statistic: samples.statistic,
            },
        }
    }
}

/// Closed generated error-bar taxonomy for raw bar samples.
#[derive(Debug, Clone)]
pub struct ErrorBar(pub(crate) ErrorBarKind);

/// The selected sample error policy, available without running the statistic.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ErrorBarKind {
    /// No interval is requested.
    Hidden,
    /// Observed sample spread around the selected estimate.
    StandardDeviation(StandardDeviation),
    /// Central percentiles of the original observations.
    PercentileInterval(PercentileInterval),
    /// Standard error of the mean.
    StandardError(StandardError),
    /// Confidence interval for the selected estimate.
    ConfidenceInterval(ConfidenceInterval),
    /// Absolute endpoints supplied by an observation-cell callback.
    Function(IntervalFunction),
}

impl ErrorBar {
    /// Draw no generated error bar.
    #[must_use]
    pub const fn hidden() -> Self {
        Self(ErrorBarKind::Hidden)
    }

    /// Generate intervals with a process-internal callback over each cell.
    ///
    /// The callback receives the cell's observations and its already-computed
    /// center estimate, and returns finite ordered absolute endpoints or `None`
    /// to draw no interval for that cell. It is recomputed for every cell.
    #[must_use]
    pub fn function<F>(function: F) -> Self
    where
        F: Fn(&SampleView<'_>) -> Result<Option<(f64, f64)>, Error>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    {
        Self(ErrorBarKind::Function(IntervalFunction(
            std::sync::Arc::new(function),
        )))
    }

    /// Configure sample standard-deviation error bars with scale one.
    #[must_use]
    pub const fn standard_deviation() -> StandardDeviation {
        StandardDeviation { scale: 1.0 }
    }

    /// Configure a central percentile interval of the original observations.
    #[must_use]
    pub const fn percentile_interval() -> PercentileInterval {
        PercentileInterval {
            level: DEFAULT_LEVEL,
        }
    }

    /// Configure sample standard-error bars with scale one.
    #[must_use]
    pub const fn standard_error() -> StandardError {
        StandardError { scale: 1.0 }
    }

    /// Configure a two-sided confidence interval with the default bootstrap.
    #[must_use]
    pub const fn confidence_interval() -> ConfidenceInterval {
        ConfidenceInterval {
            level: DEFAULT_LEVEL,
            algorithm: ConfidenceIntervalAlgorithm::Bootstrap(Bootstrap::new()),
        }
    }

    /// Inspect the selected policy without evaluating any callbacks.
    #[must_use]
    pub const fn kind(&self) -> &ErrorBarKind {
        &self.0
    }
}

impl Default for ErrorBar {
    fn default() -> Self {
        Self::confidence_interval().into()
    }
}

/// Standard-deviation error-bar configuration.
#[derive(Debug, Clone, Copy)]
pub struct StandardDeviation {
    pub(crate) scale: f64,
}

impl StandardDeviation {
    /// Read the configured standard-deviation multiplier.
    #[must_use]
    pub const fn get_scale(&self) -> f64 {
        self.scale
    }

    /// Set the positive finite standard-deviation multiplier.
    pub fn scale(mut self, scale: f64) -> Result<Self, Error> {
        validate_positive_finite(scale, "standard-deviation scale")?;
        self.scale = scale;
        Ok(self)
    }
}

impl From<StandardDeviation> for ErrorBar {
    fn from(spec: StandardDeviation) -> Self {
        Self(ErrorBarKind::StandardDeviation(spec))
    }
}

/// Central percentile interval configuration for original observations.
#[derive(Debug, Clone, Copy)]
pub struct PercentileInterval {
    pub(crate) level: f64,
}

impl PercentileInterval {
    /// Read the configured central coverage fraction.
    #[must_use]
    pub const fn get_level(&self) -> f64 {
        self.level
    }

    /// Set coverage as a fraction strictly between zero and one.
    pub fn level(mut self, level: f64) -> Result<Self, Error> {
        validate_level(level)?;
        self.level = level;
        Ok(self)
    }
}

impl From<PercentileInterval> for ErrorBar {
    fn from(spec: PercentileInterval) -> Self {
        Self(ErrorBarKind::PercentileInterval(spec))
    }
}

/// Standard-error error-bar configuration.
#[derive(Debug, Clone, Copy)]
pub struct StandardError {
    pub(crate) scale: f64,
}

impl StandardError {
    /// Read the configured standard-error multiplier.
    #[must_use]
    pub const fn get_scale(&self) -> f64 {
        self.scale
    }

    /// Set the positive finite standard-error multiplier.
    pub fn scale(mut self, scale: f64) -> Result<Self, Error> {
        validate_positive_finite(scale, "standard-error scale")?;
        self.scale = scale;
        Ok(self)
    }
}

impl From<StandardError> for ErrorBar {
    fn from(spec: StandardError) -> Self {
        Self(ErrorBarKind::StandardError(spec))
    }
}

/// Two-sided confidence-interval configuration.
///
/// Algorithm selection is available only through [`Self::bootstrap`] and
/// [`Self::student_t`].
///
/// ```compile_fail
/// use lichtung_plot::ConfidenceIntervalAlgorithm;
/// ```
#[derive(Debug, Clone)]
pub struct ConfidenceInterval {
    pub(crate) level: f64,
    pub(crate) algorithm: ConfidenceIntervalAlgorithm,
}

impl ConfidenceInterval {
    /// Read the configured two-sided coverage fraction.
    #[must_use]
    pub const fn get_level(&self) -> f64 {
        self.level
    }

    /// Borrow the current bootstrap, or return `None` for a Student-t interval.
    #[must_use]
    pub const fn get_bootstrap(&self) -> Option<&Bootstrap> {
        match &self.algorithm {
            ConfidenceIntervalAlgorithm::Bootstrap(bootstrap) => Some(bootstrap),
            ConfidenceIntervalAlgorithm::StudentT => None,
        }
    }

    /// Set coverage as a fraction strictly between zero and one.
    pub fn level(mut self, level: f64) -> Result<Self, Error> {
        validate_level(level)?;
        self.level = level;
        Ok(self)
    }

    /// Select a percentile bootstrap with the supplied resampling specification.
    #[must_use]
    pub fn bootstrap(mut self, bootstrap: Bootstrap) -> Self {
        self.algorithm = ConfidenceIntervalAlgorithm::Bootstrap(bootstrap);
        self
    }

    /// Select an exact two-sided Student-t interval for the sample mean.
    #[must_use]
    pub fn student_t(mut self) -> Self {
        self.algorithm = ConfidenceIntervalAlgorithm::StudentT;
        self
    }
}

impl Default for ConfidenceInterval {
    fn default() -> Self {
        ErrorBar::confidence_interval()
    }
}

impl From<ConfidenceInterval> for ErrorBar {
    fn from(spec: ConfidenceInterval) -> Self {
        Self(ErrorBarKind::ConfidenceInterval(spec))
    }
}

/// Closed algorithm selection owned by a confidence interval.
#[derive(Debug, Clone)]
pub(crate) enum ConfidenceIntervalAlgorithm {
    /// Percentile bootstrap of resampled means.
    Bootstrap(Bootstrap),
    /// Exact Student-t interval around the sample mean.
    StudentT,
}

/// Percentile-bootstrap resampling specification.
#[derive(Debug, Clone)]
pub struct Bootstrap {
    pub(crate) resamples: usize,
    pub(crate) seed: u64,
    pub(crate) units: Option<CategoryValues>,
}

impl Bootstrap {
    /// Construct the default 1,000-resample, seed-zero bootstrap.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            resamples: DEFAULT_RESAMPLES,
            seed: 0,
            units: None,
        }
    }

    /// Read the configured number of resamples.
    #[must_use]
    pub const fn get_resamples(&self) -> usize {
        self.resamples
    }

    /// Read the configured deterministic root seed.
    #[must_use]
    pub const fn get_seed(&self) -> u64 {
        self.seed
    }

    /// Set the positive resample count, up to one million.
    pub fn resamples(mut self, resamples: usize) -> Result<Self, Error> {
        if !(1..=MAX_RESAMPLES).contains(&resamples) {
            return Err(Error::Data(
                format!(
                    "bootstrap resamples must be between 1 and {MAX_RESAMPLES}, got {resamples}"
                )
                .into(),
            ));
        }
        self.resamples = resamples;
        Ok(self)
    }

    /// Set the deterministic root seed.
    #[must_use]
    pub const fn seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Borrow the aligned sampling-unit column, when explicitly bound.
    #[must_use]
    pub const fn get_units(&self) -> Option<&CategoryValues> {
        self.units.as_ref()
    }

    /// Set aligned sampling-unit identities for multilevel bootstrap resampling.
    #[must_use]
    pub fn units(mut self, units: CategoryValues) -> Self {
        self.units = Some(units);
        self
    }
}

impl Default for Bootstrap {
    fn default() -> Self {
        Self::new()
    }
}

fn validate_level(level: f64) -> Result<(), Error> {
    if !level.is_finite() || level <= 0.0 || level >= 1.0 {
        return Err(Error::Data(
            format!("error-bar level must be finite and strictly between 0 and 1, got {level}")
                .into(),
        ));
    }
    Ok(())
}

fn validate_positive_finite(value: f64, role: &str) -> Result<(), Error> {
    if !value.is_finite() || value <= 0.0 {
        return Err(Error::Data(
            format!("{role} must be finite and greater than zero, got {value}").into(),
        ));
    }
    Ok(())
}
