//! One ascending sample for all requested quantiles and shortest closed intervals.
use super::{distribution::sorted_quantile, FitWeights};
use crate::{
    data::source::{collect_source, reserve_source, sort_numeric_source, sort_source_by},
    numeric::binary::{units, SegmentParameter},
    operation, Error, Result,
};
use num_bigint::{BigInt, BigUint};

/// The weighted form only stores positions of positive mass. Its cumulative
/// mass is in the same exact integer units as the bound weights.
pub(crate) struct OrderedSample {
    values: Vec<f64>,
    cumulative: Option<Vec<BigUint>>,
}

impl OrderedSample {
    pub(crate) fn new(values: &[f64], weights: Option<&FitWeights>) -> Result<Self> {
        let Some(weights) = weights else {
            let mut values = collect_source(values.iter().copied().map(Ok))?;
            sort_numeric_source(&mut values)?;
            if values.is_empty() {
                return Err(Error::Data("an interval requires observations".into()));
            }
            return Ok(Self {
                values,
                cumulative: None,
            });
        };
        let mut slots = collect_source((0..values.len()).map(Ok))?;
        sort_source_by(&mut slots, |a, b| values[*a].total_cmp(&values[*b]))?;
        let mut selected = Vec::new();
        let mut cumulative = Vec::new();
        reserve_source(&mut selected, slots.len())?;
        reserve_source(&mut cumulative, slots.len())?;
        let mut mass = BigUint::ZERO;
        for slot in slots {
            let w = weights.mass(slot)?;
            if w != BigUint::ZERO {
                mass += w;
                selected.push(values[slot]);
                cumulative.push(mass.clone());
            }
        }
        if selected.is_empty() {
            return Err(Error::Data(
                "weighted samples need positive total weight".into(),
            ));
        }
        Ok(Self {
            values: selected,
            cumulative: Some(cumulative),
        })
    }

    pub(super) fn quantile(&self, p: f64) -> Result<f64> {
        if let Some(cumulative) = &self.cumulative {
            let target = required_mass(&cumulative[cumulative.len() - 1], p)?;
            let index = cumulative.partition_point(|w| w < &target);
            Ok(self.values[index])
        } else {
            Ok(sorted_quantile(&self.values, p))
        }
    }

    /// Weighted inverse CDF for an exact rational probability in [0, 1].
    /// The total mass is unsigned and ordered samples retain only positive mass.
    fn quantile_fraction(&self, numerator: &BigUint, denominator: &BigUint) -> Result<f64> {
        let Some(cumulative) = &self.cumulative else {
            return Err(Error::Data(
                "fractional quantile requires an explicit weighted sample".into(),
            ));
        };
        let total = &cumulative[cumulative.len() - 1];
        let product = total * numerator;
        let target = (product + denominator - 1_u8) / denominator;
        let index = cumulative.partition_point(|w| w < &target);
        Ok(self.values[index])
    }

    /// One 0–100 percentile lookup shared by grouped percentile declarations
    /// and single percentile intervals. Weighted samples compare the exact
    /// declared percentile divided by 100; unweighted samples retain type-7
    /// interpolation on the binary64 ratio.
    pub(super) fn percentile(&self, percentile: f64) -> Result<f64> {
        if self.cumulative.is_some() {
            let numerator = units(percentile)?.into_parts().1;
            let denominator = BigUint::from(100_u8) << 1074_usize;
            return self.quantile_fraction(&numerator, &denominator);
        }
        Ok(sorted_quantile(&self.values, percentile / 100.0))
    }

    /// One of `count` equally spaced 0–100 percentile nodes selected by its
    /// exact index ratio. Unweighted samples keep the integer type-7 rank and
    /// pass only its remainder ratio to the numeric interpolation kernel.
    pub(super) fn percentile_count(&self, index: usize, count: usize) -> Result<f64> {
        let denominator = count - 1;
        if self.cumulative.is_some() {
            return self.quantile_fraction(&BigUint::from(index), &BigUint::from(denominator));
        }
        let n = self.values.len();
        let rank = (n - 1) as u128 * index as u128;
        let divisor = denominator as u128;
        let quotient = usize::try_from(rank / divisor)
            .map_err(|_| Error::Data("percentile rank exceeds the observed sample".into()))?;
        let remainder = rank % divisor;
        if remainder == 0 {
            return Ok(self.values[quotient]);
        }
        let lower = units(self.values[quotient])?;
        let delta = units(self.values[quotient + 1])? - &lower;
        SegmentParameter::new(BigInt::from(remainder), BigInt::from(denominator))
            .interpolate(&lower, &delta)
    }

    /// One equal-probability midpoint quantile at `(index + 0.5) / count`.
    /// Weighted samples use exact cumulative-mass generalized inverse;
    /// unweighted samples retain exact type-7 linear interpolation.
    pub(crate) fn equal_probability_quantile(&self, index: usize, count: usize) -> Result<f64> {
        let numerator = 2_u128 * (index as u128) + 1_u128;
        let denominator = 2_u128 * (count as u128);
        if self.cumulative.is_some() {
            return self.quantile_fraction(&BigUint::from(numerator), &BigUint::from(denominator));
        }
        let n = self.values.len();
        let rank = (n - 1) as u128 * numerator;
        let quotient = usize::try_from(rank / denominator)
            .map_err(|_| Error::Data("quantile rank exceeds the observed sample".into()))?;
        let remainder = rank % denominator;
        if remainder == 0 {
            return Ok(self.values[quotient]);
        }
        let lower = units(self.values[quotient])?;
        let delta = units(self.values[quotient + 1])? - &lower;
        SegmentParameter::new(BigInt::from(remainder), BigInt::from(denominator))
            .interpolate(&lower, &delta)
    }

    /// The first upper endpoint reaching the target is nondecreasing as the
    /// lower endpoint advances. Equal widths keep the lower interval.
    pub(super) fn shortest(&self, level: f64) -> Result<(f64, f64)> {
        let n = self.values.len();
        let mut best = (self.values[0], self.values[n - 1]);
        if let Some(prefix) = &self.cumulative {
            let required = required_mass(&prefix[n - 1], level)?;
            let mut last = 0;
            for first in 0..n {
                operation::check()?;
                let target = if first == 0 {
                    required.clone()
                } else {
                    &prefix[first - 1] + &required
                };
                while last < n && prefix[last] < target {
                    operation::check()?;
                    last += 1;
                }
                if last == n {
                    break;
                }
                consider(&mut best, (self.values[first], self.values[last]))?;
            }
        } else {
            let count = usize::try_from(required_mass(&BigUint::from(n), level)?)
                .map_err(|_| Error::Data("interval mass exceeds the sample size".into()))?;
            for window in self.values.windows(count) {
                operation::check()?;
                consider(&mut best, (window[0], window[count - 1]))?;
            }
        }
        Ok(best)
    }
}

/// Round up only after multiplying by the exact binary probability.
fn required_mass(total: &BigUint, p: f64) -> Result<BigUint> {
    let product = total * units(p)?.into_parts().1;
    Ok((product + ((BigUint::from(1_u8) << 1074_usize) - 1_u8)) >> 1074_usize)
}

fn consider(best: &mut (f64, f64), pair: (f64, f64)) -> Result<()> {
    let width = pair.1 - pair.0;
    let previous = best.1 - best.0;
    // Two different finite spans can round to the same width, including infinity.
    let shorter = match width.partial_cmp(&previous).expect("finite endpoints") {
        std::cmp::Ordering::Equal => {
            units(pair.1)? - units(pair.0)? < units(best.1)? - units(best.0)?
        }
        order => order.is_lt(),
    };
    if shorter {
        *best = pair;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::IntegerValues;

    #[test]
    fn shortest_windows_follow_the_observed_mass_even_when_not_nested() -> Result<()> {
        let sample = OrderedSample::new(&[0., 0., 1., 5., 6., 7., 8., 9.], None)?;
        assert_eq!(sample.shortest(0.375)?, (0., 1.));
        assert_eq!(sample.shortest(0.5)?, (5., 8.));
        Ok(())
    }

    #[test]
    fn frequencies_retain_the_one_occurrence_majority_above_binary64_precision() -> Result<()> {
        let n = 1_u64 << 53;
        let weights = FitWeights::Frequency(IntegerValues::new("w", [n.into(), (n + 1).into()])?);
        let sample = OrderedSample::new(&[-1., 2.], Some(&weights))?;
        assert_eq!(sample.shortest(0.5)?, (2., 2.));
        assert_eq!(sample.shortest(0.5_f64.next_up())?, (-1., 2.));
        Ok(())
    }
}
