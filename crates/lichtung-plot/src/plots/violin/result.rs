//! Actual probability density and separate display widths of each prepared group.

use crate::plots::distribution_units::measured;
use std::sync::Arc;

use crate::{
    builder::PlotDescription,
    data::{
        Bounds, DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, ExactInteger,
        GroupKeys, GroupedObservations, IntegerValues, MemberAddress, PlotData, SourceMembers,
    },
    elements::ElementRef,
    plots::categorical_distribution::result::{
        group_members, group_slots, keys_for_slots, observations, sample_value, BoxColumns,
        BoxSummary,
    },
    stats::results::{numeric_column, ResultDomains},
    NumericValues, Result,
};

/// Exact sample counts in the actual group domain of a density profile.
#[derive(Debug, Clone)]
pub struct ProfileCounts(Arc<CountsData>);

#[derive(Debug)]
struct CountsData {
    groups: GroupKeys,
    counts: IntegerValues,
    domains: ResultDomains,
}

impl ProfileCounts {
    /// Original grouping keys, one per count.
    pub fn groups(&self) -> &GroupKeys {
        &self.0.groups
    }
    /// Observations admitted to density estimation, not the number of evaluated nodes.
    pub fn counts(&self) -> &IntegerValues {
        &self.0.counts
    }
    /// The actual group count domain.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }
    /// Original group membership.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }
    /// Original group membership in the specified domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }

    fn from_result(
        owner: &ElementRef,
        groups: GroupKeys,
        counts: IntegerValues,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<Self> {
        let mut components = groups.components()?;
        crate::data::source::reserve_source(&mut components, 1)?;
        components.push(DataComponentInfo::scientific(
            "counts",
            &DataPayload::Integer(counts.clone()),
        )?);
        let info = DataDomainInfo::bound(
            DataDomainRef::scientific(owner, None),
            groups.len(),
            None,
            components,
        )
        .with_keys(&groups.member_keys()?);
        let mut domains = ResultDomains::default();
        domains.push_info(info, members)?;
        Ok(Self(crate::data::source::source_arc(CountsData {
            groups,
            counts,
            domains,
        })?))
    }
}

/// Evaluated scientific density profiles and the independent real observations
/// and summaries used by the categorical distribution renderer.
#[derive(Debug, Clone)]
pub struct DensityProfiles(Arc<ProfileData>);

#[derive(Debug)]
struct ProfileData {
    groups: GroupKeys,
    coordinate: NumericValues,
    density: NumericValues,
    normalized_width: NumericValues,
    bandwidth: NumericValues,
    display_maximum: NumericValues,
    summaries: BoxSummary,
    observations: GroupedObservations,
    counts: ProfileCounts,
    domains: ResultDomains,
}

impl DensityProfiles {
    pub(crate) fn result_domains(&self) -> &ResultDomains {
        &self.0.domains
    }

    /// Actual group key per ordered curve node.
    pub fn groups(&self) -> &GroupKeys {
        &self.0.groups
    }
    /// Evaluation coordinates.
    pub fn coordinate(&self) -> &NumericValues {
        &self.0.coordinate
    }
    /// Original KDE values before any display normalization or closure.
    pub fn density(&self) -> &NumericValues {
        &self.0.density
    }
    /// Dimensionless painted profile widths, including the actual closing seam.
    pub fn normalized_width(&self) -> &NumericValues {
        &self.0.normalized_width
    }
    /// Actual kernel bandwidth at each node of its group.
    /// Nonlinear display conversions retain the original kernel unit.
    pub fn bandwidth(&self) -> &NumericValues {
        &self.0.bandwidth
    }
    /// Actual per-group divisor used for display normalization.
    pub fn display_maximum(&self) -> &NumericValues {
        &self.0.display_maximum
    }
    /// Actual inner box statistics.
    pub fn get_summaries(&self) -> Option<&BoxSummary> {
        Some(&self.0.summaries)
    }
    /// Actual admitted observations in their independent domain.
    pub fn get_observations(&self) -> Option<&GroupedObservations> {
        Some(&self.0.observations)
    }
    /// Actual group counts.
    pub fn get_counts(&self) -> Option<&ProfileCounts> {
        Some(&self.0.counts)
    }
    /// Actual curve, summary, observation and count domains.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }
    /// Read a member in a specified domain.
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
}

fn profile_components(
    groups: &GroupKeys,
    columns: [&NumericValues; 5],
) -> Result<Vec<DataComponentInfo>> {
    let mut components = groups.components()?;
    crate::data::source::reserve_source(&mut components, columns.len())?;
    for (name, values) in [
        "coordinate",
        "density",
        "normalized_width",
        "bandwidth",
        "display_maximum",
    ]
    .into_iter()
    .zip(columns)
    {
        components.push(DataComponentInfo::scientific(
            name,
            &DataPayload::Numeric(values.clone()),
        )?);
    }
    Ok(components)
}

impl super::PreparedViolin {
    fn summaries(
        &self,
        owner: &ElementRef,
        groups: GroupKeys,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<BoxSummary> {
        let fields = BoxColumns {
            q1: numeric_column("q1", self.densities.iter().map(|d| d.summary.q1))?,
            median: numeric_column("median", self.densities.iter().map(|d| d.summary.median))?,
            q3: numeric_column("q3", self.densities.iter().map(|d| d.summary.q3))?,
            low: numeric_column("low", self.densities.iter().map(|d| d.summary.lo_whisker))?,
            high: numeric_column("high", self.densities.iter().map(|d| d.summary.hi_whisker))?,
            fences: Some(Bounds::new(
                numeric_column(
                    "lower_fence",
                    self.densities.iter().map(|d| d.summary.lo_fence),
                )?,
                numeric_column(
                    "upper_fence",
                    self.densities.iter().map(|d| d.summary.hi_fence),
                )?,
            )),
        };
        // Violin computes whiskers but does not select a separate outlier population.
        BoxSummary::from_result(
            owner,
            groups,
            fields.measured(self.measure.as_ref().map(|m| m.position.target()))?,
            members,
            None,
        )
    }

    pub(crate) fn scientific_result(
        &self,
        chart: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<DensityProfiles> {
        let sample = &self.sample;
        let input = sample_value(chart, owner)?;
        let slots = group_slots(sample)?;
        let group_keys = keys_for_slots(chart, &slots)?;
        let members = group_members(sample, &input)?;
        let summaries = self.summaries(owner, group_keys.clone(), members.clone())?;
        let counts = ProfileCounts::from_result(
            owner,
            group_keys,
            IntegerValues::new(
                "count",
                sample
                    .groups
                    .iter()
                    .map(|group| ExactInteger::from(group.observations.len())),
            )?,
            members.clone(),
        )?;
        let n = self.grid.len();
        let nodes = crate::data::source::collect_source(
            slots
                .into_iter()
                .flat_map(|slot| std::iter::repeat_n(slot, n).map(Ok)),
        )?;
        let groups = keys_for_slots(chart, &nodes)?;
        let coordinate = numeric_column(
            input.info().name().unwrap_or("value"),
            self.densities
                .iter()
                .flat_map(|_| self.grid.iter().copied()),
        )?;
        let density = numeric_column(
            "density",
            self.densities
                .iter()
                .flat_map(|d| d.densities.iter().copied()),
        )?;
        let normalized_width = numeric_column(
            "normalized_width",
            self.densities
                .iter()
                .flat_map(|d| d.display_values().map(|v| v / d.maximum)),
        )?;
        let bandwidth = numeric_column(
            "bandwidth",
            self.densities
                .iter()
                .flat_map(|d| std::iter::repeat_n(d.bandwidth, n)),
        )?;
        let display_maximum = numeric_column(
            "display_maximum",
            self.densities
                .iter()
                .flat_map(|d| std::iter::repeat_n(d.maximum, n)),
        )?;
        let units = self.measure.as_deref();
        let point = units.map(|m| m.position.target());
        let height = units.map(|m| m.height.target());
        let coordinate = measured(coordinate, point)?;
        let density = measured(density, height)?;
        let display_maximum = measured(display_maximum, height)?;
        let bandwidth = measured(bandwidth, units.map(|m| m.bandwidth.target()))?;
        let normalized_width = if units.is_some() {
            normalized_width.unit("1")?
        } else {
            normalized_width
        };
        let observations = observations(
            chart,
            owner,
            &input,
            point,
            sample.groups.iter().flat_map(|group| &group.observations),
        )?;

        let components = profile_components(
            &groups,
            [
                &coordinate,
                &density,
                &normalized_width,
                &bandwidth,
                &display_maximum,
            ],
        )?;
        // Every node of one estimated curve depends on the same admitted group.
        let node_members = crate::data::source::collect_source(
            members
                .into_iter()
                .flat_map(|group| std::iter::repeat_n(group, n).map(Ok)),
        )?;
        let mut domains = ResultDomains::default();
        domains.push(owner, None, components, node_members)?;
        domains.extend(summaries.result_domains())?;
        domains.extend(observations.result_domains())?;
        domains.extend(&counts.0.domains)?;
        Ok(DensityProfiles(crate::data::source::source_arc(
            ProfileData {
                groups,
                coordinate,
                density,
                normalized_width,
                bandwidth,
                display_maximum,
                summaries,
                observations,
                counts,
                domains,
            },
        )?))
    }
}

fn prepare_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    owner: &ElementRef,
) -> Result<DensityProfiles> {
    super::prepare(chart, data, None)?
        .0
        .scientific_result(chart, owner)
}

crate::orchestrator::science::stat_result_api!(Violin, DensityProfiles, |source, data, layer| {
    prepare_result(source, data, layer)
});
