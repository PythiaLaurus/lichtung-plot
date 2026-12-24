//! Placement follows the scientific reduction. The ordinary baseline is
//! zero in the declared input space, even when the target has another origin.

use super::{BarMode, PreparedBars, ResolvedBaseline};
use crate::spec::BarSource;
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
        let map = chart.estimate_converter(value_axis(chart))?;
        if let Some(input) = chart.bar_input() {
            match &input.source {
                BarSource::Heights { .. } | BarSource::Spans { .. } => {
                    return Ok(());
                }
                BarSource::Estimates { .. } | BarSource::Intervals { .. } => {
                    for bar in &mut self.bars {
                        crate::operation::check()?;
                        let baseline = match bar.baseline {
                            Some(ResolvedBaseline::Numeric { target, .. }) => target,
                            None => 0.0,
                            Some(_) => {
                                return Err(crate::Error::Data(
                                    "bar estimates require a numeric baseline".into(),
                                ))
                            }
                        };
                        bar.start = baseline;
                        bar.nonzero =
                            bar.end.partial_cmp(&bar.start) != Some(std::cmp::Ordering::Equal);
                        if let Some(result) = &mut bar.scientific {
                            result.value = bar.end;
                        }
                    }
                    self.value_range = super::value_range(&self.bars)?;
                    return Ok(());
                }
                BarSource::Samples { .. } => {}
            }
        }
        if mode == BarMode::Stacked && chart.bar_input().is_none() {
            for bar in &mut self.bars {
                crate::operation::check()?;
                let base = match bar.baseline {
                    Some(ResolvedBaseline::Numeric { source, .. }) => source,
                    None => 0.0,
                    Some(_) => {
                        return Err(crate::Error::Data(
                            "stacked bars require a numeric baseline".into(),
                        ))
                    }
                };
                let source_start = base + bar.start;
                let source_end = base + bar.end;
                bar.start = if let Some(map) = &map {
                    map.convert(source_start)?
                } else {
                    source_start
                };
                bar.end = if let Some(map) = &map {
                    map.convert(source_end)?
                } else {
                    source_end
                };
                bar.nonzero = bar.end.partial_cmp(&bar.start) != Some(std::cmp::Ordering::Equal);
                if let Some(result) = &mut bar.scientific {
                    result.value = if let Some(map) = &map {
                        map.convert(result.value)?
                    } else {
                        result.value
                    };
                }
            }
            self.value_range = super::value_range(&self.bars)?;
            return Ok(());
        }
        if let Some(range) = &mut self.sample_range {
            if let Some(map) = &map {
                *range = map.convert_interval(*range)?;
            }
        }
        for bar in &mut self.bars {
            crate::operation::check()?;
            let baseline = match bar.baseline {
                Some(ResolvedBaseline::Numeric { target, .. }) => target,
                None => map.as_ref().map_or(0.0, |_| 0.0),
                Some(_) => {
                    return Err(crate::Error::Data(
                        "bar samples require a numeric baseline".into(),
                    ))
                }
            };
            if let Some(map) = &map {
                bar.end = map.convert(bar.end)?;
                if let Some(interval) = &mut bar.interval {
                    *interval = map.convert_interval(*interval)?;
                }
            }
            bar.start = baseline;
            bar.nonzero = bar.end.partial_cmp(&bar.start) != Some(std::cmp::Ordering::Equal);
            if let Some(result) = &mut bar.scientific {
                result.value = bar.end;
            }
        }
        self.value_range = super::value_range(&self.bars)?;
        Ok(())
    }
}
