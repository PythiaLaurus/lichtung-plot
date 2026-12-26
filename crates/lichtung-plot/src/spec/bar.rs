//! Typed ordinary-bar inputs and generated error-bar specifications.

use super::estimate::Bounds;
use crate::data::{AxisValues, NdArray};
use crate::stats::{IntervalFunction, SampleView, Summary};
use crate::{CategoryValues, Error, NumericValues};

const DEFAULT_LEVEL: f64 = 0.95;
const DEFAULT_RESAMPLES: usize = 1_000;
const MAX_RESAMPLES: usize = 1_000_000;

/// Closed owned input for an ordinary vertical or horizontal bar plot.
#[derive(Debug, Clone)]
pub struct BarInput {
    pub(crate) source: BarSource,
    pub(crate) matrix: Option<BarMatrix>,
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
        error: Option<BarErrorSpec>,
    },
    Intervals {
        values: NumericValues,
        bounds: Bounds,
    },
    Heights {
        values: AxisValues,
        error: Option<BarErrorSpec>,
    },
    Spans {
        start: AxisValues,
        end: AxisValues,
        error: Option<BarErrorSpec>,
    },
    Counts {
        weights: Option<crate::stats::FitWeights>,
    },
}

/// Supplied error endpoints or signed relative offsets for a bar entity.
#[derive(Debug, Clone)]
pub(crate) enum BarErrorSpec {
    /// Absolute bounds on the value axis.
    Bounds(Bounds),
    /// Relative negative and positive sizes from the actual entity endpoint.
    Offsets {
        minus: NumericValues,
        plus: NumericValues,
    },
}

/// Actual ordered axes and original matrix retained for readback and recipes.
#[derive(Debug, Clone)]
pub(crate) struct BarMatrix {
    pub(crate) categories: AxisValues,
    pub(crate) series: AxisValues,
    pub(crate) values: NdArray<f64, 2>,
    pub(crate) heights: bool,
    /// Original arrays in the same order as the two working columns in `source`.
    pub(crate) errors: Option<Box<[NdArray<f64, 2>; 2]>>,
    pub(crate) expanded_series: CategoryValues,
}

impl BarMatrix {
    pub(crate) fn captured(values: &NumericValues) -> crate::Result<NdArray<f64, 2>> {
        let source = values.get_source();
        let &[rows, columns] = source.selected_shape() else {
            return Err(Error::Data(
                "bar matrix expects [categories, series]".into(),
            ));
        };
        if values.variable_units().is_some() {
            return Err(Error::Data(
                "bar matrix requires one source unit per matrix".into(),
            ));
        }
        NdArray::nullable([rows, columns], values.iter().collect())?
            .with_array_source(source.clone())
    }

    pub(crate) fn check_shape(&self, role: &str, values: &NdArray<f64, 2>) -> crate::Result<()> {
        let expected = [self.categories.len(), self.series.len()];
        if values.shape() != expected {
            return Err(Error::Data(
                format!(
                    "bar matrix {role} expects [categories, series] = {expected:?}, got shape {:?}",
                    values.shape()
                )
                .into(),
            ));
        }
        Ok(())
    }
}

impl BarInput {
    pub(crate) fn set_matrix_errors(
        &mut self,
        columns: [NumericValues; 2],
        offsets: bool,
    ) -> crate::Result<()> {
        let matrix = self.matrix.as_mut().ok_or_else(|| {
            Error::Data("matrix errors require heights_matrix or estimates_matrix".into())
        })?;
        matrix.check_shape("values", &matrix.values)?;
        let names = if offsets {
            ["error_minus", "error_plus"]
        } else {
            ["lower", "upper"]
        };
        let arrays = [
            BarMatrix::captured(&columns[0])?,
            BarMatrix::captured(&columns[1])?,
        ];
        for (name, array) in names.into_iter().zip(&arrays) {
            matrix.check_shape(name, array)?;
        }
        let [first, second] = columns;
        let first = first.with_value_name(names[0]);
        let second = second.with_value_name(names[1]);
        let (BarSource::Heights { error, .. } | BarSource::Estimates { error, .. }) =
            &mut self.source
        else {
            unreachable!("matrix bar source")
        };
        *error = Some(if offsets {
            BarErrorSpec::Offsets {
                minus: first,
                plus: second,
            }
        } else {
            BarErrorSpec::Bounds(Bounds::new(first, second))
        });
        matrix.errors = Some(Box::new(arrays));
        Ok(())
    }

    /// Count observations per category (and optional series/facet cell),
    /// optionally summing additive non-negative weights.
    #[must_use]
    pub fn counts() -> BarCounts {
        BarCounts { weights: None }
    }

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
                error: None,
            },
            matrix: None,
        }
    }

    /// Use one precomputed estimate and error bars per cell.
    /// The finite endpoints must bracket the estimate, inclusively.
    #[must_use]
    pub fn estimates_with_error_bars(values: NumericValues, bounds: Bounds) -> Self {
        Self {
            source: BarSource::Estimates {
                values,
                error: Some(BarErrorSpec::Bounds(bounds)),
            },
            matrix: None,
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
            matrix: None,
        }
    }

    /// Use one signed relative height per supplied entity record.
    ///
    /// Each record draws from the resolved baseline to `baseline + height`.
    /// A time value axis requires exact duration heights and an explicit time
    /// baseline; an instant is never converted to Unix epoch.
    #[must_use]
    pub fn heights(values: impl Into<AxisValues>) -> Self {
        Self {
            source: BarSource::Heights {
                values: values.into(),
                error: None,
            },
            matrix: None,
        }
    }

    /// Use signed relative heights with supplied absolute error bounds.
    #[must_use]
    pub fn heights_with_error_bars(values: impl Into<AxisValues>, bounds: Bounds) -> Self {
        Self {
            source: BarSource::Heights {
                values: values.into(),
                error: Some(BarErrorSpec::Bounds(bounds)),
            },
            matrix: None,
        }
    }

    /// Use signed relative heights with minus/plus errors measured from the
    /// actual entity endpoint `baseline + height`.
    #[must_use]
    pub fn heights_with_offsets(
        values: impl Into<AxisValues>,
        minus: NumericValues,
        plus: NumericValues,
    ) -> Self {
        Self {
            source: BarSource::Heights {
                values: values.into(),
                error: Some(BarErrorSpec::Offsets { minus, plus }),
            },
            matrix: None,
        }
    }

    /// Use directly supplied directed start/end entities.
    #[must_use]
    pub fn spans(start: impl Into<AxisValues>, end: impl Into<AxisValues>) -> Self {
        Self {
            source: BarSource::Spans {
                start: start.into(),
                end: end.into(),
                error: None,
            },
            matrix: None,
        }
    }

    /// Use directed start/end entities with supplied absolute error bounds.
    #[must_use]
    pub fn spans_with_error_bars(
        start: impl Into<AxisValues>,
        end: impl Into<AxisValues>,
        bounds: Bounds,
    ) -> Self {
        Self {
            source: BarSource::Spans {
                start: start.into(),
                end: end.into(),
                error: Some(BarErrorSpec::Bounds(bounds)),
            },
            matrix: None,
        }
    }

    /// Use directed start/end entities with minus/plus errors measured from
    /// their actual end.
    #[must_use]
    pub fn spans_with_offsets(
        start: impl Into<AxisValues>,
        end: impl Into<AxisValues>,
        minus: NumericValues,
        plus: NumericValues,
    ) -> Self {
        Self {
            source: BarSource::Spans {
                start: start.into(),
                end: end.into(),
                error: Some(BarErrorSpec::Offsets { minus, plus }),
            },
            matrix: None,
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
        if self.custom_summary() {
            return None;
        }
        match &self.source {
            BarSource::Spans { start, .. } => match start {
                AxisValues::Numeric(values) => Some(values),
                _ => None,
            },
            BarSource::Counts { .. } => self.count_weights(),
            _ => self.numeric_values(),
        }
    }

    pub(crate) fn temporal_axis_values(&self) -> Option<&AxisValues> {
        match &self.source {
            BarSource::Spans { start, end, .. } => start
                .temporal_kind()
                .map(|_| start)
                .or_else(|| end.temporal_kind().map(|_| end)),
            BarSource::Heights { values, .. } => values.temporal_kind().map(|_| values),
            _ => None,
        }
    }

    pub(crate) const fn numeric_values(&self) -> Option<&NumericValues> {
        match &self.source {
            BarSource::Samples { values, .. }
            | BarSource::Estimates { values, .. }
            | BarSource::Intervals { values, .. }
            | BarSource::Heights {
                values: AxisValues::Numeric(values),
                ..
            } => Some(values),
            BarSource::Heights { .. } | BarSource::Spans { .. } | BarSource::Counts { .. } => None,
        }
    }

    pub(crate) const fn heights_values(&self) -> Option<&AxisValues> {
        match &self.source {
            BarSource::Heights { values, .. } => Some(values),
            _ => None,
        }
    }

    pub(crate) fn spans_values(&self) -> Option<(&AxisValues, &AxisValues)> {
        match &self.source {
            BarSource::Spans { start, end, .. } => Some((start, end)),
            _ => None,
        }
    }

    pub(crate) const fn error_spec(&self) -> Option<&BarErrorSpec> {
        match &self.source {
            BarSource::Estimates { error, .. }
            | BarSource::Heights { error, .. }
            | BarSource::Spans { error, .. } => error.as_ref(),
            _ => None,
        }
    }

    pub(crate) const fn bounds(&self) -> Option<&Bounds> {
        if let BarSource::Intervals { bounds, .. } = &self.source {
            return Some(bounds);
        }
        match self.error_spec() {
            Some(BarErrorSpec::Bounds(bounds)) => Some(bounds),
            _ => None,
        }
    }

    pub(crate) const fn matrix(&self) -> Option<&BarMatrix> {
        self.matrix.as_ref()
    }

    pub(crate) fn value_name(&self) -> &str {
        match &self.source {
            BarSource::Heights { values, .. } => values.raw_name(),
            BarSource::Spans { end, .. } => end.raw_name(),
            BarSource::Counts { .. } => self
                .count_weights()
                .map_or("count", NumericValues::raw_name),
            _ => self
                .numeric_values()
                .map_or("value", crate::NumericValues::raw_name),
        }
    }

    pub(crate) const fn error_bar(&self) -> Option<&ErrorBar> {
        match &self.source {
            BarSource::Samples { error_bar, .. } => Some(error_bar),
            _ => None,
        }
    }

    pub(crate) const fn statistic(&self) -> Option<&Summary> {
        match &self.source {
            BarSource::Samples { statistic, .. } => Some(statistic),
            _ => None,
        }
    }

    pub(crate) fn weights(&self) -> Option<&crate::stats::FitWeights> {
        match &self.source {
            BarSource::Samples { weights, .. } => weights.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn declared_weights(&self) -> Option<&crate::stats::FitWeights> {
        match &self.source {
            BarSource::Counts { weights } => weights.as_ref(),
            _ => self.weights(),
        }
    }

    pub(crate) fn count_weights(&self) -> Option<&NumericValues> {
        match &self.source {
            BarSource::Counts { weights } => weights.as_ref()?.get_numeric(),
            _ => None,
        }
    }

    pub(crate) fn set_weights(
        &mut self,
        binding: Option<(crate::stats::FitWeights, crate::stats::WeightKind)>,
        rows: Option<&crate::data::SourceRows>,
    ) -> crate::Result<()> {
        match &mut self.source {
            BarSource::Samples {
                weights, values, ..
            } => {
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
            BarSource::Counts { weights } => {
                *weights = if let Some((column, kind)) = binding {
                    if kind != crate::stats::WeightKind::Case {
                        return Err(Error::Data(
                            "bar counts accept additive numeric weights, not frequency or precision weights".into(),
                        ));
                    }
                    let crate::stats::FitWeights::Numeric(values) = column else {
                        return Err(Error::Data(
                            "bar counts accept additive numeric weights, not integer frequency weights".into(),
                        ));
                    };
                    Some(values.into())
                } else {
                    None
                };
                Ok(())
            }
            _ => Err(Error::Data(
                "weights require raw bar samples or bar counts".into(),
            )),
        }
    }

    pub(crate) const fn is_samples(&self) -> bool {
        matches!(&self.source, BarSource::Samples { .. })
    }

    pub(crate) const fn is_counts(&self) -> bool {
        matches!(&self.source, BarSource::Counts { .. })
    }

    pub(crate) const fn is_heights(&self) -> bool {
        matches!(&self.source, BarSource::Heights { .. })
    }

    pub(crate) const fn is_spans(&self) -> bool {
        matches!(&self.source, BarSource::Spans { .. })
    }

    pub(crate) const fn is_direct_records(&self) -> bool {
        matches!(
            &self.source,
            BarSource::Heights { .. } | BarSource::Spans { .. }
        )
    }
}

/// Explicit cell counts or additive weight sums for ordinary bar plots.
#[derive(Debug, Clone)]
pub struct BarCounts {
    weights: Option<NumericValues>,
}

impl BarCounts {
    /// Sum additive non-negative weights in each cell instead of counting rows.
    #[must_use]
    pub fn weights(mut self, values: NumericValues) -> Self {
        self.weights = Some(values);
        self
    }
}

impl From<BarCounts> for BarInput {
    fn from(counts: BarCounts) -> Self {
        Self {
            source: BarSource::Counts {
                weights: counts.weights.map(Into::into),
            },
            matrix: None,
        }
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
            matrix: None,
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
