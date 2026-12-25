//! Actual groups, summaries and observations shared by categorical distributions.

use std::sync::Arc;

use crate::plots::distribution_sample::{DistributionObservation, DistributionSample};
use crate::{
    builder::PlotDescription,
    data::{
        AxisValues, Bounds, DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload,
        DataRole, GroupDimension, GroupDimensionRef, GroupKeys, GroupedObservations, MemberAddress,
        RawKey, SourceMembers, SourceRows,
    },
    elements::ElementRef,
    stats::results::ResultDomains,
    NumericValues, Result,
};

pub(crate) fn keys_for_slots(chart: &PlotDescription, slots: &[usize]) -> Result<GroupKeys> {
    let is_x = !(chart.kind() == crate::plots::PlotKind::Violin
        && chart.violin_orientation() == crate::coordinates::Orientation::Horizontal);
    let category = chart
        .automatic_axis_category_values(chart.kind(), is_x)
        .expect("actual distribution category");
    let dimension = category
        .field_key()
        .cloned()
        .unwrap_or_else(|| RawKey::from(category.original_name()));
    let mut dimensions = vec![GroupDimensionRef::Named(dimension)];
    let (position, _) = chart.input_ref().positions().expect("sampled distribution");
    let mut columns = vec![position.values().select_positions(slots)?];
    if let Some(series) = chart.legend_group_values() {
        dimensions.push(GroupDimension::Series.into());
        columns.push(AxisValues::Category(series.select(slots)?));
    }
    if let Some(facet) = chart.facet_spec() {
        for (dimension, field) in [
            (
                GroupDimensionRef::Role(GroupDimension::FacetRow),
                facet.row_values(),
            ),
            (
                GroupDimensionRef::Role(GroupDimension::FacetColumn),
                facet.column_values(),
            ),
        ] {
            if let Some(field) = field {
                dimensions.push(dimension);
                columns.push(AxisValues::Category(field.select(slots)?));
            }
        }
        if let Some(field) = facet.wrap_values() {
            dimensions.push(GroupDimension::FacetColumn.into());
            columns.push(AxisValues::Category(field.select(slots)?));
        }
    }
    GroupKeys::new(dimensions, columns)
}

pub(crate) struct SampleValues {
    pub(crate) values: NumericValues,
    sources: crate::input::samples::SampleSources,
}

pub(crate) fn sample_value(chart: &PlotDescription, owner: &ElementRef) -> Result<SampleValues> {
    let inputs = chart.primary_layer_data(&owner.declaration());
    let values = match chart.input_ref() {
        crate::input::PlotInput::Boxplot {
            value,
            sets: Some(_),
            ..
        }
        | crate::input::PlotInput::Violin {
            value,
            sets: Some(_),
            ..
        } => value.clone(),
        _ => crate::data::select_value(&inputs, DataRole::Value.into())?
            .numeric()?
            .clone(),
    };
    Ok(SampleValues {
        values,
        sources: crate::input::samples::SampleSources::new(&inputs, &[DataRole::Value])?,
    })
}

pub(crate) fn group_slots(sample: &DistributionSample) -> Result<Vec<usize>> {
    crate::data::source::collect_source(sample.groups.iter().map(|group| {
        Ok(group
            .observations
            .first()
            .expect("actual observation group")
            .alpha
            .slot)
    }))
}

pub(crate) fn group_members(
    sample: &DistributionSample,
    values: &SampleValues,
) -> Result<Vec<Option<SourceMembers>>> {
    crate::data::source::collect_source(sample.groups.iter().map(|group| {
        Ok(Some(
            values.sources.members(
                group
                    .observations
                    .iter()
                    .map(|observation| observation.alpha.slot),
            )?,
        ))
    }))
}

pub(crate) fn observations<'a>(
    chart: &PlotDescription,
    owner: &ElementRef,
    input: &SampleValues,
    unit: Option<&crate::units::Unit>,
    observations: impl Iterator<Item = &'a DistributionObservation>,
) -> Result<GroupedObservations> {
    let observations = crate::data::source::collect_source(observations.map(Ok))?;
    let slots = crate::data::source::collect_source(
        observations
            .iter()
            .map(|observation| Ok(observation.alpha.slot)),
    )?;
    let groups = keys_for_slots(chart, &slots)?;
    let mut values = input.values.select(&slots)?;
    if let Some(unit) = unit {
        values = values.measured_result(
            observations.iter().map(|observation| observation.value),
            unit,
        )?;
    }
    let members = crate::data::source::collect_source(
        slots
            .iter()
            .map(|&slot| Ok(Some(input.sources.members([slot])?))),
    )?;
    let source_rows = chart
        .source_row_map()
        .map(|rows| {
            SourceRows::new(
                slots
                    .iter()
                    .map(|&slot| rows.get(slot).expect("actual observation ID")),
            )
        })
        .transpose()?;
    GroupedObservations::from_result(owner, groups, values, source_rows, members)
}

/// Actual box summaries, in their original group identities.
#[derive(Debug, Clone)]
pub struct BoxSummary(Arc<BoxData>);

#[derive(Debug)]
struct BoxData {
    groups: GroupKeys,
    q1: NumericValues,
    median: NumericValues,
    q3: NumericValues,
    low: NumericValues,
    high: NumericValues,
    fences: Option<Bounds>,
    outliers: Option<GroupedObservations>,
    domains: ResultDomains,
}

pub(crate) struct BoxColumns {
    pub(crate) q1: NumericValues,
    pub(crate) median: NumericValues,
    pub(crate) q3: NumericValues,
    pub(crate) low: NumericValues,
    pub(crate) high: NumericValues,
    pub(crate) fences: Option<Bounds>,
}

impl BoxColumns {
    pub(crate) fn measured(mut self, unit: Option<&crate::units::Unit>) -> crate::Result<Self> {
        if let Some(unit) = unit {
            self.q1 = self.q1.unit(unit)?;
            self.median = self.median.unit(unit)?;
            self.q3 = self.q3.unit(unit)?;
            self.low = self.low.unit(unit)?;
            self.high = self.high.unit(unit)?;
            if let Some(fences) = self.fences {
                self.fences = Some(Bounds::new(
                    fences.lower.unit(unit)?,
                    fences.upper.unit(unit)?,
                ));
            }
        }
        Ok(self)
    }
}

impl BoxSummary {
    /// Construct caller-supplied box summaries keyed by one category/position column.
    pub fn new(
        category: impl Into<AxisValues>,
        q1: NumericValues,
        median: NumericValues,
        q3: NumericValues,
        low: NumericValues,
        high: NumericValues,
    ) -> Result<Self> {
        let category = category.into();
        let dim = GroupDimensionRef::Named(RawKey::from(category.name()));
        let groups = GroupKeys::new(vec![dim], vec![category])?;
        Self::from_groups(groups, q1, median, q3, low, high)
    }

    /// Construct caller-supplied box summaries keyed by arbitrary group dimensions.
    pub fn from_groups(
        groups: GroupKeys,
        q1: NumericValues,
        median: NumericValues,
        q3: NumericValues,
        low: NumericValues,
        high: NumericValues,
    ) -> Result<Self> {
        let n = groups.len();
        if n == 0 {
            return Err(crate::Error::Data(
                "box summary requires at least one group".into(),
            ));
        }
        for (name, col) in [
            ("q1", &q1),
            ("median", &median),
            ("q3", &q3),
            ("low", &low),
            ("high", &high),
        ] {
            if col.len() != n {
                return Err(crate::Error::Data(
                    format!(
                        "box summary: {name} length ({}) differs from groups length ({n})",
                        col.len()
                    )
                    .into(),
                ));
            }
        }
        let mut seen = std::collections::HashSet::with_capacity(n);
        for row in 0..n {
            if !seen.insert(groups.keys()[row].clone()) {
                return Err(crate::Error::Data(
                    format!("box summary: duplicate group key at row {row}").into(),
                ));
            }
            let read = |col: &NumericValues, name: &str| -> Result<f64> {
                match col.get(row).flatten() {
                    Some(v) if v.is_finite() => Ok(v),
                    Some(v) => Err(crate::Error::Data(
                        format!("box summary: non-finite {name} value {v} at row {row}").into(),
                    )),
                    None => Err(crate::Error::Data(
                        format!("box summary: missing {name} value at row {row}").into(),
                    )),
                }
            };
            let lo = read(&low, "low")?;
            let q1v = read(&q1, "q1")?;
            let med = read(&median, "median")?;
            let q3v = read(&q3, "q3")?;
            let hi = read(&high, "high")?;
            if !(lo <= q1v && q1v <= med && med <= q3v && q3v <= hi) {
                return Err(crate::Error::Data(
                    format!(
                        "box summary: row {row} must satisfy low <= q1 <= median <= q3 <= high \
                         (got {lo}, {q1v}, {med}, {q3v}, {hi})"
                    )
                    .into(),
                ));
            }
        }
        Ok(Self(crate::data::source::source_arc(BoxData {
            groups,
            q1,
            median,
            q3,
            low,
            high,
            fences: None,
            outliers: None,
            domains: ResultDomains::default(),
        })?))
    }

    /// Attach or replace theoretical fences aligned to this summary's group domain.
    pub fn fences(&self, lower: NumericValues, upper: NumericValues) -> Result<Self> {
        let n = self.0.groups.len();
        if lower.len() != n || upper.len() != n {
            return Err(crate::Error::Data(
                format!(
                    "box summary fences: length ({}, {}) differs from summary groups ({n})",
                    lower.len(),
                    upper.len()
                )
                .into(),
            ));
        }
        for row in 0..n {
            let lo = lower.get(row).flatten().ok_or_else(|| {
                crate::Error::Data(format!("box summary fences: missing lower at row {row}").into())
            })?;
            let hi = upper.get(row).flatten().ok_or_else(|| {
                crate::Error::Data(format!("box summary fences: missing upper at row {row}").into())
            })?;
            if !lo.is_finite() || !hi.is_finite() || lo > hi {
                return Err(crate::Error::Data(
                    format!("box summary fences: invalid bounds ({lo}, {hi}) at row {row}").into(),
                ));
            }
        }
        Ok(Self(crate::data::source::source_arc(BoxData {
            groups: self.0.groups.clone(),
            q1: self.0.q1.clone(),
            median: self.0.median.clone(),
            q3: self.0.q3.clone(),
            low: self.0.low.clone(),
            high: self.0.high.clone(),
            fences: Some(Bounds::new(lower, upper)),
            outliers: self.0.outliers.clone(),
            domains: ResultDomains::default(),
        })?))
    }

    /// Attach or replace independent outlier observations.
    pub fn outliers(&self, keys: GroupKeys, values: NumericValues) -> Result<Self> {
        let obs = GroupedObservations::new(keys, values, None)?;
        Ok(Self(crate::data::source::source_arc(BoxData {
            groups: self.0.groups.clone(),
            q1: self.0.q1.clone(),
            median: self.0.median.clone(),
            q3: self.0.q3.clone(),
            low: self.0.low.clone(),
            high: self.0.high.clone(),
            fences: self.0.fences.clone(),
            outliers: Some(obs),
            domains: ResultDomains::default(),
        })?))
    }

    /// Actual ordered scientific groups.
    pub fn groups(&self) -> &GroupKeys {
        &self.0.groups
    }
    /// Actual category position column of the summary group domain.
    pub fn category(&self) -> &AxisValues {
        &self.0.groups.columns()[0]
    }
    /// Actual lower quartiles.
    pub fn q1(&self) -> &NumericValues {
        &self.0.q1
    }
    /// Actual medians.
    pub fn median(&self) -> &NumericValues {
        &self.0.median
    }
    /// Actual upper quartiles.
    pub fn q3(&self) -> &NumericValues {
        &self.0.q3
    }
    /// Actual low whisker endpoints.
    pub fn low(&self) -> &NumericValues {
        &self.0.low
    }
    /// Actual high whisker endpoints.
    pub fn high(&self) -> &NumericValues {
        &self.0.high
    }
    /// Actual theoretical fences, when the producer computed them.
    pub fn get_fences(&self) -> Option<&Bounds> {
        self.0.fences.as_ref()
    }
    /// Actual identified outlier observations, including a known empty set.
    pub fn get_outliers(&self) -> Option<&GroupedObservations> {
        self.0.outliers.as_ref()
    }
    /// Actual summary and optional observation domains.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }
    /// Read an original relation from a specified result domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }
    /// Read a member when there is one actual domain.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }
    pub(crate) fn result_domains(&self) -> &ResultDomains {
        &self.0.domains
    }

    pub(crate) fn from_result(
        owner: &ElementRef,
        groups: GroupKeys,
        fields: BoxColumns,
        members: Vec<Option<SourceMembers>>,
        outliers: Option<GroupedObservations>,
    ) -> Result<Self> {
        let mut components = groups.components()?;
        for (name, values) in [
            ("q1", &fields.q1),
            ("median", &fields.median),
            ("q3", &fields.q3),
            ("low", &fields.low),
            ("high", &fields.high),
        ] {
            crate::data::source::reserve_source(&mut components, 1)?;
            components.push(DataComponentInfo::scientific(
                name,
                &DataPayload::Numeric(values.clone()),
            )?);
        }
        if let Some(fences) = &fields.fences {
            crate::data::source::reserve_source(&mut components, 2)?;
            components.push(DataComponentInfo::scientific_at(
                vec!["get_fences".into(), "lower".into()],
                &DataPayload::Numeric(fences.lower().clone()),
            )?);
            components.push(DataComponentInfo::scientific_at(
                vec!["get_fences".into(), "upper".into()],
                &DataPayload::Numeric(fences.upper().clone()),
            )?);
        }
        let mut domains = ResultDomains::default();
        let info = DataDomainInfo::bound(
            DataDomainRef::scientific(owner, None),
            groups.len(),
            None,
            components,
        )
        .with_keys(&groups.member_keys()?);
        domains.push_info(info, members)?;
        if let Some(outliers) = &outliers {
            domains.extend(outliers.result_domains())?;
        }
        Ok(Self(crate::data::source::source_arc(BoxData {
            groups,
            q1: fields.q1,
            median: fields.median,
            q3: fields.q3,
            low: fields.low,
            high: fields.high,
            fences: fields.fences,
            outliers,
            domains,
        })?))
    }
}
