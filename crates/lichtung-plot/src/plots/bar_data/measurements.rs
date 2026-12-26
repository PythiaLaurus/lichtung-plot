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

fn needs_segment_value(chart: &PlotDescription) -> bool {
    chart.bar_labels_spec().is_some_and(|spec| {
        spec.get_text().is_none() && spec.get_value() == Some(crate::spec::BarLabelValue::Segment)
    })
}

fn convert_segment_delta(
    chart: &PlotDescription,
    value_side: usize,
    raw_delta: f64,
    fallback: f64,
) -> Result<f64> {
    if !needs_segment_value(chart) || !raw_delta.is_finite() {
        return Ok(fallback);
    }
    let source = chart.source_unit(value_side);
    let target = chart.estimate_unit(value_side);
    let (Some(from), Some(to)) = (source, target) else {
        return Ok(fallback);
    };
    if from.same_representation(to) {
        return Ok(raw_delta);
    }
    let (Ok(fd), Ok(td)) = (from.difference(), to.difference()) else {
        return Ok(fallback);
    };
    let Ok(conv) = fd.converter_to(&td) else {
        return Ok(fallback);
    };
    conv.convert(raw_delta)
}

impl PreparedBars {
    #[expect(
        clippy::too_many_lines,
        reason = "estimate, stacked, and sample bar value/segment conversions share one pass"
    )]
    pub(super) fn convert_estimates(
        &mut self,
        chart: &PlotDescription,
        data: crate::data::PlotData<'_, '_>,
        mode: BarMode,
    ) -> Result<()> {
        let value_side = value_axis(chart);
        let map = chart.estimate_converter(value_side)?;
        if let Some(input) = chart.bar_input() {
            match &input.source {
                BarSource::Heights { .. } | BarSource::Spans { .. } => {
                    return Ok(());
                }
                BarSource::Estimates { .. } | BarSource::Intervals { .. } => {
                    for bar in &mut self.bars {
                        crate::operation::check()?;
                        let (base_source, baseline) = match bar.baseline {
                            Some(ResolvedBaseline::Numeric { source, target }) => (source, target),
                            None => (0.0, 0.0),
                            Some(_) => {
                                return Err(crate::Error::Data(
                                    "bar estimates require a numeric baseline".into(),
                                ))
                            }
                        };
                        bar.start = baseline;
                        let fallback = bar.end - bar.start;
                        bar.segment = if let (Some(src_values), Some(row)) = (
                            chart
                                .payload
                                .original_bar_input()
                                .and_then(crate::plots::BarInput::numeric_values),
                            bar.first_row,
                        ) {
                            let val_unit = src_values
                                .get_unit()
                                .or_else(|| chart.source_unit(value_side));
                            let base_unit = chart.source_unit(value_side);
                            let same_source = match (val_unit, base_unit) {
                                (Some(a), Some(b)) => a.same_representation(b),
                                (None, None) => true,
                                _ => false,
                            };
                            let slot = data.row_index(row);
                            if same_source {
                                if let Some(Some(src_end)) = src_values.get(slot) {
                                    convert_segment_delta(
                                        chart,
                                        value_side,
                                        src_end - base_source,
                                        fallback,
                                    )?
                                } else {
                                    fallback
                                }
                            } else {
                                fallback
                            }
                        } else {
                            fallback
                        };
                        bar.nonzero =
                            bar.end.partial_cmp(&bar.start) != Some(std::cmp::Ordering::Equal);
                        if let Some(result) = &mut bar.scientific {
                            result.value = bar.end;
                        }
                    }
                    self.value_range = super::value_range(&self.bars)?;
                    return Ok(());
                }
                BarSource::Samples { .. } | BarSource::Counts { .. } => {}
            }
        }
        if mode == BarMode::Stacked && chart.bar_input().is_none() {
            for bar in &mut self.bars {
                crate::operation::check()?;
                let (base, offset) = match bar.baseline {
                    Some(ResolvedBaseline::Numeric { source, target }) => (source, target),
                    None => (0.0, 0.0),
                    Some(_) => {
                        return Err(crate::Error::Data(
                            "stacked bars require a numeric baseline".into(),
                        ))
                    }
                };
                if chart.stack.normalization != crate::plots::StackNorm::None {
                    // The exact shares already include the display scale.
                    bar.start += offset;
                    bar.end += offset;
                    if !bar.start.is_finite() || !bar.end.is_finite() {
                        return Err(crate::Error::Data("normalized stacked bar cannot represent its endpoints at this baseline".into()));
                    }
                    continue;
                }
                let raw_delta = bar.segment;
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
                bar.segment =
                    convert_segment_delta(chart, value_side, raw_delta, bar.end - bar.start)?;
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
            let (base_source, baseline) = match bar.baseline {
                Some(ResolvedBaseline::Numeric { source, target }) => (source, target),
                None => (0.0, map.as_ref().map_or(0.0, |_| 0.0)),
                Some(_) => {
                    return Err(crate::Error::Data(
                        "bar samples require a numeric baseline".into(),
                    ))
                }
            };
            let source_end = bar.end;
            if let Some(map) = &map {
                bar.end = map.convert(bar.end)?;
                if let Some(interval) = &mut bar.interval {
                    *interval = map.convert_interval(*interval)?;
                }
            }
            bar.start = baseline;
            bar.segment = convert_segment_delta(
                chart,
                value_side,
                source_end - base_source,
                bar.end - bar.start,
            )?;
            bar.nonzero = bar.end.partial_cmp(&bar.start) != Some(std::cmp::Ordering::Equal);
            if let Some(result) = &mut bar.scientific {
                result.value = bar.end;
            }
        }
        self.value_range = super::value_range(&self.bars)?;
        Ok(())
    }
}
