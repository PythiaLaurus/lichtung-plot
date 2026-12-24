//! Reusable sample reductions selected by built-in summary statistics and
//! process-internal custom observation-cell callbacks.

#![allow(
    clippy::cast_precision_loss,
    reason = "an in-memory sample cannot approach the first usize not exactly representable as f64"
)]

use std::sync::Arc;

use crate::data::source::{reserve_source, sort_numeric_source};
use crate::data::RawKey;
use crate::stats::distribution::sorted_quantile;
use crate::Error;

/// Aligned metadata for an observed sample or a draw with replacement.
/// An ID can occur repeatedly in a resample, so this is not a SourceRows map.
#[derive(Debug)]
pub(crate) struct SampleRows {
    pub(crate) weights: Option<super::FitWeights>,
    pub(crate) slots: Vec<usize>,
    pub(crate) ids: Option<Vec<usize>>,
    pub(crate) units: Option<Vec<RawKey>>,
}

impl SampleRows {
    pub(crate) fn select(&self, indices: &[usize]) -> Result<Self, Error> {
        use crate::data::source::collect_source;
        Ok(Self {
            weights: self
                .weights
                .as_ref()
                .map(|w| w.select(indices))
                .transpose()?,
            slots: collect_source(indices.iter().map(|&i| Ok(self.slots[i])))?,
            ids: self
                .ids
                .as_ref()
                .map(|v| collect_source(indices.iter().map(|&i| Ok(v[i]))))
                .transpose()?,
            units: self
                .units
                .as_ref()
                .map(|v| collect_source(indices.iter().map(|&i| Ok(v[i].clone()))))
                .transpose()?,
        })
    }
}

/// One observed cell in input order, or one aligned bootstrap draw.
/// All slices use the same observation order, including repeated draws.
#[derive(Debug, Clone, Copy)]
pub struct SampleView<'a> {
    pub(crate) values: &'a [f64],
    pub(crate) rows: &'a SampleRows,
    pub(crate) estimate: Option<f64>,
    pub(crate) position: Option<&'a RawKey>,
    pub(crate) category: Option<&'a RawKey>,
    pub(crate) dimensions: &'a [(crate::data::GroupDimension, RawKey)],
    pub(crate) series: Option<&'a RawKey>,
    pub(crate) unit: Option<&'a crate::units::Unit>,
}

impl<'a> SampleView<'a> {
    /// Finite observations before display conversion.
    pub const fn values(&self) -> &'a [f64] {
        self.values
    }
    /// Original input slots for the observations, including repeats in a resample.
    pub fn slots(&self) -> &'a [usize] {
        &self.rows.slots
    }
    /// Explicit observation IDs, if bound.
    pub fn row_ids(&self) -> Option<&'a [usize]> {
        self.rows.ids.as_deref()
    }
    /// Unmodified aligned case weights or exact frequencies for this sample.
    pub const fn weights(&self) -> Option<&'a super::FitWeights> {
        self.rows.weights.as_ref()
    }
    /// Interpretation of the bound sample weights.
    pub fn weight_kind(&self) -> Option<super::WeightKind> {
        self.weights().map(super::FitWeights::sample_kind)
    }
    /// Independent sampling-unit keys for clustered bootstrap sampling.
    pub fn sampling_units(&self) -> Option<&'a [RawKey]> {
        self.rows.units.as_deref()
    }
    /// Physical unit of the observations, when declared.
    pub const fn get_unit(&self) -> Option<&'a crate::units::Unit> {
        self.unit
    }
    /// The center of this cell, available only while computing its interval.
    pub const fn estimate(&self) -> Option<f64> {
        self.estimate
    }
    /// The original x of an observed summary cell, before display conversion.
    pub const fn position(&self) -> Option<&'a RawKey> {
        self.position
    }
    /// The original category key for a categorical cell.
    pub const fn category(&self) -> Option<&'a RawKey> {
        self.category
    }
    /// Original key for a density grouping or facet role, or the series of a category cell.
    pub fn dimension(&self, role: crate::data::GroupDimension) -> Option<&'a RawKey> {
        if role == crate::data::GroupDimension::Series {
            return self.series;
        }
        self.dimensions
            .iter()
            .find_map(|(r, key)| (*r == role).then_some(key))
    }
    /// The original series key when grouped by series.
    pub const fn series(&self) -> Option<&'a RawKey> {
        self.series
    }
}

pub(super) type SampleFn<T> =
    dyn Fn(&SampleView<'_>) -> Result<T, Error> + Send + Sync + std::panic::RefUnwindSafe;

/// A user-supplied estimator over an observation cell.
#[derive(Clone)]
pub struct SummaryFunction(Arc<SampleFn<f64>>);

// A cloned declaration carries the same callback. This identity lets
// language bindings retain exactly the estimators used by an occurrence.
macro_rules! callback_identity {
    ($name:ident) => {
        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                Arc::ptr_eq(&self.0, &other.0)
            }
        }
        impl Eq for $name {}
        impl std::hash::Hash for $name {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(Arc::as_ptr(&self.0).cast::<()>(), state);
            }
        }
    };
}
callback_identity!(SummaryFunction);
callback_identity!(IntervalFunction);

impl std::fmt::Debug for SummaryFunction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SummaryFunction")
            .finish_non_exhaustive()
    }
}

/// A user-supplied interval over an observation cell and its computed center.
#[derive(Clone)]
pub struct IntervalFunction(pub(crate) Arc<SampleFn<Option<(f64, f64)>>>);

impl std::fmt::Debug for IntervalFunction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IntervalFunction")
            .finish_non_exhaustive()
    }
}

pub(super) fn call<T>(function: &SampleFn<T>, view: &SampleView<'_>) -> Result<T, Error> {
    crate::operation::checkpoint()?;
    let value = crate::operation::external(|| function(view))?;
    crate::operation::checkpoint()?;
    Ok(value)
}

impl IntervalFunction {
    pub(crate) fn apply(&self, view: &SampleView<'_>) -> Result<Option<(f64, f64)>, Error> {
        match call(self.0.as_ref(), view)? {
            Some((lo, hi)) if !lo.is_finite() || !hi.is_finite() || lo > hi => Err(stat_error(
                "interval function requires finite, ordered absolute endpoints",
            )),
            interval => Ok(interval),
        }
    }
}

/// Sample summary statistic computed in observation space.
#[derive(Debug, Clone, Default)]
pub enum Summary {
    /// Arithmetic mean of the observations.
    #[default]
    Mean,
    /// Type-7 sample median.
    Median,
    /// Type-7 sample quantile at probability `q` in `[0, 1]`.
    Quantile(f64),
    /// Sum of the observations.
    Sum,
    /// A process-internal custom reduction over the observation cell.
    Function(SummaryFunction),
}

impl PartialEq for Summary {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Mean, Self::Mean) | (Self::Median, Self::Median) | (Self::Sum, Self::Sum) => {
                true
            }
            (Self::Quantile(left), Self::Quantile(right)) => left == right,
            (Self::Function(left), Self::Function(right)) => left == right,
            _ => false,
        }
    }
}

impl Summary {
    /// Construct a process-internal custom summary from an observation-cell
    /// callback returning one finite estimate. The callback is recomputed from
    /// scratch for every cell and every bootstrap resample.
    #[must_use]
    pub fn function<F>(function: F) -> Self
    where
        F: Fn(&SampleView<'_>) -> Result<f64, Error>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    {
        Self::Function(SummaryFunction(Arc::new(function)))
    }

    pub(crate) fn validate(&self) -> Result<(), Error> {
        if let Self::Quantile(q) = self {
            if !q.is_finite() || !(0.0..=1.0).contains(q) {
                return Err(Error::Data(
                    format!("summary quantile must be finite and in [0, 1], got {q}").into(),
                ));
            }
        }
        Ok(())
    }

    /// Evaluate the selected statistic for one observation cell.
    pub(crate) fn apply(&self, view: &SampleView<'_>) -> Result<f64, Error> {
        let value = match self {
            Self::Function(function) => call(function.0.as_ref(), view)?,
            built_in => {
                built_in.validate()?;
                match view.weights() {
                    Some(weights) => weights.center(view.values(), built_in)?,
                    None => built_in.reduce(view.values())?,
                }
            }
        };
        if value.is_finite() {
            Ok(value)
        } else {
            Err(stat_error(
                "summary statistic is not numerically representable",
            ))
        }
    }

    pub(crate) fn reduce(&self, values: &[f64]) -> Result<f64, Error> {
        self.validate()?;
        match self {
            Self::Function(_) => Err(stat_error(
                "a function summary requires an observation cell",
            )),
            Self::Mean => stable_mean(values),
            Self::Sum => stable_sum(values),
            Self::Median | Self::Quantile(_) => {
                check_order_values(values)?;
                let mut sorted = Vec::new();
                reserve_source(&mut sorted, values.len())?;
                sorted.extend_from_slice(values);
                sort_numeric_source(&mut sorted)?;
                self.reduce_sorted(&sorted)
            }
        }
    }

    /// Reduce an owned scratch sample, sorting it in place only when the
    /// selected statistic requires order statistics.
    pub(crate) fn reduce_in_place(&self, values: &mut [f64]) -> Result<f64, Error> {
        self.validate()?;
        match self {
            Self::Function(_) => Err(stat_error(
                "a function summary requires an observation cell",
            )),
            Self::Mean => stable_mean(values),
            Self::Sum => stable_sum(values),
            Self::Median | Self::Quantile(_) => {
                check_order_values(values)?;
                sort_numeric_source(values)?;
                self.reduce_sorted(values)
            }
        }
    }

    fn reduce_sorted(&self, sorted: &[f64]) -> Result<f64, Error> {
        let value = match self {
            Self::Mean => return stable_mean(sorted),
            Self::Sum => return stable_sum(sorted),
            Self::Median => sorted_quantile(sorted, 0.5),
            Self::Quantile(q) => sorted_quantile(sorted, *q),
            Self::Function(_) => unreachable!("function summaries never reduce a sorted sample"),
        };
        if value.is_finite() {
            Ok(value)
        } else {
            Err(stat_error(
                "summary statistic is not numerically representable",
            ))
        }
    }
}

fn check_order_values(values: &[f64]) -> Result<(), Error> {
    if values.is_empty() {
        return Err(stat_error(
            "cannot compute an order statistic from no observations",
        ));
    }
    if values.iter().any(|value| !value.is_finite()) {
        return Err(stat_error("contains non-finite observations"));
    }
    Ok(())
}

pub(crate) fn stat_error(reason: &str) -> Error {
    Error::Data(reason.to_owned().into())
}

pub(crate) fn stable_mean(values: &[f64]) -> Result<f64, Error> {
    if values.is_empty() {
        return Err(stat_error("cannot compute a mean from no observations"));
    }

    let scale = values.iter().map(|value| value.abs()).fold(0.0, f64::max);
    if !scale.is_finite() {
        return Err(stat_error("contains non-finite observations"));
    }
    if scale == 0.0 {
        return Ok(0.0);
    }
    let mut sum = 0.0;
    let mut correction = 0.0;

    for value in values {
        let normalized = value / scale;
        let next = sum + normalized;
        correction += if sum.abs() >= normalized.abs() {
            (sum - next) + normalized
        } else {
            (normalized - next) + sum
        };
        sum = next;
    }
    let mean = ((sum + correction) / values.len() as f64) * scale;
    if mean.is_finite() {
        Ok(mean)
    } else {
        Err(stat_error("mean is not numerically representable"))
    }
}

pub(crate) fn stable_sum(values: &[f64]) -> Result<f64, Error> {
    if values.is_empty() {
        return Err(stat_error("cannot compute a sum from no observations"));
    }

    if values.iter().any(|value| !value.is_finite()) {
        return Err(stat_error("contains non-finite observations"));
    }
    if let Some(sum) = compensated_sum(values.iter().copied()) {
        return Ok(sum);
    }

    let scale = values.iter().map(|value| value.abs()).fold(0.0, f64::max);
    if scale == 0.0 {
        return Ok(0.0);
    }
    let sum = compensated_sum(values.iter().map(|value| value / scale))
        .ok_or_else(|| stat_error("sum is not numerically representable"))?
        * scale;
    if sum.is_finite() {
        Ok(sum)
    } else {
        Err(stat_error("sum is not numerically representable"))
    }
}

fn compensated_sum(mut values: impl ExactSizeIterator<Item = f64>) -> Option<f64> {
    let mut sum: f64 = 0.0;
    let mut correction: f64 = 0.0;
    for _ in 0..values.len() {
        let value = values.next().expect("exact sample length");
        let next = sum + value;
        if !next.is_finite() {
            return None;
        }
        correction += if sum.abs() >= value.abs() {
            (sum - next) + value
        } else {
            (value - next) + sum
        };
        if !correction.is_finite() {
            return None;
        }
        sum = next;
    }
    let result = sum + correction;
    result.is_finite().then_some(result)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::float_cmp,
        reason = "built-in summaries use exact dyadic reference values"
    )]

    use super::*;

    #[test]
    fn built_in_summaries_preserve_stable_mean_sum_and_type_seven_quantiles() -> Result<(), Error> {
        let values = [1., 2., 3., 4.];
        assert_eq!(Summary::Mean.reduce(&values)?, 2.5);
        assert_eq!(Summary::Sum.reduce(&values)?, 10.);
        assert_eq!(Summary::Median.reduce(&values)?, 2.5);
        assert_eq!(Summary::Quantile(0.25).reduce(&values)?, 1.75);
        assert_eq!(Summary::Quantile(0.0).reduce(&values)?, 1.);
        assert_eq!(Summary::Quantile(1.0).reduce(&values)?, 4.);

        let mut scratch = values;
        assert_eq!(Summary::Median.reduce_in_place(&mut scratch)?, 2.5);
        assert_eq!(scratch, [1., 2., 3., 4.]);
        assert_eq!(Summary::Quantile(0.25).reduce_in_place(&mut scratch)?, 1.75);

        for summary in [
            Summary::Quantile(f64::NAN),
            Summary::Quantile(-0.1),
            Summary::Quantile(1.1),
            Summary::Quantile(f64::INFINITY),
        ] {
            assert!(summary.validate().is_err());
            assert!(summary.reduce(&values).is_err());
        }
        Ok(())
    }

    #[test]
    fn stable_mean_handles_large_offsets_without_losing_small_observations() -> Result<(), Error> {
        let values = [1e16, 1., -1e16];
        let mean = stable_mean(&values)?;
        assert!((mean - 1. / 3.).abs() < 1e-9);
        assert!(stable_sum(&[]).is_err());
        Ok(())
    }
}
