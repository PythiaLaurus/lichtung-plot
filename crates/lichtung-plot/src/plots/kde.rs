//! Shared bandwidth fitting for source-space KDE consumers.
pub(crate) mod grid;
use crate::{
    builder::PlotDescription,
    data::{source::collect_source, GroupDimension},
    stats::{
        distribution, Bandwidth, FitWeights, PopulationKeys, SampleRows, SampleView, WidthRule,
    },
    units::Unit,
    Error, NumericValues, Result,
};

#[derive(Clone, Copy)]
pub(super) struct WidthFit<'a> {
    pub(super) bandwidth: &'a Bandwidth,
    pub(super) weights: Option<&'a NumericValues>,
    pub(super) adjust: f64,
    pub(super) chart: Option<&'a PlotDescription>,
    pub(super) unit: Option<&'a Unit>,
}

impl Default for WidthFit<'_> {
    fn default() -> Self {
        Self {
            bandwidth: &Bandwidth::Scott,
            weights: None,
            adjust: 1.,
            chart: None,
            unit: None,
        }
    }
}

impl<'a> WidthFit<'a> {
    pub(super) fn new(chart: &'a PlotDescription, unit: Option<&'a Unit>) -> Self {
        Self {
            chart: Some(chart),
            unit,
            bandwidth: chart.density_bandwidth_spec(),
            adjust: chart.density_adjust_spec(),
            weights: chart.payload.input.distribution_weights(),
        }
    }
    pub(super) fn axis(chart: &'a PlotDescription, side: usize) -> Self {
        Self::new(
            chart,
            chart.source_unit(chart.payload.axis_order.pair([0, 1])[side]),
        )
    }
    pub(super) fn weight(self, slot: usize) -> crate::Result<Option<f64>> {
        self.weights
            .map(|column| {
                column.get(slot).flatten().ok_or_else(|| {
                    Error::Data(format!("distribution weights: missing mass at slot {slot}").into())
                })
            })
            .transpose()
    }
    fn rule(self, values: &[f64], slots: impl Iterator<Item = usize>) -> Result<WidthRule> {
        let function = match self.bandwidth {
            Bandwidth::Scott => return Ok(WidthRule::Scott),
            Bandwidth::Silverman => return Ok(WidthRule::Silverman),
            Bandwidth::Absolute(h) if h.is_finite() && *h > 0. => {
                return Ok(WidthRule::Absolute(*h))
            }
            Bandwidth::Absolute(h) => {
                return Err(Error::Data(
                    format!("absolute bandwidth must be positive and finite, got {h}").into(),
                ))
            }
            Bandwidth::Function(f) | Bandwidth::FactorFunction(f) => f,
        };
        let slots = collect_source(slots.map(Ok))?;
        let (Some(chart), Some(&first)) = (self.chart, slots.first()) else {
            return Err(Error::Render(
                "density bandwidth callback has no sample".into(),
            ));
        };
        let mut keys = PopulationKeys::new(chart).roles(first)?;
        let categorical = matches!(
            chart.kind(),
            super::PlotKind::Violin | super::PlotKind::Raincloud
        );
        let (category, series) = if categorical {
            keys.retain(|(r, _)| {
                matches!(r, GroupDimension::FacetRow | GroupDimension::FacetColumn)
            });
            (
                chart
                    .automatic_axis_category_values(chart.kind(), true)
                    .and_then(|v| v.key_at(first)),
                chart.legend_group_values().and_then(|v| v.key_at(first)),
            )
        } else {
            (None, None)
        };
        let rows = SampleRows {
            slots: collect_source(slots.iter().map(|&s| Ok(chart.observation_slot(s))))?,
            ids: chart
                .configured_source_rows()?
                .map(|ids| collect_source(slots.iter().map(|&i| Ok(ids.as_slice()[i]))))
                .transpose()?,
            units: None,
            weights: self
                .weights
                .map(|w| w.select(&slots).map(FitWeights::Numeric))
                .transpose()?,
        };
        let view = SampleView {
            position: None,
            values,
            rows: &rows,
            category: category.as_ref(),
            series: series.as_ref(),
            estimate: None,
            dimensions: &keys,
            unit: self.unit,
        };
        let h = function
            .apply(&view)
            .map_err(|e| e.with_prefix(&format!("bandwidth for {keys:?}")))?;
        Ok(if matches!(self.bandwidth, Bandwidth::FactorFunction(_)) {
            WidthRule::Factor(h)
        } else {
            WidthRule::Absolute(h)
        })
    }

    pub(super) fn estimate(
        self,
        values: &[f64],
        weights: Option<&[f64]>,
        slots: impl Iterator<Item = usize>,
    ) -> Result<(Option<f64>, f64)> {
        if !self.adjust.is_finite() || self.adjust <= 0. {
            return Err(Error::Data(
                format!("adjust must be positive and finite, got {}", self.adjust).into(),
            ));
        }
        let rule = self.rule(values, slots)?;
        let (weight_sum, base) = if let Some(weights) = weights {
            let (mass, width) = distribution::mass_bandwidth(values, weights, rule)?;
            (Some(mass), width)
        } else {
            let allow_constant = self.chart.is_some_and(|chart| {
                matches!(
                    chart.kind(),
                    super::PlotKind::Violin | super::PlotKind::Raincloud
                )
            });
            let h = match rule {
                WidthRule::Scott if allow_constant => distribution::kde_bandwidth(values)?,
                WidthRule::Scott => distribution::strict_scott_bandwidth(values)?,
                WidthRule::Silverman => distribution::strict_silverman_bandwidth(values)?,
                WidthRule::Absolute(h) => h,
                WidthRule::Factor(factor) => {
                    distribution::rule_bandwidth(values, "factor", |_| factor, None)?
                }
            };
            (None, h)
        };
        let bandwidth = base * self.adjust;
        if !bandwidth.is_finite() || bandwidth <= 0. {
            return Err(Error::Data(
                "adjusted bandwidth must remain positive and finite".into(),
            ));
        }
        Ok((weight_sum, bandwidth))
    }

    pub(super) fn unweighted(
        self,
        values: &[f64],
        slots: impl Iterator<Item = usize>,
    ) -> Result<f64> {
        self.estimate(values, None, slots).map(|(_, h)| h)
    }
}

// Keep every original member. Only positive-mass observations participate
// in the support, bandwidth and kernel mixture.
pub(super) struct DensitySample {
    pub(super) values: Vec<f64>,
    pub(super) weights: Option<Vec<f64>>,
    pub(super) callback_slots: Vec<usize>,
}

impl DensitySample {
    pub(super) fn new(len: usize, weighted: bool) -> crate::Result<Self> {
        let mut values = Vec::new();
        crate::data::source::reserve_source(&mut values, len)?;
        let mut weights = weighted.then(Vec::new);
        if let Some(w) = &mut weights {
            crate::data::source::reserve_source(w, len)?;
        }
        Ok(Self {
            values,
            weights,
            callback_slots: Vec::new(),
        })
    }

    pub(super) fn include(
        &mut self,
        value: f64,
        slot: usize,
        weight: Option<f64>,
        capture_slot: bool,
    ) -> crate::Result<()> {
        if let Some(w) = weight {
            if w == 0. {
                return Ok(());
            }
            crate::data::source::push_source(self.weights.as_mut().expect("weighted sample"), w)?;
        }
        crate::data::source::push_source(&mut self.values, value)?;
        if capture_slot {
            crate::data::source::push_source(&mut self.callback_slots, slot)?;
        }
        Ok(())
    }
}

pub(super) fn evaluate_fitted(
    kernel: &distribution::Evaluator,
    samples: &[f64],
    grid: &[f64],
    bandwidth: f64,
) -> Result<Vec<f64>> {
    distribution::probability::Distribution::default()
        .evaluate_fitted(samples, grid, bandwidth, kernel)
        .map(|curve| curve.density)
}

pub(super) fn evaluate(
    kernel: &crate::stats::Kernel,
    samples: &[f64],
    grid: &[f64],
    bandwidth: f64,
) -> Result<Vec<f64>> {
    evaluate_fitted(
        &distribution::Evaluator::prepare(kernel)?,
        samples,
        grid,
        bandwidth,
    )
}
