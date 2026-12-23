//! Reusable sample reductions selected by built-in summary statistics.

#![allow(
    clippy::cast_precision_loss,
    reason = "an in-memory sample cannot approach the first usize not exactly representable as f64"
)]

use crate::data::source::{reserve_source, sort_numeric_source};
use crate::stats::distribution::sorted_quantile;
use crate::Error;

/// Built-in sample summary statistic computed in observation space.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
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
}

impl Summary {
    pub(crate) fn validate(self) -> Result<(), Error> {
        if let Self::Quantile(q) = self {
            if !q.is_finite() || !(0.0..=1.0).contains(&q) {
                return Err(Error::Data(
                    format!("summary quantile must be finite and in [0, 1], got {q}").into(),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn reduce(self, values: &[f64]) -> Result<f64, Error> {
        self.validate()?;
        match self {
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
    pub(crate) fn reduce_in_place(self, values: &mut [f64]) -> Result<f64, Error> {
        self.validate()?;
        match self {
            Self::Mean => stable_mean(values),
            Self::Sum => stable_sum(values),
            Self::Median | Self::Quantile(_) => {
                check_order_values(values)?;
                sort_numeric_source(values)?;
                self.reduce_sorted(values)
            }
        }
    }

    fn reduce_sorted(self, sorted: &[f64]) -> Result<f64, Error> {
        let value = match self {
            Self::Mean => return stable_mean(sorted),
            Self::Sum => return stable_sum(sorted),
            Self::Median => sorted_quantile(sorted, 0.5),
            Self::Quantile(q) => sorted_quantile(sorted, q),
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

fn stat_error(reason: &str) -> Error {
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
