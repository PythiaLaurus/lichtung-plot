//! Actual groups, summaries and observations shared by categorical distributions.

use std::sync::Arc;

use crate::plots::distribution_sample::{DistributionObservation, DistributionSample};
use crate::{
    builder::PlotDescription,
    data::{
        AxisValues, Bounds, DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload,
        DataRole, DataValue, GroupDimension, GroupDimensionRef, GroupKeys, GroupedObservations,
        MemberAddress, RawKey, SourceMembers, SourceRows,
    },
    elements::ElementRef,
    stats::results::ResultDomains,
    NumericValues, Result,
};

pub(crate) fn keys_for_slots(chart: &PlotDescription, slots: &[usize]) -> Result<GroupKeys> {
    let category = chart
        .automatic_axis_category_values(chart.kind(), true)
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

pub(crate) fn sample_value(chart: &PlotDescription, owner: &ElementRef) -> Result<DataValue> {
    crate::data::select_value(
        &chart.primary_layer_data(&owner.declaration()),
        DataRole::Value.into(),
    )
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
    values: &DataValue,
) -> Result<Vec<Option<SourceMembers>>> {
    crate::data::source::collect_source(sample.groups.iter().map(|group| {
        Ok(Some(SourceMembers::from_slots(
            &[values],
            group
                .observations
                .iter()
                .map(|observation| observation.alpha.slot),
        )?))
    }))
}

pub(crate) fn observations<'a>(
    chart: &PlotDescription,
    owner: &ElementRef,
    input: &DataValue,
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
    let mut values = input.numeric()?.select(&slots)?;
    if let Some(unit) = unit {
        values = values.measured_result(
            observations.iter().map(|observation| observation.value),
            unit,
        )?;
    }
    let members = crate::data::source::collect_source(
        slots
            .iter()
            .map(|&slot| Ok(Some(SourceMembers::from_slots(&[input], [slot])?))),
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
