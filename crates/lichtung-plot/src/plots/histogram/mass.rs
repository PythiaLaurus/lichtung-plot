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

#[derive(Debug)]
struct Weights {
    bins: Vec<BigUint>,
    total: BigUint,
}

#[derive(Debug)]
pub(super) struct Masses {
    pub(super) counts: Vec<usize>,
    pub(super) admitted: usize,
    weights: Option<Weights>,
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
            Some(Weights {
                bins,
                total: BigUint::ZERO,
            })
        } else {
            None
        };
        Ok(Self {
            counts,
            weights,
            admitted: 0,
        })
    }

    pub(super) fn add(&mut self, index: usize, weight: Option<f64>) -> Result<()> {
        self.counts[index] += 1;
        self.admitted += 1;
        if let Some(w) = &mut self.weights {
            let added = units(weight.expect("validated histogram weight"))?
                .into_parts()
                .1;
            w.bins[index] += &added;
            w.total += added;
        }
        Ok(())
    }

    pub(super) fn reverse(&mut self) {
        self.counts.reverse();
        if let Some(w) = &mut self.weights {
            w.bins.reverse();
        }
    }

    pub(super) fn denominator(&self) -> Result<DistributionMass> {
        match &self.weights {
            Some(w) => signed_ratio(w.total.clone().into(), BigUint::from(1_u8) << 1074)
                .map(DistributionMass::Weight)
                .map_err(|_| Error::Data("histogram: weight sum exceeds finite binary64".into())),
            None => Ok(DistributionMass::Count(ExactInteger::from(self.admitted))),
        }
    }

    pub(super) fn weighted(&self) -> bool {
        self.weights.is_some()
    }

    pub(super) fn has_mass(&self) -> bool {
        self.weights
            .as_ref()
            .map_or(self.admitted > 0, |w| w.total != BigUint::ZERO)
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
            (weights.bins[i].clone(), weights.total.clone())
        } else {
            (
                BigUint::from(self.counts[i]) << 1074_usize,
                BigUint::from(self.admitted) << 1074_usize,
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
        self.weights.as_ref().map(|w| &w.bins[index])
    }

    pub(super) fn amount(
        &self,
        count: usize,
        m: &BigUint,
        stat: HistogramStat,
        width: f64,
    ) -> Option<f64> {
        use HistogramStat::{Count, Density, Frequency, Percent, Probability};
        if let Some(w) = &self.weights {
            if matches!(stat, Probability | Percent | Density) && w.total == BigUint::ZERO {
                return None;
            }
            if m.bits() == 0 {
                return Some(0.);
            }
            let d = || units(width).ok().map(|v| v.into_parts().1);
            let (top, bottom) = match stat {
                Count => (m.clone(), BigUint::from(1_u8) << 1074),
                Probability => (m.clone(), w.total.clone()),
                Percent => (m * 100_u8, w.total.clone()),
                Frequency => (m.clone(), d()?),
                Density => (m << 1074_usize, &w.total * d()?),
            };
            return signed_ratio(top.into(), bottom).ok();
        }
        let m = count as f64;
        let n = self.admitted as f64;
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
