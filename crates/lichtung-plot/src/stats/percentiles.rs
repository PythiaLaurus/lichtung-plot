//! Grouped sample percentiles in declaration order.

use std::{collections::HashSet, sync::Arc};

use super::{
    ordered::OrderedSample, results::StatDomainInput, FitWeights, PercentileField as P, StatField,
    StatFieldInfo, StatResult,
};
use crate::{
    data::{
        group_key::StatisticalGroups,
        source::{collect_source, push_source, reserve_source},
        AxisValues, DataPayload, DataRole, DataValue, GroupKey, ObservationLocation, RawKey,
        RawKeyValues, SourceMembers,
    },
    elements::{AuthoredLayer, ElementRef},
    operation, Error, NumericValues, Result,
};

/// Upper bound on requested percentiles or equal-count nodes.
pub(crate) const MAX_PERCENTILES: usize = 1_000_000;

/// A validated percentile declaration that retains whether the caller supplied
/// an explicit probability sequence or an equal-distance count.
#[derive(Debug, Clone)]
pub(crate) struct PercentilesSpec {
    declaration: Declaration,
}

#[derive(Debug, Clone)]
enum Declaration {
    At(Arc<[f64]>),
    Count { count: usize, values: Arc<[f64]> },
}

fn validate_value(value: f64) -> Result<()> {
    if !value.is_finite() || !(0.0..=100.0).contains(&value) {
        return Err(Error::Data(
            format!("percentiles must be finite and in [0, 100], got {value}").into(),
        ));
    }
    Ok(())
}

fn value_key(value: f64) -> u64 {
    if value == 0.0 {
        0.0_f64.to_bits()
    } else {
        value.to_bits()
    }
}

impl PercentilesSpec {
    pub(crate) fn at(values: impl IntoIterator<Item = f64>) -> Result<Self> {
        let mut requested = Vec::new();
        let mut seen = HashSet::new();
        for value in values {
            operation::check()?;
            validate_value(value)?;
            if requested.len() >= MAX_PERCENTILES {
                return Err(Error::Data(
                    format!("percentiles accepts at most {MAX_PERCENTILES} distinct values").into(),
                ));
            }
            seen.try_reserve(1)
                .map_err(|error| Error::Render(format!("percentile storage: {error}").into()))?;
            if !seen.insert(value_key(value)) {
                return Err(Error::Data(
                    format!("percentiles must be unique; duplicate {value}").into(),
                ));
            }
            push_source(&mut requested, value)?;
        }
        if requested.is_empty() {
            return Err(Error::Data(
                "percentiles requires at least one probability".into(),
            ));
        }
        Ok(Self {
            declaration: Declaration::At(requested.into()),
        })
    }

    pub(crate) fn count(count: usize) -> Result<Self> {
        if !(2..=MAX_PERCENTILES).contains(&count) {
            return Err(Error::Data(
                format!("percentile count must be between 2 and {MAX_PERCENTILES}, got {count}")
                    .into(),
            ));
        }
        let denominator = count - 1;
        let mut values = Vec::new();
        reserve_source(&mut values, count)?;
        for index in 0..count {
            operation::check()?;
            let value = crate::numeric::binary::affine(0.0, 100.0, index, denominator)?;
            validate_value(value)?;
            values.push(value);
        }
        Ok(Self {
            declaration: Declaration::Count {
                count,
                values: values.into(),
            },
        })
    }

    pub(super) fn at_values(&self) -> Option<&[f64]> {
        match &self.declaration {
            Declaration::At(values) => Some(values),
            Declaration::Count { .. } => None,
        }
    }

    pub(super) fn count_value(&self) -> Option<usize> {
        match &self.declaration {
            Declaration::Count { count, .. } => Some(*count),
            Declaration::At(_) => None,
        }
    }

    pub(super) fn values(&self) -> &[f64] {
        match &self.declaration {
            Declaration::At(values) | Declaration::Count { values, .. } => values,
        }
    }

    pub(crate) fn coordinate(role: DataRole) -> Option<StatField> {
        match role {
            DataRole::X => Some(P::Percentile.into()),
            DataRole::Y => Some(P::Y.into()),
            _ => None,
        }
    }

    pub(super) fn outputs(layer: Option<&AuthoredLayer>) -> Arc<[StatFieldInfo<()>]> {
        let unit = layer
            .and_then(|layer| layer.y.as_ref()?.as_numeric())
            .and_then(NumericValues::get_unit);
        let mut fields = Vec::new();
        fields.push(StatFieldInfo::builtin(
            P::Percentile.into(),
            crate::data::DataValueType::Numeric,
            None,
        ));
        fields.push(StatFieldInfo::builtin(
            P::Y.into(),
            crate::data::DataValueType::Numeric,
            unit,
        ));
        if let Some(layer) = layer {
            for (column, field) in [(&layer.group, P::Group), (&layer.hue, P::Hue)] {
                if let Some(column) = column {
                    fields.push(super::axis::declaration(
                        field.into(),
                        Some(&AxisValues::Category(column.clone())),
                    ));
                }
            }
        }
        for field in &mut fields {
            field.percentile_cell();
        }
        fields.into()
    }

    pub(super) fn validate(layer: &AuthoredLayer) -> Result<()> {
        if layer.y.as_ref().and_then(AxisValues::as_numeric).is_none() {
            return Err(Error::Data(
                "percentiles requires a numeric y observation column".into(),
            ));
        }
        if layer.compare_key.is_some() {
            return Err(Error::Data("compare_key requires unique_rows".into()));
        }
        if layer.sampling_units.is_some() {
            return Err(Error::Data(
                "percentiles does not support sampling_units".into(),
            ));
        }
        if layer
            .weights
            .as_ref()
            .and_then(FitWeights::get_numeric)
            .and_then(NumericValues::get_unit)
            .is_some()
        {
            return Err(Error::Data(
                "percentiles weights must be dimensionless".into(),
            ));
        }
        Ok(())
    }
}

pub(super) struct Group<'a> {
    pub(super) layer: &'a AuthoredLayer,
    pub(super) owner: &'a ElementRef,
    pub(super) sources: &'a [DataValue],
    pub(super) slots: &'a [usize],
    pub(super) key: Option<&'a GroupKey>,
}

impl Group<'_> {
    fn location(&self, y: &NumericValues, slot: usize) -> ObservationLocation {
        ObservationLocation::new(
            y.row_slot(slot).unwrap_or(slot),
            self.layer
                .source_rows
                .as_ref()
                .and_then(|rows| rows.get(slot)),
        )
    }

    fn selected_weights(&self, y: &NumericValues) -> Result<Option<FitWeights>> {
        let Some(weights) = self.layer.weights.as_ref() else {
            return Ok(None);
        };
        let selected = weights.select(self.slots)?;
        for (index, &slot) in self.slots.iter().enumerate() {
            operation::check()?;
            if !selected.is_nonnegative_finite(index) {
                return Err(Error::Data(
                    format!(
                        "percentiles: weights must be finite and nonnegative at {}",
                        self.location(y, slot)
                    )
                    .into(),
                ));
            }
        }
        Ok(Some(selected))
    }

    pub(super) fn compute(&self, spec: &PercentilesSpec) -> Result<StatResult> {
        let y = self
            .layer
            .y
            .as_ref()
            .and_then(AxisValues::as_numeric)
            .expect("validated percentile response");
        let mut values = Vec::new();
        reserve_source(&mut values, self.slots.len())?;
        for &slot in self.slots {
            operation::check()?;
            let value = y
                .get(slot)
                .flatten()
                .filter(|value| value.is_finite())
                .ok_or_else(|| {
                    Error::Data(
                        format!(
                            "percentiles: y must be finite at {}",
                            self.location(y, slot)
                        )
                        .into(),
                    )
                })?;
            push_source(&mut values, value)?;
        }
        let selected_weights = self.selected_weights(y)?;
        let requested = spec.values();
        let quantiles = ordered_percentiles(&values, selected_weights.as_ref(), spec)?;

        // Every requested percentile belongs to the same actual sample. Only
        // the response and bound weights contribute members; display columns
        // and unrelated bindings never enter the relation.
        let sources = collect_source(
            self.sources
                .iter()
                .filter(|value| {
                    matches!(value.info().role(), Some(DataRole::Y | DataRole::Weights))
                })
                .map(Ok),
        )?;
        let full_members = SourceMembers::from_slots(&sources, self.slots.iter().copied())?;
        let members = collect_source((0..requested.len()).map(|_| Ok(Some(full_members.clone()))))?;

        let groups = StatisticalGroups::new(self.layer.group.as_ref(), self.layer.hue.as_ref());
        let keys = groups.collective_at(self.slots[0])?;
        let mut columns = Vec::new();
        reserve_source(
            &mut columns,
            2 + usize::from(keys.group.is_some()) + usize::from(keys.hue.is_some()),
        )?;
        let percentiles = super::results::numeric_column("percentile", requested.iter().copied())?;
        columns.push((P::Percentile.into(), DataPayload::Numeric(percentiles)));
        let mut measured = super::results::numeric_column("y", quantiles.into_iter())?;
        if let Some(unit) = y.get_unit() {
            measured = measured.unit(unit)?;
        }
        columns.push((P::Y.into(), DataPayload::Numeric(measured)));
        for (field, level) in [(P::Group, keys.group.as_ref()), (P::Hue, keys.hue.as_ref())] {
            if let Some(level) = level {
                columns.push((field.into(), level.column(requested.len())?));
            }
        }
        let keys = RawKeyValues::new("percentile", requested.iter().copied().map(RawKey::Float))?;
        Ok(StatResult::from_domains(
            self.owner,
            [StatDomainInput {
                columns,
                members,
                group: self.key.cloned(),
                keys: Some(keys),
                rows: None,
            }],
        )?
        .with_percentile_cells())
    }
}

fn ordered_percentiles(
    values: &[f64],
    weights: Option<&FitWeights>,
    spec: &PercentilesSpec,
) -> Result<Vec<f64>> {
    // One ordered sample serves every requested percentile for this group.
    let sample = OrderedSample::new(values, weights)?;
    let mut quantiles = Vec::new();
    reserve_source(&mut quantiles, spec.values().len())?;
    let mut push = |percentile: f64, value: f64| -> Result<()> {
        if !value.is_finite() {
            return Err(Error::Data(
                format!("percentiles: percentile {percentile} is not finite").into(),
            ));
        }
        push_source(&mut quantiles, value)
    };
    match &spec.declaration {
        Declaration::At(requested) => {
            for &percentile in requested.iter() {
                operation::check()?;
                let value = sample.percentile(percentile)?;
                push(percentile, value)?;
            }
        }
        Declaration::Count { count, values } => {
            for (index, &percentile) in values.iter().enumerate() {
                operation::check()?;
                let value = sample.percentile_count(index, *count)?;
                push(percentile, value)?;
            }
        }
    }
    Ok(quantiles)
}
