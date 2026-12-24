//! Reuse the standalone estimator and its independent mass and coordinate
//! populations. Only the layer's x and weight bindings identify observations.
use super::{grid_coordinates, DensityPolicy, DensitySample, Plan, WidthFit};
use crate::{
    data::{
        group_key::StatisticalGroups, source::collect_source, DataRole, DataValue, SourceMembers,
    },
    elements::{AuthoredLayer, ElementRef},
    stats::{results::numeric_column, DensitySpec, DistributionSource, LayerSample, StatResult},
    units::Unit,
    Error, Result,
};

pub(crate) struct LayerPlan {
    sample: LayerSample,
    plan: Plan,
    inverse: Option<Unit>,
}

impl DensitySpec {
    fn policy<'a>(&'a self, sample: &'a LayerSample) -> DensityPolicy<'a> {
        DensityPolicy {
            fit: WidthFit {
                bandwidth: &self.bandwidth,
                adjust: self.adjust,
                unit: sample.unit.as_ref(),
                source: Some(sample),
                categorical: None,
            },
            domain: self.domain,
            kernel: &self.kernel,
            ..DensityPolicy::default()
        }
    }

    pub(crate) fn train(&self, sample: LayerSample, selected: Option<usize>) -> Result<LayerPlan> {
        if sample.weights().is_some_and(|v| v.get_unit().is_some()) {
            return Err(Error::Data("density weights must be dimensionless".into()));
        }
        let inverse = sample
            .unit
            .as_ref()
            .map(|u| u.difference()?.pow(-1))
            .transpose()?;
        let selected = selected.map(|slot| sample.index(slot)).transpose()?;
        let grid = self
            .grid
            .as_ref()
            .map(|g| grid_coordinates(g, sample.unit.as_ref(), self.domain))
            .transpose()?;
        let policy = DensityPolicy {
            grid: grid.as_deref(),
            ..self.policy(&sample)
        };
        let plan = Plan::from_samples(
            &sample.values,
            &self.scope,
            &self.normalization,
            policy,
            selected,
        )?;
        Ok(LayerPlan {
            sample,
            plan,
            inverse,
        })
    }
}

impl LayerPlan {
    pub(crate) fn evaluate(
        &self,
        spec: &DensitySpec,
        layer: &AuthoredLayer,
        owner: &ElementRef,
        inputs: &[DataValue],
        slots: &[usize],
    ) -> Result<StatResult> {
        use crate::plots::distribution_units::measured;
        let policy = DensityPolicy {
            plan: Some(&self.plan),
            ..spec.policy(&self.sample)
        };
        let first = self.sample.index(slots[0])?;
        let mut sample = DensitySample::new(slots.len(), policy.fit.weighted())?;
        for &original in slots {
            crate::operation::check()?;
            let slot = self.sample.index(original)?;
            sample.include(
                self.sample.values[slot],
                slot,
                policy.fit.weight(slot)?,
                false,
            )?;
        }
        let groups = StatisticalGroups::new(layer.group.as_ref(), layer.hue.as_ref());
        let keys = groups.collective_at(slots[0])?;
        let nodes = sample.nodes(first, || format!("group {:?}", keys.key()), policy)?;
        let sources = collect_source(
            inputs
                .iter()
                .filter(|v| matches!(v.info().role(), Some(DataRole::X | DataRole::Weights)))
                .map(Ok),
        )?;
        let members = SourceMembers::from_slots(&sources, slots.iter().copied())?;
        let x = measured(
            numeric_column(&self.sample.name, nodes.grid.into_iter())?,
            self.sample.unit.as_ref(),
        )?;
        let density = measured(
            numeric_column("density", nodes.densities.into_iter())?,
            self.inverse.as_ref(),
        )?;
        let cumulative = nodes
            .cumulative
            .map(|v| numeric_column("cumulative", v.into_iter())?.unit(Unit::parse("1")?))
            .transpose()?;
        super::result::density_fields(owner, &keys, &members, x, density, cumulative)
    }
}
