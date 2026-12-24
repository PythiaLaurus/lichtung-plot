//! A grouped summary produces one estimate per observed x and, optionally,
//! independent intervals at each requested probability mass.
use super::{
    cell::FacetIdentity, DisplayInterval, FitWeights, IntervalField as I, StatField, StatFieldInfo,
    StatResult, Summary, SummaryField as S,
};
use crate::{
    data::{
        source::collect_source, AxisValues, DataRole, DataValue, DataValueType as Type,
        GroupDimension, GroupKey, RawKey,
    },
    elements::{AuthoredLayer, ElementRef},
    units::Unit,
    Error, NumericValues, Result,
};
use std::sync::Arc;

mod sample;
mod table;

#[derive(Clone, Debug, Default)]
pub(crate) struct SummarySpec {
    pub(crate) statistic: Summary,
    pub(crate) interval: DisplayInterval,
    pub(crate) omit_null: bool,
    pub(crate) output_unit: Option<Unit>,
}

#[derive(Clone, Copy)]
pub(crate) struct SummaryInput<'a> {
    pub(crate) x: Option<&'a AxisValues>,
    pub(crate) y: Option<&'a NumericValues>,
    pub(crate) group: Option<&'a crate::CategoryValues>,
    pub(crate) hue: Option<&'a crate::CategoryValues>,
    pub(crate) weights: Option<&'a FitWeights>,
    pub(crate) sampling_units: Option<&'a crate::CategoryValues>,
    pub(crate) source_rows: Option<&'a crate::data::SourceRows>,
}

impl<'a> SummaryInput<'a> {
    pub(crate) fn from_layer(layer: &'a AuthoredLayer) -> Self {
        Self {
            x: layer.x.as_ref(),
            y: layer.y.as_ref().and_then(AxisValues::as_numeric),
            group: layer.group.as_ref(),
            hue: layer.hue.as_ref(),
            weights: layer.weights.as_ref(),
            sampling_units: layer.sampling_units.as_ref(),
            source_rows: layer.source_rows.as_ref(),
        }
    }
}

impl SummarySpec {
    pub(crate) fn single_interval(&self) -> bool {
        !matches!(
            self.interval,
            DisplayInterval::None | DisplayInterval::Levels(_)
        )
    }

    pub(crate) fn local(&self) -> bool {
        matches!(self.statistic, Summary::Function(_))
            || matches!(self.interval, DisplayInterval::Function(_))
    }

    pub(crate) fn unit<'a>(&'a self, y: Option<&'a NumericValues>) -> Option<&'a Unit> {
        if matches!(self.statistic, Summary::Function(_)) {
            self.output_unit.as_ref()
        } else {
            y.and_then(NumericValues::get_unit)
        }
    }

    pub(super) fn outputs(&self, layer: Option<&AuthoredLayer>) -> Arc<[StatFieldInfo<()>]> {
        let mut fields = Vec::new();
        let unit = self.unit(layer.and_then(|l| l.y.as_ref()?.as_numeric()));
        let x = layer.and_then(|l| l.x.as_ref());
        let keys = |fields: &mut Vec<_>, [fx, group, hue]: [StatField; 3]| {
            fields.push(crate::stats::axis::declaration(fx, x));
            if let Some(layer) = layer {
                for (key, field) in [(&layer.group, group), (&layer.hue, hue)] {
                    if let Some(key) = key {
                        fields.push(crate::stats::axis::declaration(
                            field,
                            Some(&AxisValues::Category(key.clone())),
                        ));
                    }
                }
            }
        };
        keys(&mut fields, [S::X.into(), S::Group.into(), S::Hue.into()]);
        fields.push(StatFieldInfo::builtin(
            S::Estimate.into(),
            Type::Numeric,
            unit,
        ));
        if self.single_interval() {
            for f in [S::Lower, S::Upper] {
                fields.push(StatFieldInfo::builtin(f.into(), Type::Numeric, unit));
            }
        }
        fields.push(StatFieldInfo::builtin(S::N.into(), Type::Integer, None));
        if let Some(weights) = layer.and_then(|l| l.weights.as_ref()) {
            let ty = match weights {
                FitWeights::Frequency(_) => Type::Integer,
                FitWeights::Numeric(_) => Type::Numeric,
            };
            fields.push(StatFieldInfo::builtin(S::WeightSum.into(), ty, None));
        }
        if matches!(self.interval, DisplayInterval::Levels(_)) {
            keys(&mut fields, [I::X.into(), I::Group.into(), I::Hue.into()]);
            fields.push(StatFieldInfo::builtin(I::Level.into(), Type::Numeric, None));
            for f in [I::Lower, I::Upper] {
                fields.push(StatFieldInfo::builtin(f.into(), Type::Numeric, unit));
            }
        }
        for field in &mut fields {
            field.summary_cell();
        }
        fields.into()
    }

    pub(super) fn coordinate(&self, role: DataRole) -> Option<StatField> {
        match role {
            DataRole::X => Some(S::X.into()),
            DataRole::Y => Some(S::Estimate.into()),
            DataRole::Lower if self.single_interval() => Some(S::Lower.into()),
            DataRole::Upper if self.single_interval() => Some(S::Upper.into()),
            _ => None,
        }
    }

    pub(super) fn validate(&self, layer: &AuthoredLayer) -> Result<()> {
        if layer.compare_key.is_some() {
            return Err(Error::Data("compare_key requires unique_rows".into()));
        }
        self.validate_input(&SummaryInput::from_layer(layer))
    }

    pub(crate) fn validate_input(&self, input: &SummaryInput<'_>) -> Result<()> {
        let Some(y) = input.y else {
            return Err(Error::Data("summary requires a numeric y response".into()));
        };
        if input.x.is_none() {
            return Err(Error::Data("summary requires x positions".into()));
        }
        if matches!(self.statistic, Summary::Sum) && y.get_unit().is_some_and(|u| !u.is_additive())
        {
            return Err(Error::Data("a sum requires additive observations".into()));
        }
        if matches!(self.statistic, Summary::Function(_))
            && matches!(
                self.interval,
                DisplayInterval::SD(_)
                    | DisplayInterval::Percentile(..)
                    | DisplayInterval::Levels(_)
            )
            && match (y.get_unit(), self.output_unit.as_ref()) {
                (Some(u), Some(t)) => !u.accepts_declaration(t),
                (None, None) => false,
                _ => true,
            }
        {
            return Err(Error::Data(
                "observation intervals require a custom estimate declared in the sample unit"
                    .into(),
            ));
        }
        if input
            .weights
            .and_then(FitWeights::get_numeric)
            .is_some_and(|w| w.get_unit().is_some())
        {
            return Err(Error::Data("summary weights must be dimensionless".into()));
        }
        if matches!(input.weights, Some(FitWeights::Numeric(_)))
            && matches!(
                self.interval,
                DisplayInterval::SD(_) | DisplayInterval::SE(_)
            )
        {
            return Err(Error::Data("case weights have no sample degrees of freedom; choose frequency weights or a resampling interval".into()));
        }
        self.interval.policy(&self.statistic)?;
        Ok(())
    }
}

pub(crate) struct Group<'a> {
    pub(crate) input: SummaryInput<'a>,
    pub(crate) owner: &'a ElementRef,
    pub(crate) inputs: &'a [DataValue],
    pub(crate) slots: &'a [usize],
    pub(crate) key: Option<&'a GroupKey>,
    pub(crate) facet: Option<(&'a crate::layout::FacetCell, &'a crate::layout::FacetSpec)>,
}

impl Group<'_> {
    fn dimensions(&self) -> Result<(FacetIdentity, Vec<(GroupDimension, RawKey)>)> {
        let mut facets = Vec::new();
        let mut dimensions = Vec::new();
        if let Some((cell, spec)) = self.facet {
            let mut sides = cell.raw_keys();
            for (column, role) in [
                (spec.row_values(), GroupDimension::FacetRow),
                (
                    spec.column_values().or_else(|| spec.wrap_values()),
                    GroupDimension::FacetColumn,
                ),
            ] {
                if let Some(column) = column {
                    let key = sides.next().ok_or_else(|| {
                        Error::Data("summary needs the original facet key".into())
                    })?;
                    facets.push((column.original_field(), key.clone()));
                    dimensions.push((role, key.clone()));
                }
            }
        }
        for (column, role) in [
            (self.input.group, GroupDimension::Group),
            (self.input.hue, GroupDimension::Hue),
        ] {
            if let Some(column) = column {
                let key = column
                    .key_at(self.slots[0])
                    .ok_or_else(|| Error::Data("summary needs the original group key".into()))?;
                dimensions.push((role, key));
            }
        }
        Ok((FacetIdentity(facets), dimensions))
    }

    pub(crate) fn compute(&self, spec: &SummarySpec) -> Result<StatResult> {
        let x = self.input.x.expect("validated summary position");
        let y = self.input.y.expect("validated summary response");
        let policy = spec.interval.policy(&spec.statistic)?;
        let cells = self.partition(spec, x, y)?;
        let sources = collect_source(self.inputs.iter().map(Ok))?;
        let (facets, dimensions) = self.dimensions()?;
        let key = self.key.map(|k| RawKey::Tuple(k.keys().to_vec()));
        let reduction = sample::Reduction {
            spec,
            policy: &policy,
            y,
            dimensions: &dimensions,
            facets: &facets,
            key: key.as_ref(),
            sources: &sources,
        };
        let estimates = collect_source(cells.iter().map(|cell| self.estimate(&reduction, cell)))?;
        self.result(spec, x, &cells, &estimates, spec.unit(Some(y)))
    }
}
