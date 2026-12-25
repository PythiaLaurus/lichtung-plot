//! Independent sample vectors retain their own units and address spaces.
//! Only the working population is joined in declaration order.

use super::{HistogramInput, HistogramSource, PlotInput, Positions};
use crate::{
    data::{
        source::{collect_source, push_source, reserve_source},
        AxisValues, DataDomainInfo, DataRole, DataValue, RawKey, RawKeyValues, SourceMembers,
    },
    CategoryValues, Error, NumericValues, Result,
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub(crate) struct SampleSet {
    pub(crate) key: RawKey,
    pub(crate) values: NumericValues,
    pub(crate) weights: Option<NumericValues>,
}

pub(crate) type Sets = Arc<[SampleSet]>;

fn population<K: Into<RawKey>>(
    samples: impl IntoIterator<Item = (K, NumericValues)>,
    name: &str,
) -> Result<(Sets, CategoryValues, NumericValues)> {
    let sets = collect_source(samples.into_iter().map(|(key, values)| {
        Ok(SampleSet {
            key: key.into(),
            values,
            weights: None,
        })
    }))?;
    if sets.is_empty() {
        return Err(Error::Data(
            "sample_sets requires at least one group".into(),
        ));
    }
    let mut seen = HashSet::new();
    seen.try_reserve(sets.len())
        .map_err(|e| Error::Data(format!("sample_sets: {e}").into()))?;
    let mut labels = Vec::new();
    for set in &sets {
        if !seen.insert(&set.key) || set.values.is_empty() {
            return Err(Error::Data(
                format!(
                    "sample_sets group {:?}: expected a unique key and nonempty samples",
                    set.key
                )
                .into(),
            ));
        }
        reserve_source(&mut labels, set.values.len())?;
        for _ in 0..set.values.len() {
            crate::operation::check()?;
            labels.push(set.key.clone());
        }
    }
    let groups = RawKeyValues::new(name, labels)?.to_categories()?;
    let joined = super::series::join_numeric(sets.iter().map(|s| (&s.key, &s.values)), "samples")?;
    Ok((Arc::from(sets), groups, joined))
}

impl HistogramInput {
    pub(super) fn independent(&self) -> Option<&(Sets, Arc<CategoryValues>)> {
        match &self.source {
            HistogramSource::Samples { sets, .. } => sets.as_ref(),
            HistogramSource::Geometry(_) => None,
        }
    }

    /// Train histogram populations from independent, keyed sample vectors.
    pub fn sample_sets<K: Into<RawKey>>(
        samples: impl IntoIterator<Item = (K, NumericValues)>,
    ) -> Result<Self> {
        let (sets, group, values) = population(samples, "group")?;
        Ok(Self {
            source: HistogramSource::Samples {
                values,
                weights: None,
                sets: Some((sets, crate::data::source::source_arc(group)?)),
            },
        })
    }

    /// Bind a separate mass vector to each sample set by its original key.
    /// The order of the weight vectors is immaterial.
    pub fn sample_weights<K: Into<RawKey>>(
        mut self,
        weights: impl IntoIterator<Item = (K, NumericValues)>,
    ) -> Result<Self> {
        self.bind_sample_weights(weights)?;
        Ok(self)
    }

    pub(crate) fn bind_sample_weights<K: Into<RawKey>>(
        &mut self,
        weights: impl IntoIterator<Item = (K, NumericValues)>,
    ) -> Result<()> {
        let HistogramSource::Samples {
            sets: Some((sets, _)),
            weights: joined,
            ..
        } = &mut self.source
        else {
            return Err(Error::Data(
                "sample_weights requires histogram sample_sets".into(),
            ));
        };
        let mut by_key = HashMap::new();
        by_key
            .try_reserve(sets.len())
            .map_err(|e| Error::Data(format!("sample_weights: {e}").into()))?;
        for (key, w) in weights {
            crate::operation::check()?;
            let key = key.into();
            if by_key.insert(key.clone(), w).is_some() {
                return Err(Error::Data(
                    format!("sample_weights: duplicate group {key:?}").into(),
                ));
            }
            if by_key.len() > sets.len() {
                return Err(Error::Data(
                    "sample_weights: more groups than sample sets".into(),
                ));
            }
        }
        let updated = collect_source(sets.iter().map(|set| {
            let key = &set.key;
            let w = by_key.remove(key).ok_or_else(|| {
                Error::Data(format!("sample_weights: missing group {key:?}").into())
            })?;
            if w.len() != set.values.len() {
                return Err(Error::Data(
                    format!(
                        "sample_weights group {key:?}: expected {} weights, got {}",
                        set.values.len(),
                        w.len()
                    )
                    .into(),
                ));
            }
            validate_weights(&w, set.values.len(), None).map_err(|e| match e {
                Error::Data(m) => Error::Data(format!("sample_weights group {key:?}: {m}").into()),
                other => other,
            })?;
            Ok(SampleSet {
                weights: Some(w),
                ..set.clone()
            })
        }))?;
        let combined = super::series::join_numeric(
            updated
                .iter()
                .map(|s| (&s.key, s.weights.as_ref().expect("validated weight"))),
            "weights",
        )?;
        *sets = updated.into();
        *joined = Some(combined);
        Ok(())
    }
}

pub(super) fn validate_weights(
    column: &NumericValues,
    n: usize,
    rows: Option<&crate::data::SourceRows>,
) -> Result<()> {
    if column
        .get_unit()
        .is_some_and(|u| u.is_log_position() || u.may_be_temperature_point())
    {
        return Err(Error::Data(
            "histogram: weights must have additive units".into(),
        ));
    }
    crate::stats::FitWeights::Numeric(column.clone()).validate_rows(
        crate::stats::WeightKind::Case,
        n,
        rows,
    )
}

impl PlotInput {
    pub(crate) fn distribution_sets<K: Into<RawKey>>(
        samples: impl IntoIterator<Item = (K, NumericValues)>,
        kind: crate::plots::PlotKind,
    ) -> Result<Self> {
        let (sets, labels, value) = population(samples, "category")?;
        let category = Positions::new(AxisValues::Category(labels));
        let sets = Some(sets);
        match kind {
            crate::plots::PlotKind::Boxplot => Ok(Self::Boxplot {
                category,
                value,
                sets,
            }),
            crate::plots::PlotKind::Violin => Ok(Self::Violin {
                category,
                value,
                sets,
            }),
            _ => unreachable!("categorical sample sets"),
        }
    }
    pub(crate) fn sample_sets(&self) -> Option<&[SampleSet]> {
        match self {
            Self::Histogram { input } => input.independent().map(|(sets, _)| sets.as_ref()),
            Self::Boxplot {
                sets: Some(sets), ..
            }
            | Self::Violin {
                sets: Some(sets), ..
            } => Some(sets),
            _ => None,
        }
    }
}

/// Resolve working slots to the declared vector and its local row. A group
/// partition (including a hue or facet subset) may never span sample sets.
#[derive(Debug)]
pub(crate) struct SampleSources {
    groups: Vec<(usize, Vec<DataDomainInfo>)>,
}
impl SampleSources {
    pub(crate) fn for_picking(
        context: &crate::spec::PlotMeasureContext<'_, '_>,
    ) -> Result<Option<Self>> {
        let registered = context.registered;
        let chart = registered.source;
        if context.operation.pick_collector.is_none()
            || !chart.primary_present_spec()
            || (chart.input_ref().sample_sets().is_none()
                && !matches!(
                    chart.input_ref(),
                    crate::input::PlotInput::Boxplot { .. }
                        | crate::input::PlotInput::Boxenplot { .. }
                        | crate::input::PlotInput::Violin { .. }
                        | crate::input::PlotInput::Ridgeline { .. }
                ))
        {
            return Ok(None);
        }
        let owner =
            crate::orchestrator::science::primary(registered, &registered.scope.panel_path())?;
        let inputs = chart.primary_layer_data(&owner.declaration());
        Self::new(
            &inputs,
            &[DataRole::Value, DataRole::Samples, DataRole::Weights],
        )
        .map(Some)
    }

    pub(crate) fn shared(
        &self,
        slots: impl IntoIterator<Item = usize, IntoIter: Clone>,
    ) -> Result<Arc<SourceMembers>> {
        crate::data::source::source_arc(self.members(slots)?)
    }

    pub(crate) fn new(inputs: &[DataValue], roles: &[DataRole]) -> Result<Self> {
        let mut groups: Vec<(usize, Vec<DataDomainInfo>)> = Vec::new();
        for input in inputs
            .iter()
            .filter(|v| v.info().role().is_some_and(|r| roles.contains(&r)))
        {
            let [domain] = input.info().domains() else {
                return Err(Error::Render(
                    "sample input requires one observation domain".into(),
                ));
            };
            if let Some((_, domains)) = groups.last_mut() {
                if domains[0].reference().group_key() == domain.reference().group_key() {
                    push_source(domains, domain.clone())?;
                    continue;
                }
            }
            let offset = groups
                .last()
                .map_or(0, |(start, cols)| start + cols[0].shape()[0]);
            push_source(&mut groups, (offset, vec![domain.clone()]))?;
        }
        Ok(Self { groups })
    }

    pub(crate) fn members(
        &self,
        slots: impl IntoIterator<Item = usize, IntoIter: Clone>,
    ) -> Result<SourceMembers> {
        let mut slots = slots.into_iter().peekable();
        let Some(&first) = slots.peek() else {
            return SourceMembers::from_domains(&[], []);
        };
        let Some(i) = self
            .groups
            .partition_point(|(start, _)| *start <= first)
            .checked_sub(1)
        else {
            return Err(Error::Render("missing sample domain".into()));
        };
        let (start, columns) = &self.groups[i];
        let domains = collect_source(columns.iter().map(Ok))?;
        let end = *start + columns[0].shape()[0];
        for slot in slots.clone() {
            crate::operation::check()?;
            if !(*start..end).contains(&slot) {
                return Err(Error::Render(
                    "observation crosses independent sample groups".into(),
                ));
            }
        }
        let local = slots.map(|slot| slot - start);
        SourceMembers::from_domains(&domains, local)
    }
}
