//! Placement follows the scientific reduction. The ordinary baseline is
//! zero in the declared input space, even when the target has another origin.

use super::{BarMode, PreparedBars};
use crate::{builder::PlotDescription, plots::PlotKind, Result};

pub(super) fn value_axis(chart: &PlotDescription) -> usize {
    usize::from(!matches!(
        chart.kind(),
        PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
    ))
}

impl PreparedBars {
    pub(super) fn convert_estimates(
        &mut self,
        chart: &PlotDescription,
        mode: BarMode,
    ) -> Result<()> {
        let Some(map) = chart.estimate_converter(value_axis(chart))? else {
            return Ok(());
        };
        let baseline = map.convert(0.)?;
        if chart.bar_input().is_some_and(|input| !input.is_samples()) {
            // Supplied estimates and bounds already share the target for cell
            // validation. Only the baseline still needs its position conversion.
            for bar in &mut self.bars {
                crate::operation::check()?;
                bar.start = baseline;
                bar.nonzero = bar.end.partial_cmp(&baseline) != Some(std::cmp::Ordering::Equal);
            }
            self.value_range = super::value_range(&self.bars, true)?;
            return Ok(());
        }
        self.value_range = map.convert_interval(self.value_range)?;
        if let Some(range) = &mut self.sample_range {
            *range = map.convert_interval(*range)?;
        }
        for bar in &mut self.bars {
            crate::operation::check()?;
            bar.start = if mode == BarMode::Stacked {
                map.convert(bar.start)?
            } else {
                baseline
            };
            bar.end = map.convert(bar.end)?;
            if let Some(interval) = &mut bar.interval {
                *interval = map.convert_interval(*interval)?;
            }
            if let Some(result) = &mut bar.scientific {
                result.value = if mode == BarMode::Stacked {
                    // Never recover the contribution by subtracting rounded endpoints.
                    map.convert(result.value)?
                } else {
                    bar.end
                };
            }
        }
        Ok(())
    }
}
