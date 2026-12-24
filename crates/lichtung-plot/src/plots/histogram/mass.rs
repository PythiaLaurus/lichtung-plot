//! Accumulate record counts separately from nonnegative mass. A binary64
//! weight is an integer multiple of 2^-1074. Keep that integer through
//! division by both total mass and width, including very narrow bins.
use crate::{
    data::{source::reserve_source, ExactInteger},
    numeric::binary::{signed_ratio, units},
    stats::{Cumulative, DistributionMass, HistogramStat},
    Error, Result,
};
use num_bigint::{BigInt, BigUint};
use num_rational::BigRational;
use num_traits::Zero;

const BINARY_UNIT_BITS: usize = 1074;
const PRODUCT_UNIT_BITS: usize = 2148;

/// A denominator is trained independently of the groups sharing edges.
/// Preserve its integer representation through every per-bin ratio.
#[derive(Debug, Clone)]
pub(crate) struct Total {
    pub count: usize,
    weight: Option<BigUint>,
}

impl Total {
    pub(crate) fn is_positive(&self) -> bool {
        self.weight
            .as_ref()
            .map_or(self.count > 0, |weight| weight.bits() > 0)
    }

    pub(crate) fn new(weighted: bool) -> Self {
        Self {
            count: 0,
            weight: weighted.then_some(BigUint::ZERO),
        }
    }

    /// Exact mass in binary64 subnormal integer units, or the exact row count.
    pub(super) fn exact_units(&self) -> BigUint {
        self.weight
            .clone()
            .unwrap_or_else(|| BigUint::from(self.count) << BINARY_UNIT_BITS)
    }

    pub(crate) fn add(&mut self, weight: Option<f64>) -> Result<Option<BigUint>> {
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
                signed_ratio(w.clone().into(), BigUint::from(1_u8) << BINARY_UNIT_BITS).map_err(
                    |_| Error::Data("histogram: weight sum exceeds finite binary64".into()),
                )
            })
            .transpose()
    }
    fn value(&self) -> Result<f64> {
        Ok(self.sum()?.unwrap_or(self.count as f64))
    }

    pub(crate) fn denominator(&self) -> Result<DistributionMass> {
        Ok(match self.sum()? {
            Some(w) => DistributionMass::Weight(w),
            None => DistributionMass::Count(ExactInteger::from(self.count)),
        })
    }
}

/// Exact mass-like ratio before one KDE fraction and optional width division.
/// All intermediate products stay in integer units and round to binary64 once.
#[derive(Debug, Clone)]
pub(super) struct ExactMassRatio {
    numerator: BigUint,
    denominator: BigUint,
}

impl ExactMassRatio {
    fn from_units(numerator: BigUint, scale_bits: usize) -> Self {
        Self {
            numerator,
            denominator: BigUint::from(1_u8) << scale_bits,
        }
    }

    fn from_total(total: &Total) -> Self {
        Self::from_units(total.exact_units(), BINARY_UNIT_BITS)
    }

    fn from_total_division(local: &Total, denominator: &Total) -> Result<Self> {
        let denominator = denominator.exact_units();
        if denominator.bits() == 0 {
            return Err(Error::Data(
                "histogram: expected bin mass requires a positive denominator".into(),
            ));
        }
        Ok(Self {
            numerator: local.exact_units(),
            denominator,
        })
    }

    fn width_units(width: f64, index: usize) -> Result<BigUint> {
        if !width.is_finite() || width <= 0. {
            return Err(Error::Data(
                format!("histogram: bin {index} width must be finite positive").into(),
            ));
        }
        Ok(units(width)?.into_parts().1)
    }

    fn validate_fraction(fraction: &BigRational, index: usize) -> Result<()> {
        if fraction.numer() < &BigInt::ZERO {
            return Err(Error::Data(
                format!("histogram: KDE bin {index} integral is not finite nonnegative").into(),
            ));
        }
        Ok(())
    }

    fn value_ratio(
        &self,
        fraction: &BigRational,
        percent: bool,
        width_units: Option<&BigUint>,
    ) -> BigRational {
        let mut numerator = &self.numerator * fraction.numer().magnitude();
        let mut denominator = &self.denominator * fraction.denom().magnitude();
        if let Some(width) = width_units {
            numerator <<= BINARY_UNIT_BITS;
            denominator *= width;
        }
        if percent {
            numerator *= 100_u8;
        }
        BigRational::new(numerator.into(), denominator.into())
    }

    pub(super) fn expected_ratios(
        &self,
        fractions: &[BigRational],
        widths: Option<&[f64]>,
        percent: bool,
    ) -> Result<Vec<BigRational>> {
        if widths.is_some_and(|widths| widths.len() != fractions.len()) {
            return Err(Error::Render(
                "histogram: expected bin widths do not match fractions".into(),
            ));
        }
        let mut values = Vec::new();
        reserve_source(&mut values, fractions.len())?;
        for (index, fraction) in fractions.iter().enumerate() {
            crate::operation::check()?;
            Self::validate_fraction(fraction, index)?;
            let width_units = widths
                .map(|widths| Self::width_units(widths[index], index))
                .transpose()?;
            values.push(self.value_ratio(fraction, percent, width_units.as_ref()));
        }
        Ok(values)
    }

    pub(super) fn cumulative_ratios(
        &self,
        fractions: &[BigRational],
        direction: Cumulative,
        percent: bool,
    ) -> Result<Vec<BigRational>> {
        for (index, fraction) in fractions.iter().enumerate() {
            crate::operation::check()?;
            Self::validate_fraction(fraction, index)?;
        }
        let mut values = Vec::new();
        reserve_source(&mut values, fractions.len())?;
        values.resize(fractions.len(), BigRational::zero());
        let mut running = BigRational::zero();
        if direction == Cumulative::Reverse {
            for index in (0..fractions.len()).rev() {
                crate::operation::check()?;
                running += &fractions[index];
                values[index] = self.value_ratio(&running, percent, None);
            }
        } else {
            for (index, fraction) in fractions.iter().enumerate() {
                crate::operation::check()?;
                running += fraction;
                values[index] = self.value_ratio(&running, percent, None);
            }
        }
        Ok(values)
    }
}

/// Select the exact sample mass base for expected bin values and whether the
/// resulting statistic carries the extra percent factor.
pub(super) fn sample_expected_base(
    local: &Total,
    denominator: &Total,
    stat: HistogramStat,
    cumulative: Cumulative,
) -> Result<(ExactMassRatio, bool)> {
    let target = if cumulative == Cumulative::Off {
        stat
    } else {
        cumulative.height(stat)
    };
    match target {
        HistogramStat::Count | HistogramStat::Frequency => {
            Ok((ExactMassRatio::from_total(local), false))
        }
        HistogramStat::Probability | HistogramStat::Density => Ok((
            ExactMassRatio::from_total_division(local, denominator)?,
            false,
        )),
        HistogramStat::Percent => Ok((
            ExactMassRatio::from_total_division(local, denominator)?,
            true,
        )),
    }
}

/// Exact supplied-geometry population base inferred from raw pre-cumulative
/// heights, matching count/probability/percent sums and rate area sums.
pub(super) fn supplied_expected_base(
    stat: HistogramStat,
    heights: &[f64],
    widths: &[f64],
) -> Result<ExactMassRatio> {
    if heights.len() != widths.len() {
        return Err(Error::Render(
            "histogram: supplied bin heights do not match expected bins".into(),
        ));
    }
    let rate = matches!(stat, HistogramStat::Frequency | HistogramStat::Density);
    let mut total = BigUint::ZERO;
    for (index, (&height, &width)) in heights.iter().zip(widths).enumerate() {
        crate::operation::check()?;
        if !height.is_finite() || height < 0. {
            return Err(Error::Data(
                format!("histogram: supplied bin {index} height is not finite nonnegative").into(),
            ));
        }
        let height_units = units(height)?.into_parts().1;
        if rate {
            total += height_units * ExactMassRatio::width_units(width, index)?;
        } else {
            total += height_units;
        }
    }
    Ok(ExactMassRatio::from_units(
        total,
        if rate {
            PRODUCT_UNIT_BITS
        } else {
            BINARY_UNIT_BITS
        },
    ))
}

#[derive(Debug)]
pub(crate) struct Masses {
    pub(super) counts: Vec<usize>,
    pub(super) total: Total,
    weights: Option<Vec<BigUint>>,
}
impl Masses {
    pub(crate) fn new(len: usize, weighted: bool) -> Result<Self> {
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
    pub(crate) fn add(&mut self, index: usize, weight: Option<f64>) -> Result<()> {
        self.counts[index] += 1;
        if let Some(added) = self.total.add(weight)? {
            self.weights.as_mut().expect("weighted bins")[index] += added;
        }
        Ok(())
    }

    /// Keep the actual group numerator for the internal conditional KDE.
    /// Source counts, mass columns and members continue to belong to the group.
    pub(crate) fn normalize(&mut self, pool: Option<&Total>) -> Result<Option<(f64, f64)>> {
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
    pub(crate) fn value(&self, i: usize, stat: HistogramStat, width: f64) -> Option<f64> {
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

    pub(crate) fn into_counts(self) -> Vec<usize> {
        self.counts
    }

    fn weighted_parts(
        &self,
        m: &BigUint,
        stat: HistogramStat,
        width: f64,
    ) -> Option<(BigInt, BigUint)> {
        use HistogramStat::{Count, Density, Frequency, Percent, Probability};
        let w = self.total.weight.as_ref()?;
        if matches!(stat, Probability | Percent | Density) && w.bits() == 0 {
            return None;
        }
        if m.bits() == 0 {
            return Some((BigInt::from(0), BigUint::from(1_u8)));
        }
        let d = || units(width).ok().map(|v| v.into_parts().1);
        Some(match stat {
            Count => (m.clone().into(), BigUint::from(1_u8) << BINARY_UNIT_BITS),
            Probability => (m.clone().into(), w.clone()),
            Percent => ((m * 100_u8).into(), w.clone()),
            Frequency => (m.clone().into(), d()?),
            Density => ((m << BINARY_UNIT_BITS).into(), w * d()?),
        })
    }

    /// Exact rational for one statistic contribution, before binary64 rounding.
    pub(crate) fn exact_ratio(
        &self,
        count: usize,
        m: &BigUint,
        stat: HistogramStat,
        width: f64,
    ) -> Option<BigRational> {
        use HistogramStat::{Count, Density, Frequency, Percent, Probability};
        if self.total.weight.is_some() {
            let (top, bottom) = self.weighted_parts(m, stat, width)?;
            return Some(BigRational::new(top, bottom.into()));
        }
        let n = self.total.count;
        match stat {
            Count => Some(BigRational::from_integer(count.into())),
            Probability => (n > 0).then(|| BigRational::new(count.into(), n.into())),
            Percent => (n > 0).then(|| BigRational::new(BigInt::from(count) * 100_u8, n.into())),
            Frequency | Density => {
                let width = BigRational::from_float(width)?;
                if width.is_zero() {
                    return None;
                }
                let amount = if stat == Density {
                    if n == 0 {
                        return None;
                    }
                    BigRational::new(count.into(), n.into())
                } else {
                    BigRational::from_integer(count.into())
                };
                Some(amount / width)
            }
        }
    }

    pub(crate) fn amount(
        &self,
        count: usize,
        m: &BigUint,
        stat: HistogramStat,
        width: f64,
    ) -> Option<f64> {
        use HistogramStat::{Count, Density, Frequency, Percent, Probability};
        if self.total.weight.is_some() {
            let (top, bottom) = self.weighted_parts(m, stat, width)?;
            return signed_ratio(top, bottom).ok();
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
