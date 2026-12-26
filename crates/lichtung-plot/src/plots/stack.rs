//! Exact signed prefixes. A consumer rounds boundaries only after division.
use crate::{
    numeric::binary::{signed_ratio, units},
    units::{Converter, Equivalency, Unit},
    Error, Result,
};
use num_bigint::{BigInt, BigUint};
use num_rational::BigRational as Q;
use num_traits::{Signed, Zero};
use std::sync::LazyLock;

/// Denominator for a stack at one coordinate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StackNorm {
    /// Stack the actual contributions.
    #[default]
    None,
    /// Require nonnegative values with positive total.
    Total,
    /// Divide each populated side by its own absolute total.
    Sign,
}

impl StackNorm {
    /// The logical share axis, before the plot's axis order is applied.
    pub(crate) fn share_axis(self, kind: super::PlotKind) -> Option<usize> {
        if self == Self::None {
            return None;
        }
        match kind {
            super::PlotKind::StackedHorizontalBar => Some(0),
            super::PlotKind::StackedBar | super::PlotKind::Stackplot => Some(1),
            _ => None,
        }
    }
}

pub(crate) fn rounded(q: &Q) -> Result<f64> {
    crate::numeric::binary::signed_ratio(q.numer().clone(), q.denom().magnitude().clone())
}

#[derive(Debug)]
pub(crate) struct Prefix {
    pub(crate) start: Q,
    pub(crate) end: Q,
    pub(crate) thickness: Q,
}

/// The side of a zero is inherited from the adjacent open interval.
pub(crate) fn prefixes<'a>(
    values: impl Iterator<Item = (&'a Q, bool)> + Clone,
    norm: StackNorm,
) -> Result<Vec<Prefix>> {
    let mut totals = [Q::zero(), Q::zero()];
    for (v, negative) in values.clone() {
        crate::operation::check()?;
        totals[usize::from(negative)] += v.abs();
    }
    if norm == StackNorm::Total && (totals[0].is_zero() || !totals[1].is_zero()) {
        return Err(Error::Data(
            "total normalization requires nonnegative contributions and a positive denominator"
                .into(),
        ));
    }
    let mut sums = [Q::zero(), Q::zero()];
    crate::data::source::collect_source(values.map(|(value, negative)| {
        let side = usize::from(negative);
        let normalize = |v: &Q| {
            if norm == StackNorm::None || totals[side].is_zero() {
                v.clone()
            } else {
                v / &totals[side]
            }
        };
        let start = normalize(&sums[side]);
        sums[side] += value;
        Ok(Prefix {
            start,
            end: normalize(&sums[side]),
            thickness: normalize(value),
        })
    }))
}

pub(crate) fn share_unit() -> &'static Unit {
    static ONE: LazyLock<Unit> = LazyLock::new(|| Unit::parse("1").expect("dimensionless unit"));
    &ONE
}

pub(crate) fn share_converter(
    target: &Unit,
    relation: Option<Equivalency>,
) -> crate::Result<Converter> {
    let map = share_unit().converter_to(target)?;
    if relation.is_some() || !map.is_affine() || map.convert(0.)? != 0. || map.convert(1.)? <= 0. {
        return Err(crate::Error::Data(
            "stack shares require a positive ratio unit".into(),
        ));
    }
    Ok(map)
}

pub(crate) fn share_target(target: Option<&Unit>) -> Result<Option<Converter>> {
    target
        .filter(|u| !u.same_representation(share_unit()))
        .map(|u| share_converter(u, None))
        .transpose()
}

pub(crate) struct Column<'a> {
    prefix: BigInt,
    denominator: BigUint,
    target: Option<&'a Converter>,
    end: f64,
}

impl<'a> Column<'a> {
    pub(crate) fn new(
        fill: bool,
        target: Option<&'a Converter>,
        heights: impl Iterator<Item = f64>,
    ) -> Result<Self> {
        let denominator = if fill {
            let mut sum = BigUint::ZERO;
            for h in heights {
                crate::operation::check()?;
                sum += units(h)?.magnitude();
            }
            sum
        } else {
            BigUint::from(1u8) << 1074
        };
        Ok(Self {
            prefix: BigInt::ZERO,
            denominator,
            target,
            end: 0.,
        })
    }

    pub(crate) fn push(&mut self, height: f64) -> Result<(f64, f64)> {
        let (start, end) = self.push_continuous(height)?;
        if height > 0. && end <= start {
            return Err(Error::Data(
                "positive stack contribution collapses to zero thickness".into(),
            ));
        }
        Ok((start, end))
    }

    pub(crate) fn undefined(&self) -> bool {
        self.denominator.bits() == 0
    }

    // A continuous profile can taper below one ulp of its local baseline.
    // Preserve the exact prefix for subsequent curves, even at that node.
    pub(crate) fn push_continuous(&mut self, height: f64) -> Result<(f64, f64)> {
        crate::operation::check()?;
        let start = self.end;
        if height == 0. {
            return Ok((start, start));
        }
        if height < 0. {
            return Err(Error::Data(
                "stack requires nonnegative contributions".into(),
            ));
        }
        self.prefix += units(height)?;
        self.end = if let Some(target) = self.target {
            target.convert_ratio(&Q::new(
                self.prefix.clone(),
                self.denominator.clone().into(),
            ))?
        } else {
            signed_ratio(self.prefix.clone(), self.denominator.clone()).map_err(
                |error| match error {
                    Error::Render(_) => {
                        Error::Data("stack endpoint exceeds finite binary64".into())
                    }
                    _ => error,
                },
            )?
        };
        Ok((start, self.end))
    }
}
