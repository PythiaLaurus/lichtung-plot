//! Accumulate record counts separately from nonnegative mass. A binary64
//! weight is an integer multiple of 2^-1074. Keep that integer through
//! division by both total mass and width, including very narrow bins.
use crate::{
    data::{source::reserve_source, ExactInteger},
    numeric::binary::{signed_ratio, units},
    stats::{DistributionMass, HistogramStat},
    Error, Result,
};
use num_bigint::BigUint;

/// A denominator is trained independently of the groups sharing edges.
/// Preserve its integer representation through every per-bin ratio.
#[derive(Debug, Clone)]
pub(super) struct Total {
    pub count: usize,
    weight: Option<BigUint>,
}

impl Total {
    pub(super) fn new(weighted: bool) -> Self {
        Self {
            count: 0,
            weight: weighted.then_some(BigUint::ZERO),
        }
    }

    pub(super) fn add(&mut self, weight: Option<f64>) -> Result<Option<BigUint>> {
        self.count += 1;
        if let Some(total) = &mut self.weight {
            let amount = units(weight.expect("validated sample mass"))?
                .into_parts()
                .1;
            *total += &amount;
            return Ok(Some(amount));
        }
        Ok(None)
    }

    fn sum(&self) -> Result<Option<f64>> {
        self.weight
            .as_ref()
            .map(|w| {
                signed_ratio(w.clone().into(), BigUint::from(1_u8) << 1074).map_err(|_| {
                    Error::Data("histogram: weight sum exceeds finite binary64".into())
                })
            })
            .transpose()
    }
    fn value(&self) -> Result<f64> {
        Ok(self.sum()?.unwrap_or(self.count as f64))
    }

    fn denominator(&self) -> Result<DistributionMass> {
        Ok(match self.sum()? {
            Some(w) => DistributionMass::Weight(w),
            None => DistributionMass::Count(ExactInteger::from(self.count)),
        })
    }
}

#[derive(Debug)]
pub(super) struct Masses {
    pub(super) counts: Vec<usize>,
    pub(super) total: Total,
    weights: Option<Vec<BigUint>>,
}
impl Masses {
    pub(super) fn new(len: usize, weighted: bool) -> Result<Self> {
        let mut counts = Vec::new();
        reserve_source(&mut counts, len)?;
        counts.resize(len, 0);
        let weights = if weighted {
            let mut bins = Vec::new();
            reserve_source(&mut bins, len)?;
            bins.resize(len, BigUint::ZERO);
            Some(bins)
        } else {
            None
        };
        Ok(Self {
            counts,
            total: Total::new(weighted),
            weights,
        })
    }
    pub(super) fn add(&mut self, index: usize, weight: Option<f64>) -> Result<()> {
        self.counts[index] += 1;
        if let Some(added) = self.total.add(weight)? {
            self.weights.as_mut().expect("weighted bins")[index] += added;
        }
        Ok(())
    }

    /// Keep the actual group numerator for the internal conditional KDE.
    /// Source counts, mass columns and members continue to belong to the group.
    pub(super) fn normalize(&mut self, pool: Option<&Total>) -> Result<Option<(f64, f64)>> {
        let group = self.total.value()?;
        if let Some(pool) = pool {
            self.total.clone_from(pool);
        }
        let denominator = self.total.value()?;
        Ok((group.to_bits() != denominator.to_bits()).then_some((group, denominator)))
    }

    pub(super) fn reverse(&mut self) {
        self.counts.reverse();
        if let Some(w) = &mut self.weights {
            w.reverse();
        }
    }

    pub(super) fn denominator(&self) -> Result<DistributionMass> {
        self.total.denominator()
    }

    pub(super) fn weighted(&self) -> bool {
        self.weights.is_some()
    }

    pub(super) fn has_mass(&self) -> bool {
        self.total
            .weight
            .as_ref()
            .map_or(self.total.count > 0, |w| w.bits() > 0)
    }

    /// Two finite edges can have a difference larger than f64::MAX.
    /// The inverse width and the resulting rate can still be representable.
    pub(super) fn bin_value(
        &self,
        i: usize,
        stat: HistogramStat,
        width: f64,
        bounds: (f64, f64),
    ) -> Option<f64> {
        if width.is_finite() || !matches!(stat, HistogramStat::Density | HistogramStat::Frequency) {
            return self.value(i, stat, width);
        }
        let span = (units(bounds.1).ok()? - units(bounds.0).ok()?)
            .into_parts()
            .1;
        let (amount, denominator) = if let Some(weights) = &self.weights {
            (
                weights[i].clone(),
                self.total.weight.clone().expect("weighted population"),
            )
        } else {
            (
                BigUint::from(self.counts[i]) << 1074_usize,
                BigUint::from(self.total.count) << 1074_usize,
            )
        };
        if stat == HistogramStat::Frequency {
            signed_ratio(amount.into(), span).ok()
        } else {
            signed_ratio((amount << 1074_usize).into(), denominator * span).ok()
        }
    }

    /// Undefined proportions and unrepresentable companion fields are null.
    /// The selected statistic must instead yield a finite plotting height.
    pub(super) fn value(&self, i: usize, stat: HistogramStat, width: f64) -> Option<f64> {
        self.amount(
            self.counts[i],
            self.weight(i).unwrap_or(&BigUint::ZERO),
            stat,
            width,
        )
    }

    pub(super) fn weight(&self, index: usize) -> Option<&BigUint> {
        self.weights.as_ref().map(|w| &w[index])
    }

    pub(super) fn amount(
        &self,
        count: usize,
        m: &BigUint,
        stat: HistogramStat,
        width: f64,
    ) -> Option<f64> {
        use HistogramStat::{Count, Density, Frequency, Percent, Probability};
        if let Some(w) = &self.total.weight {
            if matches!(stat, Probability | Percent | Density) && w.bits() == 0 {
                return None;
            }
            if m.bits() == 0 {
                return Some(0.);
            }
            let d = || units(width).ok().map(|v| v.into_parts().1);
            let (top, bottom) = match stat {
                Count => (m.clone(), BigUint::from(1_u8) << 1074),
                Probability => (m.clone(), w.clone()),
                Percent => (m * 100_u8, w.clone()),
                Frequency => (m.clone(), d()?),
                Density => (m << 1074_usize, w * d()?),
            };
            return signed_ratio(top.into(), bottom).ok();
        }
        let m = count as f64;
        let n = self.total.count as f64;
        let v = match stat {
            Count => m,
            Probability => m / n,
            Percent => 100. * m / n,
            Frequency => m / width,
            Density => (m / n) / width,
        };
        v.is_finite().then_some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_denominator_preserves_mass_below_one_ulp_of_the_total() -> Result<()> {
        let mut population = Total::new(true);
        let _ = population.add(Some(1.0))?;
        let _ = population.add(Some(f64::EPSILON / 2.0))?;
        let mut local = Masses::new(1, true)?;
        local.add(0, Some(1.0))?;
        local.normalize(Some(&population))?;

        // The public denominator rounds to 1. Its exact value still matters
        // when the local bin's mass is divided by it.
        assert_eq!(local.denominator()?, DistributionMass::Weight(1.0));
        assert_eq!(local.value(0, HistogramStat::Count, 1.), Some(1.0));
        assert_eq!(
            local.value(0, HistogramStat::Probability, 1.),
            Some(1.0_f64.next_down())
        );
        Ok(())
    }

    #[test]
    fn finite_edges_can_yield_a_subnormal_density_even_when_width_overflows() -> Result<()> {
        let bounds = (-1e308, 1e308);
        let mut unweighted = Masses::new(1, false)?;
        unweighted.add(0, None)?;
        assert_eq!(
            unweighted.bin_value(0, HistogramStat::Density, f64::INFINITY, bounds),
            Some(5e-309)
        );
        let mut weighted = Masses::new(1, true)?;
        weighted.add(0, Some(1e308))?;
        assert_eq!(
            weighted.bin_value(0, HistogramStat::Frequency, f64::INFINITY, bounds),
            Some(0.5)
        );
        Ok(())
    }
    #[test]
    fn weighted_density_divides_by_mass_and_width_before_rounding() -> Result<()> {
        let mut m = Masses::new(2, true)?;
        m.add(0, Some(1e-250))?;
        m.add(1, Some(1e250))?;
        assert_eq!(m.value(0, HistogramStat::Probability, 1e-250), Some(0.));
        assert_eq!(m.value(0, HistogramStat::Density, 1e-250), Some(1e-250));
        m.add(0, Some(0.))?;
        assert_eq!(m.counts, [2, 1]);
        assert_eq!(m.value(0, HistogramStat::Frequency, 1e-250), Some(1.));
        Ok(())
    }
}
