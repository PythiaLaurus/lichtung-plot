//! Inclusive scans follow the authored coordinate. Axis reversal and unit
//! conversion happen only after computing the scientific heights.
use super::{mass::Masses, Bin};
use crate::{
    data::source::collect_source,
    numeric::binary::{signed_ratio, units},
    stats::{Cumulative, HistogramStat},
    Error, Result,
};
use num_bigint::BigUint;

fn indices(direction: Cumulative, len: usize) -> impl Iterator<Item = usize> {
    (0..len).map(move |i| {
        if direction == Cumulative::Reverse {
            len - 1 - i
        } else {
            i
        }
    })
}

/// Sum the declared ordinates without inferring a population size. A supplied
/// rate or density integrates to mass or probability over the original bin.
pub(super) fn integrate(
    bins: &mut [Bin],
    stat: HistogramStat,
    direction: Cumulative,
    widths: Option<&crate::NumericValues>,
) -> Result<()> {
    let rate = matches!(stat, HistogramStat::Density | HistogramStat::Frequency);
    let scale = BigUint::from(1_u8) << if rate { 2148_usize } else { 1074 };
    let mut running = BigUint::ZERO;
    for i in indices(direction, bins.len()) {
        crate::operation::check()?;
        let bin = &mut bins[i];
        let mut contribution = units(bin.height)?.into_parts().1;
        if rate {
            contribution *= if let Some(widths) = widths {
                units(
                    widths
                        .get(i)
                        .flatten()
                        .ok_or_else(|| Error::Data("histogram: missing decade width".into()))?,
                )?
                .into_parts()
                .1
            } else {
                (units(bin.upper)? - units(bin.lower)?).into_parts().1
            };
        }
        running += contribution;
        bin.height = signed_ratio(running.clone().into(), scale.clone()).map_err(|_| {
            Error::Data(
                format!("histogram: cumulative height overflows at supplied bin {i}").into(),
            )
        })?;
    }
    Ok(())
}

impl Masses {
    // The same scan produces both the heights and the owned result fields.
    // Keep only the current exact prefix, even for a million nearly empty bins.
    pub(crate) fn scan<T>(
        &self,
        direction: Cumulative,
        mut f: impl FnMut(usize, &BigUint) -> Result<T>,
    ) -> Result<Vec<T>> {
        let mut n = 0_usize;
        let mut weight = BigUint::ZERO;
        let mut values = collect_source(indices(direction, self.counts.len()).map(|i| {
            n += self.counts[i];
            if let Some(mass) = self.weight(i) {
                weight += mass;
            }
            f(n, &weight)
        }))?;
        if direction == Cumulative::Reverse {
            values.reverse();
        }
        Ok(values)
    }

    pub(super) fn accumulated(
        &self,
        direction: Cumulative,
        stat: HistogramStat,
    ) -> Result<Vec<Option<f64>>> {
        self.scan(direction, |n, m| Ok(self.amount(n, m, stat, 1.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_integral_retains_small_supplied_tail_after_large_bin() -> Result<()> {
        let mut bins = [
            Bin {
                lower: 0.,
                upper: 1.,
                height: 1e200,
            },
            Bin {
                lower: 1.,
                upper: 4.,
                height: 2.,
            },
            Bin {
                lower: 4.,
                upper: 6.,
                height: 0.25,
            },
        ];
        integrate(
            &mut bins,
            HistogramStat::Frequency,
            Cumulative::Reverse,
            None,
        )?;
        assert_eq!(
            bins.map(|bin| bin.height.to_bits()),
            [1e200, 6.5, 0.5].map(f64::to_bits)
        );
        Ok(())
    }
}
