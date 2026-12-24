//! Observation weights. Integer multiplicities remain exact through selection,
//! cumulative comparisons, totals, and the degrees-of-freedom calculation.
use crate::{
    data::{
        source::{collect_source, sort_source_by},
        ExactInteger, IntegerValues,
    },
    numeric::binary::{signed_ratio, units},
    Error, NumericValues, Result,
};
use num_bigint::{BigInt, BigUint};

/// Denominator used for a probability distribution.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum DistributionMass {
    /// Exact number of ordinary observations or frequency occurrences.
    Count(ExactInteger),
    /// Sum of the original nonnegative mass weights.
    Weight(f64),
}

/// Scientific interpretation of an explicitly bound weight column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WeightKind {
    /// Relative mass of an observation.
    Case,
    /// Exact number of occurrences of the observation.
    Frequency,
    /// Relative inverse variance, for models with an explicit error model.
    Precision,
}

/// Owned weights with the original scalar representation and source metadata.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum FitWeights {
    /// Case or precision weights.
    Numeric(NumericValues),
    /// Exact repetition counts.
    Frequency(IntegerValues),
}

impl From<NumericValues> for FitWeights {
    fn from(v: NumericValues) -> Self {
        Self::Numeric(v)
    }
}
impl From<IntegerValues> for FitWeights {
    fn from(v: IntegerValues) -> Self {
        Self::Frequency(v)
    }
}

impl FitWeights {
    pub(crate) const fn sample_kind(&self) -> WeightKind {
        match self {
            Self::Numeric(_) => WeightKind::Case,
            Self::Frequency(_) => WeightKind::Frequency,
        }
    }
    /// The original numeric column, if this binding uses numeric weights.
    #[must_use]
    pub const fn get_numeric(&self) -> Option<&NumericValues> {
        match self {
            Self::Numeric(v) => Some(v),
            Self::Frequency(_) => None,
        }
    }
    /// The original integer column, if this binding uses frequencies.
    #[must_use]
    pub const fn get_frequency(&self) -> Option<&IntegerValues> {
        match self {
            Self::Numeric(_) => None,
            Self::Frequency(v) => Some(v),
        }
    }
    /// Number of input rows, including zero weights.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Numeric(v) => v.len(),
            Self::Frequency(v) => v.len(),
        }
    }
    /// Whether the input column has no rows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn validate(
        &self,
        kind: WeightKind,
        len: usize,
        rows: Option<&crate::data::SourceRows>,
    ) -> Result<()> {
        if matches!(self, Self::Frequency(_)) != (kind == WeightKind::Frequency) {
            return Err(Error::Data(
                format!(
                    "weights: {kind:?} requires {}",
                    if kind == WeightKind::Frequency {
                        "exact IntegerValues"
                    } else {
                        "NumericValues"
                    }
                )
                .into(),
            ));
        }
        if self.get_numeric().is_some_and(|v| v.get_unit().is_some()) {
            return Err(Error::Data("relative weights must be dimensionless".into()));
        }
        self.validate_rows(kind, len, rows)
    }

    pub(crate) fn validate_rows(
        &self,
        kind: WeightKind,
        len: usize,
        rows: Option<&crate::data::SourceRows>,
    ) -> Result<()> {
        if self.len() != len {
            return Err(Error::Data(
                format!("weights: expected {len} values, got {}", self.len()).into(),
            ));
        }
        for slot in 0..len {
            crate::operation::check()?;
            let ok = match self {
                Self::Numeric(v) => v
                    .get(slot)
                    .flatten()
                    .is_some_and(|w| w.is_finite() && w >= 0.),
                Self::Frequency(v) => v.get(slot).flatten().is_some_and(|w| !w.is_negative()),
            };
            if !ok {
                let value = match self {
                    Self::Numeric(v) => v.get(slot).flatten().map(|w| w.to_string()),
                    Self::Frequency(v) => v.get(slot).flatten().map(|w| w.to_bigint().to_string()),
                };
                let identity = rows
                    .and_then(|r| r.get(slot))
                    .map_or_else(String::new, |id| format!(" (row ID {id})"));
                let value = value.as_deref().unwrap_or("null");
                return Err(Error::Data(format!(
                    "weights: {kind:?} requires finite nonnegative weights at original slot {slot}{identity}, got {value}"
                ).into()));
            }
        }
        Ok(())
    }

    pub(crate) fn select(&self, slots: &[usize]) -> Result<Self> {
        Ok(match self {
            Self::Frequency(v) => Self::Frequency(v.select(slots)?),
            Self::Numeric(v) => Self::Numeric(v.select(slots)?),
        })
    }

    // Numeric masses use a common exact unit of 2^-1074. Integer weights
    // have no scale factor. Neither path needs a rounded cumulative sum.
    pub(super) fn mass(&self, slot: usize) -> Result<BigUint> {
        crate::operation::check()?;
        match self {
            Self::Frequency(v) => v.get(slot).flatten().map(|v| v.to_bigint().into_parts().1),
            Self::Numeric(v) => v
                .get(slot)
                .flatten()
                .map(|v| units(v).map(|v| v.into_parts().1))
                .transpose()?,
        }
        .ok_or_else(|| Error::Data("weights do not align with observations".into()))
    }

    pub(crate) fn total(&self) -> Result<BigUint> {
        (0..self.len()).try_fold(BigUint::ZERO, |total, i| Ok(total + self.mass(i)?))
    }

    pub(crate) fn frequency_sum(&self) -> Result<ExactInteger> {
        ExactInteger::from_parts(false, &self.total()?.to_bytes_be())
    }

    pub(crate) fn numeric_sum(&self) -> Result<f64> {
        finite_ratio(self.total()?.into(), BigUint::from(1_u8) << 1074)
    }

    pub(crate) fn center(&self, values: &[f64], statistic: &super::Summary) -> Result<f64> {
        use super::Summary;
        match statistic {
            Summary::Median => return self.quantile(values, 0.5),
            Summary::Quantile(p) => return self.quantile(values, *p),
            Summary::Function(_) => unreachable!("custom estimator receives the original sample"),
            Summary::Mean | Summary::Sum => {}
        }
        let mut denominator = BigUint::ZERO;
        let mut sum = BigInt::ZERO;
        for (i, &value) in values.iter().enumerate() {
            let w = self.mass(i)?;
            denominator += &w;
            sum += units(value)? * BigInt::from(w);
        }
        if matches!(statistic, Summary::Sum) {
            denominator = BigUint::from(1_u8)
                << if matches!(self, Self::Numeric(_)) {
                    1074
                } else {
                    0
                };
        }
        finite_ratio(sum, denominator << 1074)
    }

    pub(crate) fn quantile(&self, values: &[f64], probability: f64) -> Result<f64> {
        let mut sorted = collect_source((0..values.len()).map(Ok))?;
        sort_source_by(&mut sorted, |a, b| values[*a].total_cmp(&values[*b]))?;
        let target = units(probability)?.into_parts().1 * self.total()?;
        let mut cumulative = BigUint::ZERO;
        for i in sorted {
            let mass = self.mass(i)?;
            if mass != BigUint::ZERO {
                cumulative += mass;
                if (&cumulative << 1074_usize) >= target {
                    return Ok(values[i]);
                }
            }
        }
        Err(Error::Data(
            "weighted quantile needs positive total weight".into(),
        ))
    }

    /// SD and SE of a repeated sample, without expanding a single row.
    pub(crate) fn frequency_spread(&self, values: &[f64], standard_error: bool) -> Result<f64> {
        let mut n = BigUint::ZERO;
        let mut sum = BigInt::ZERO;
        let mut squares = BigUint::ZERO;
        for (i, &value) in values.iter().enumerate() {
            let w = self.mass(i)?;
            n += &w;
            let x = units(value)?;
            squares += x.magnitude() * x.magnitude() * &w;
            sum += x * BigInt::from(w);
        }
        if n <= BigUint::from(1_u8) {
            return Err(Error::Data(
                "frequency spread needs at least two observations".into(),
            ));
        }
        let mut denominator = &n * (&n - 1_u8);
        if standard_error {
            denominator *= &n;
        }
        let numerator = n * squares - sum.magnitude() * sum.magnitude();
        // Take the root before converting to binary64 so that squaring a
        // finite observation cannot overflow or underflow the variance.
        let root = ((numerator << 128_usize) / denominator).sqrt();
        finite_ratio(root.into(), BigUint::from(1_u8) << (1074 + 64))
    }
}

fn finite_ratio(top: BigInt, bottom: BigUint) -> Result<f64> {
    if bottom == BigUint::ZERO {
        return Err(Error::Data(
            "weighted mean needs positive total weight".into(),
        ));
    }
    signed_ratio(top, bottom).map_err(|error| match error {
        Error::Render(_) => Error::Data("weighted result exceeds finite binary64".into()),
        other => other,
    })
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::float_cmp,
        reason = "the constructed dyadic examples have exact binary64 results"
    )]
    use super::*;
    use crate::stats::Summary;

    #[test]
    fn inverse_cdf_compares_exact_mass_at_the_halfway_boundary() -> Result<()> {
        let large = 1_u64 << 53;
        let w = FitWeights::from(IntegerValues::new(
            "w",
            [0, large, large + 1, 0].map(Into::into),
        )?);
        let x = [-9., 1., 7., 9.];
        assert_eq!(w.frequency_sum()?.to_u128(), Some((1_u128 << 54) + 1));
        assert_eq!(w.quantile(&x, 0.)?, 1.);
        assert_eq!(w.center(&x, &Summary::Median)?, 7.);
        assert_eq!(w.quantile(&x, 1.)?, 7.);
        let case = FitWeights::from(NumericValues::new("mass", [f64::MAX, f64::MAX]));
        assert_eq!(case.center(&[-f64::MAX, f64::MAX], &Summary::Mean)?, 0.);
        assert_eq!(case.center(&[2., 6.], &Summary::Median)?, 2.);
        assert!(case.numeric_sum().is_err());
        Ok(())
    }

    #[test]
    fn large_student_t_quantiles_stay_finite_above_the_inverse_beta_range() {
        use crate::stats::student_t_critical;
        // Independent quadrature of (1+x²/df)^(-(df+1)/2) on [0,12].
        for (df, expected) in [
            (32_768_usize, 1.960_036_383_141),
            (65_536_usize, 1.960_000_183_183_529_2),
            (199_999_999, 1.959_963_996_401_409_5),
        ] {
            let t = student_t_critical(df, 0.95).unwrap();
            assert!((t - expected).abs() < 1e-10, "{df}: {t}");
        }
        let frequency = BigUint::from(1_u8) << 1200_usize;
        let t = student_t_critical(frequency - 1_u8, 0.95).unwrap();
        assert!((t - 1.959_963_984_540_054).abs() < 1e-12);
    }

    #[test]
    fn frequency_moments_match_replicates_even_when_variance_overflows() -> Result<()> {
        let w = FitWeights::from(IntegerValues::new("n", [3, 1].map(Into::into))?);
        let x = [1., 5.];
        assert_eq!(w.center(&x, &Summary::Mean)?, 2.);
        assert_eq!(w.center(&x, &Summary::Sum)?, 8.);
        assert_eq!(w.frequency_spread(&x, false)?, 2.);
        assert_eq!(w.frequency_spread(&x, true)?, 1.);
        assert_eq!(w.frequency_spread(&[0., f64::MAX], false)?, f64::MAX / 2.);
        Ok(())
    }
}
