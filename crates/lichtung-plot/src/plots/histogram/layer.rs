//! Evaluate a layer against the same learned edges, exact masses, interval
//! membership and rate fields as sample Histogram, with no display geometry.
use super::{
    explicit_edges,
    population::Plan,
    reduce_bins,
    result::{BinTable, Intervals},
    space, BinUnits, HistogramContributions,
};
use crate::{
    data::{group_key::StatisticalGroups, source::collect_source, DataValue},
    elements::{AuthoredLayer, ElementRef},
    stats::{BinSpec, DistributionSource, LayerSample, StatResult},
    units::Unit,
    Error, Result,
};

pub(crate) struct LayerPlan {
    sample: LayerSample,
    plan: Plan,
    mass: Option<Unit>,
}

impl BinSpec {
    pub(crate) fn train(&self, sample: LayerSample, selected: Option<usize>) -> Result<LayerPlan> {
        space::validate_space(
            self.space,
            self.measure,
            &self.bins,
            sample.unit.as_ref(),
            None,
        )?;
        let mass = BinUnits::sample_mass(sample.unit.as_ref(), sample.weights(), self.measure)?;
        let selected = selected.map(|slot| sample.index(slot)).transpose()?;
        let plan = Plan::for_layer(&sample, self, selected)?;
        Ok(LayerPlan { sample, plan, mass })
    }
}

impl LayerPlan {
    pub(crate) fn evaluate(
        &self,
        spec: &BinSpec,
        layer: &AuthoredLayer,
        owner: &ElementRef,
        inputs: &[DataValue],
        slots: &[usize],
    ) -> Result<StatResult> {
        let sample = &self.sample;
        let local = collect_source(slots.iter().map(|&slot| sample.index(slot)))?;
        let population = self.plan.resolve(local[0]);
        let values = collect_source(local.iter().map(|&slot| Ok(sample.values[slot])))?;
        let weights = sample
            .weights()
            .map(|_| {
                collect_source(local.iter().map(|&slot| {
                    sample
                        .weight(slot)?
                        .ok_or_else(|| Error::Render("missing bin mass".into()))
                }))
            })
            .transpose()?;
        let edges = &population.edges.original;
        let super::ReducedBins { mut mass, members } = reduce_bins(
            &values,
            weights.as_deref(),
            edges,
            spec.closure,
            explicit_edges(&spec.bins),
            true,
        )?;
        mass.normalize(Some(population.denominator))?;
        let mut contributions = HistogramContributions {
            mass,
            members: members.expect("bin memberships requested"),
        };
        contributions.restore_slots(slots)?;
        let table = BinTable {
            bins: Intervals::Edges(edges),
            contributions: Some(&contributions),
            supplied_original: None,
            cumulative: spec.cumulative,
            decreasing: false,
            measured_widths: None,
            statistical_edges: population.edges.transformed.as_deref(),
            units: BinUnits {
                position: sample.unit.as_ref(),
                mass: self.mass.as_ref(),
                measure: spec.measure,
                log: population.edges.transformed.is_some(),
            },
        };
        let keys = StatisticalGroups::new(layer.group.as_ref(), layer.hue.as_ref())
            .collective_at(slots[0])?;
        let (result, _) = table.result_bins(None, inputs, &keys, owner)?;
        Ok(result.with_bin_cells())
    }
}
