//! One ascending sample for all requested quantiles and shortest closed intervals.
use super::{distribution::sorted_quantile, FitWeights};
use crate::{
    data::source::{collect_source, reserve_source, sort_numeric_source, sort_source_by},
    numeric::binary::units,
    operation, Error, Result,
};
use num_bigint::BigUint;

/// The weighted form only stores positions of positive mass. Its cumulative
/// mass is in the same exact integer units as the bound weights.
pub(super) struct OrderedSample {
    values: Vec<f64>,
    cumulative: Option<Vec<BigUint>>,
}

impl OrderedSample {
    pub(super) fn new(values: &[f64], weights: Option<&FitWeights>) -> Result<Self> {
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
                "weighted intervals need positive total weight".into(),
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
    use crate::{data::IntegerValues, NumericValues};

    #[test]
    fn shortest_windows_follow_the_observed_mass_even_when_not_nested() -> Result<()> {
        let sample = OrderedSample::new(&[0., 0., 1., 5., 6., 7., 8., 9.], None)?;
        assert_eq!(sample.shortest(0.375)?, (0., 1.));
        assert_eq!(sample.shortest(0.5)?, (5., 8.));
        Ok(())
    }

    #[test]
    fn shortest_width_comparison_survives_overflow_and_rounding() -> Result<()> {
        let a = f64::MAX;
        let mut best = (-a, a);
        consider(&mut best, (-a / 2., a))?;
        assert_eq!(best, (-a / 2., a));
        let sample = OrderedSample::new(&[-a, 1., a], None)?;
        assert_eq!(sample.shortest(0.625)?, (1., a));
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

    #[test]
    fn case_quantiles_exclude_zero_mass_at_both_edges() -> Result<()> {
        let w = FitWeights::Numeric(NumericValues::new("w", [0., 0.25, 0.5, 0.25, 0.]));
        let s = OrderedSample::new(&[-10., 0., 4., 6., 10.], Some(&w))?;
        for (p, v) in [(0., 0.), (0.25, 0.), (0.25_f64.next_up(), 4.), (1., 6.)] {
            assert_eq!(s.quantile(p)?.to_bits(), f64::to_bits(v));
        }
        Ok(())
    }
}
