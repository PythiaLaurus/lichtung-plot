//! Actual probability density and separate display widths of each prepared group.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::plots::distribution_units::measured;
use crate::{
    builder::PlotDescription,
    data::{
        Bounds, DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, DomainSlot,
        ExactInteger, GroupKey, GroupKeys, GroupedObservations, IntegerValues, MemberAddress,
        PlotData, SourceMembers, SourceRows,
    },
    elements::ElementRef,
    plots::categorical_distribution::result::{
        group_members, group_slots, keys_for_slots, observations, sample_value, BoxColumns,
        BoxSummary,
    },
    stats::results::{numeric_column, ResultDomains},
    Error, NumericValues, Result,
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

/// Group means in their independent scientific domain.
#[derive(Debug, Clone)]
pub struct ProfileMeans(Arc<MeansData>);

#[derive(Debug)]
struct MeansData {
    groups: GroupKeys,
    means: NumericValues,
    domains: ResultDomains,
}

impl ProfileMeans {
    /// Original grouping keys, one per mean.
    pub fn groups(&self) -> &GroupKeys {
        &self.0.groups
    }
    /// Actual group means.
    pub fn means(&self) -> &NumericValues {
        &self.0.means
    }
    /// The actual group mean domain.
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
        means: NumericValues,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<Self> {
        let mut components = groups.components()?;
        crate::data::source::reserve_source(&mut components, 1)?;
        components.push(DataComponentInfo::scientific(
            "means",
            &DataPayload::Numeric(means.clone()),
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
        Ok(Self(crate::data::source::source_arc(MeansData {
            groups,
            means,
            domains,
        })?))
    }
}

/// Group minima and maxima in their independent scientific domain.
#[derive(Debug, Clone)]
pub struct ProfileExtrema(Arc<ExtremaData>);

#[derive(Debug)]
struct ExtremaData {
    groups: GroupKeys,
    low: NumericValues,
    high: NumericValues,
    domains: ResultDomains,
}

impl ProfileExtrema {
    /// Original grouping keys, one per extrema pair.
    pub fn groups(&self) -> &GroupKeys {
        &self.0.groups
    }
    /// Actual group minima.
    pub fn low(&self) -> &NumericValues {
        &self.0.low
    }
    /// Actual group maxima.
    pub fn high(&self) -> &NumericValues {
        &self.0.high
    }
    /// The actual group extrema domain.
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
        low: NumericValues,
        high: NumericValues,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<Self> {
        let mut components = groups.components()?;
        crate::data::source::reserve_source(&mut components, 2)?;
        components.push(DataComponentInfo::scientific(
            "low",
            &DataPayload::Numeric(low.clone()),
        )?);
        components.push(DataComponentInfo::scientific(
            "high",
            &DataPayload::Numeric(high.clone()),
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
        Ok(Self(crate::data::source::source_arc(ExtremaData {
            groups,
            low,
            high,
            domains,
        })?))
    }
}

/// Group quantiles in their independent scientific domain.
#[derive(Debug, Clone)]
pub struct ProfileQuantiles(Arc<QuantilesData>);

#[derive(Debug)]
struct QuantilesData {
    groups: GroupKeys,
    probabilities: NumericValues,
    values: NumericValues,
    domains: ResultDomains,
}

impl ProfileQuantiles {
    /// Original grouping keys, one per quantile entry.
    pub fn groups(&self) -> &GroupKeys {
        &self.0.groups
    }
    /// Quantile probabilities in `[0, 1]`.
    pub fn probabilities(&self) -> &NumericValues {
        &self.0.probabilities
    }
    /// Quantile values in the coordinate unit.
    pub fn values(&self) -> &NumericValues {
        &self.0.values
    }
    /// The actual quantile domain.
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
        probabilities: NumericValues,
        values: NumericValues,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<Self> {
        let mut components = groups.components()?;
        crate::data::source::reserve_source(&mut components, 2)?;
        components.push(DataComponentInfo::scientific(
            "probabilities",
            &DataPayload::Numeric(probabilities.clone()),
        )?);
        components.push(DataComponentInfo::scientific(
            "values",
            &DataPayload::Numeric(values.clone()),
        )?);
        let keys = crate::data::source::collect_source(groups.keys().iter().enumerate().map(
            |(row, group)| {
                let mut key = group.keys().to_vec();
                key.push(crate::data::RawKey::Float(read_finite(
                    &probabilities,
                    row,
                    "quantiles.probabilities",
                )?));
                Ok(crate::data::RawKey::Tuple(key))
            },
        ))?;
        let info = DataDomainInfo::bound(
            DataDomainRef::scientific(owner, None),
            groups.len(),
            None,
            components,
        )
        .with_keys(&crate::data::RawKeyValues::new("quantile", keys)?);
        let mut domains = ResultDomains::default();
        domains.push_info(info, members)?;
        Ok(Self(crate::data::source::source_arc(QuantilesData {
            groups,
            probabilities,
            values,
            domains,
        })?))
    }
}

/// Evaluated or caller-supplied scientific density profiles and independent real
/// observations, summaries, counts, means, extrema, and quantiles.
#[derive(Debug, Clone)]
pub struct DensityProfiles(Arc<ProfileData>);

#[derive(Debug)]
struct ProfileData {
    groups: GroupKeys,
    coordinate: NumericValues,
    density: NumericValues,
    normalized_width: NumericValues,
    bandwidth: NumericValues,
    has_bandwidth: bool,
    display_maximum: NumericValues,
    summaries: Option<BoxSummary>,
    observations: Option<GroupedObservations>,
    counts: Option<ProfileCounts>,
    means: Option<ProfileMeans>,
    extrema: Option<ProfileExtrema>,
    quantiles: Option<ProfileQuantiles>,
    domains: ResultDomains,
}

fn validate_auxiliary_keys(
    curve_groups: &GroupKeys,
    aux_groups: &GroupKeys,
    role: &str,
    unique: bool,
) -> Result<()> {
    crate::plots::categorical_distribution::result::check_compatible_group_dimensions(
        curve_groups.dimensions(),
        aux_groups.dimensions(),
        &format!("density profiles {role}"),
    )?;
    let valid_keys: HashSet<&GroupKey> = curve_groups.keys().iter().collect();
    let mut seen = HashSet::new();
    for (row, key) in aux_groups.keys().iter().enumerate() {
        if !valid_keys.contains(key) {
            return Err(Error::Data(
                format!("density profiles {role}: unknown group key at row {row}").into(),
            ));
        }
        if unique && !seen.insert(key) {
            return Err(Error::Data(
                format!("density profiles {role}: duplicate group key at row {row}").into(),
            ));
        }
    }
    Ok(())
}

fn read_finite(values: &NumericValues, row: usize, role: &str) -> Result<f64> {
    match values.get(row).flatten() {
        Some(v) if v.is_finite() => Ok(v),
        Some(v) => Err(Error::Data(
            format!("density profiles {role}: non-finite value {v} at row {row}").into(),
        )),
        None => Err(Error::Data(
            format!("density profiles {role}: missing value at row {row}").into(),
        )),
    }
}

type CurveNodes = Vec<(usize, f64, f64)>;

impl DensityProfiles {
    /// Construct caller-supplied density profiles preserving original keys and curves.
    pub fn new(
        groups: GroupKeys,
        coordinate: NumericValues,
        density: NumericValues,
    ) -> Result<Self> {
        let n = groups.len();
        if n == 0 {
            return Err(Error::Data(
                "density profiles require at least one curve node".into(),
            ));
        }
        if coordinate.len() != n || density.len() != n {
            return Err(Error::Data(
                format!(
                    "density profiles: groups ({n}), coordinate ({}) and density ({}) lengths must match",
                    coordinate.len(),
                    density.len()
                )
                .into(),
            ));
        }
        let mut group_nodes: Vec<(GroupKey, CurveNodes)> = Vec::new();
        let mut group_index: HashMap<GroupKey, usize> = HashMap::new();
        for row in 0..n {
            let coord = read_finite(&coordinate, row, "coordinate")?;
            let dens = read_finite(&density, row, "density")?;
            if dens < 0.0 {
                return Err(Error::Data(
                    format!("density profiles: negative density {dens} at row {row}").into(),
                ));
            }
            let key = groups.keys()[row].clone();
            if let Some(&idx) = group_index.get(&key) {
                group_nodes[idx].1.push((row, coord, dens));
            } else {
                let idx = group_nodes.len();
                group_index.insert(key.clone(), idx);
                group_nodes.push((key, vec![(row, coord, dens)]));
            }
        }
        let mut display_max = vec![0.0_f64; n];
        let mut norm_w = vec![0.0_f64; n];
        for (gi, (_, nodes)) in group_nodes.iter().enumerate() {
            if nodes.len() < 2 {
                return Err(Error::Data(
                    format!("density profiles: group {gi} requires at least two curve nodes")
                        .into(),
                ));
            }
            let mut peak = 0.0_f64;
            for &(_, _, d) in nodes {
                peak = peak.max(d);
            }
            if peak <= 0.0 {
                return Err(Error::Data(
                    format!("density profiles: group {gi} requires positive density").into(),
                ));
            }
            for &(row, _, d) in nodes {
                display_max[row] = peak;
                norm_w[row] = d / peak;
            }
        }
        let normalized_width = numeric_column("normalized_width", norm_w.into_iter())?;
        let display_maximum = numeric_column("display_maximum", display_max.into_iter())?;
        let bandwidth = NumericValues::nullable("bandwidth", std::iter::repeat_n(None, n));
        Ok(Self(crate::data::source::source_arc(ProfileData {
            groups,
            coordinate,
            density,
            normalized_width,
            bandwidth,
            has_bandwidth: false,
            display_maximum,
            summaries: None,
            observations: None,
            counts: None,
            means: None,
            extrema: None,
            quantiles: None,
            domains: ResultDomains::default(),
        })?))
    }

    fn replacing(&self, removed: Option<&[DataDomainInfo]>) -> Result<ProfileData> {
        Ok(ProfileData {
            groups: self.0.groups.clone(),
            coordinate: self.0.coordinate.clone(),
            density: self.0.density.clone(),
            normalized_width: self.0.normalized_width.clone(),
            bandwidth: self.0.bandwidth.clone(),
            has_bandwidth: self.0.has_bandwidth,
            display_maximum: self.0.display_maximum.clone(),
            summaries: self.0.summaries.clone(),
            observations: self.0.observations.clone(),
            counts: self.0.counts.clone(),
            means: self.0.means.clone(),
            extrema: self.0.extrema.clone(),
            quantiles: self.0.quantiles.clone(),
            domains: self.0.domains.excluding(removed.unwrap_or_default())?,
        })
    }

    /// Attach or replace independent group box summaries.
    pub fn summaries(&self, summary: BoxSummary) -> Result<Self> {
        validate_auxiliary_keys(&self.0.groups, summary.groups(), "summaries", true)?;
        let mut data = self.replacing(self.get_summaries().map(BoxSummary::domains))?;
        data.summaries = Some(summary);
        Ok(Self(crate::data::source::source_arc(data)?))
    }

    /// Attach or replace independent real observations.
    pub fn observations(&self, keys: GroupKeys, values: NumericValues) -> Result<Self> {
        validate_auxiliary_keys(&self.0.groups, &keys, "observations", false)?;
        let obs = GroupedObservations::new(keys, values, None)?;
        let mut data = self.replacing(self.get_observations().map(GroupedObservations::domains))?;
        data.observations = Some(obs);
        Ok(Self(crate::data::source::source_arc(data)?))
    }

    /// Attach or replace independent real observations with explicit source-row identities.
    pub fn observations_with_rows(
        &self,
        keys: GroupKeys,
        values: NumericValues,
        source_rows: SourceRows,
    ) -> Result<Self> {
        validate_auxiliary_keys(&self.0.groups, &keys, "observations", false)?;
        let obs = GroupedObservations::new(keys, values, Some(source_rows))?;
        let mut data = self.replacing(self.get_observations().map(GroupedObservations::domains))?;
        data.observations = Some(obs);
        Ok(Self(crate::data::source::source_arc(data)?))
    }

    /// Attach or replace independent exact group counts.
    pub fn counts(&self, keys: GroupKeys, counts: IntegerValues) -> Result<Self> {
        if keys.len() != counts.len() {
            return Err(Error::Data(
                format!(
                    "density profiles counts: keys ({}) and counts ({}) lengths must match",
                    keys.len(),
                    counts.len()
                )
                .into(),
            ));
        }
        validate_auxiliary_keys(&self.0.groups, &keys, "counts", true)?;
        for row in 0..counts.len() {
            match counts.get(row).flatten() {
                Some(v) if *v >= ExactInteger::from(0_i64) => {}
                Some(v) => {
                    return Err(Error::Data(
                        format!("density profiles counts: negative count {v:?} at row {row}")
                            .into(),
                    ));
                }
                None => {
                    return Err(Error::Data(
                        format!("density profiles counts: missing count at row {row}").into(),
                    ));
                }
            }
        }
        let counts = ProfileCounts(crate::data::source::source_arc(CountsData {
            groups: keys,
            counts,
            domains: ResultDomains::default(),
        })?);
        let mut data = self.replacing(self.get_counts().map(ProfileCounts::domains))?;
        data.counts = Some(counts);
        Ok(Self(crate::data::source::source_arc(data)?))
    }

    /// Attach or replace independent group means.
    pub fn means(&self, keys: GroupKeys, means: NumericValues) -> Result<Self> {
        if keys.len() != means.len() {
            return Err(Error::Data(
                format!(
                    "density profiles means: keys ({}) and means ({}) lengths must match",
                    keys.len(),
                    means.len()
                )
                .into(),
            ));
        }
        validate_auxiliary_keys(&self.0.groups, &keys, "means", true)?;
        for row in 0..means.len() {
            read_finite(&means, row, "means")?;
        }
        let means = ProfileMeans(crate::data::source::source_arc(MeansData {
            groups: keys,
            means,
            domains: ResultDomains::default(),
        })?);
        let mut data = self.replacing(self.get_means().map(ProfileMeans::domains))?;
        data.means = Some(means);
        Ok(Self(crate::data::source::source_arc(data)?))
    }

    /// Attach or replace independent group extrema (`low <= high`).
    pub fn extrema(
        &self,
        keys: GroupKeys,
        low: NumericValues,
        high: NumericValues,
    ) -> Result<Self> {
        if keys.len() != low.len() || keys.len() != high.len() {
            return Err(Error::Data(
                format!(
                    "density profiles extrema: keys ({}), low ({}) and high ({}) lengths must match",
                    keys.len(),
                    low.len(),
                    high.len()
                )
                .into(),
            ));
        }
        validate_auxiliary_keys(&self.0.groups, &keys, "extrema", true)?;
        for row in 0..keys.len() {
            let lo = read_finite(&low, row, "extrema.low")?;
            let hi = read_finite(&high, row, "extrema.high")?;
            if lo > hi {
                return Err(Error::Data(
                    format!("density profiles extrema: low ({lo}) > high ({hi}) at row {row}")
                        .into(),
                ));
            }
        }
        let extrema = ProfileExtrema(crate::data::source::source_arc(ExtremaData {
            groups: keys,
            low,
            high,
            domains: ResultDomains::default(),
        })?);
        let mut data = self.replacing(self.get_extrema().map(ProfileExtrema::domains))?;
        data.extrema = Some(extrema);
        Ok(Self(crate::data::source::source_arc(data)?))
    }

    /// Attach or replace independent group quantiles (`probabilities` in `[0, 1]`).
    pub fn quantiles(
        &self,
        keys: GroupKeys,
        probabilities: NumericValues,
        values: NumericValues,
    ) -> Result<Self> {
        if keys.len() != probabilities.len() || keys.len() != values.len() {
            return Err(Error::Data(
                format!(
                    "density profiles quantiles: keys ({}), probabilities ({}) and values ({}) lengths must match",
                    keys.len(),
                    probabilities.len(),
                    values.len()
                )
                .into(),
            ));
        }
        probabilities.check_probability_unit("density profiles: quantile probabilities")?;
        validate_auxiliary_keys(&self.0.groups, &keys, "quantiles", false)?;
        let mut seen = HashSet::new();
        for row in 0..keys.len() {
            let p = read_finite(&probabilities, row, "quantiles.probabilities")?;
            if !(0.0..=1.0).contains(&p) {
                return Err(Error::Data(
                    format!(
                        "density profiles quantiles: probability {p} at row {row} must be in [0, 1]"
                    )
                    .into(),
                ));
            }
            read_finite(&values, row, "quantiles.values")?;
            if !seen.insert((keys.keys()[row].clone(), p.to_bits())) {
                return Err(Error::Data(
                    format!(
                        "density profiles quantiles: duplicate (group, probability {p}) at row {row}"
                    )
                    .into(),
                ));
            }
        }
        let quantiles = ProfileQuantiles(crate::data::source::source_arc(QuantilesData {
            groups: keys,
            probabilities,
            values,
            domains: ResultDomains::default(),
        })?);
        let mut data = self.replacing(self.get_quantiles().map(ProfileQuantiles::domains))?;
        data.quantiles = Some(quantiles);
        Ok(Self(crate::data::source::source_arc(data)?))
    }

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
    /// Original KDE or supplied density values before any display normalization or closure.
    pub fn density(&self) -> &NumericValues {
        &self.0.density
    }
    /// Dimensionless painted profile widths, including the actual closing seam.
    pub fn normalized_width(&self) -> &NumericValues {
        &self.0.normalized_width
    }
    /// Actual kernel bandwidth at each node of its group.
    /// Nonlinear display conversions retain the original kernel unit.
    /// For caller-supplied curves without bandwidths, values are missing (`None`).
    pub fn bandwidth(&self) -> &NumericValues {
        &self.0.bandwidth
    }
    /// Actual kernel bandwidths when estimated by KDE, or `None` when unavailable.
    pub fn get_bandwidth(&self) -> Option<&NumericValues> {
        self.0.has_bandwidth.then_some(&self.0.bandwidth)
    }
    /// Actual per-group divisor used for display normalization.
    pub fn display_maximum(&self) -> &NumericValues {
        &self.0.display_maximum
    }
    /// Actual inner box statistics, when available.
    pub fn get_summaries(&self) -> Option<&BoxSummary> {
        self.0.summaries.as_ref()
    }
    /// Actual admitted or supplied observations in their independent domain.
    pub fn get_observations(&self) -> Option<&GroupedObservations> {
        self.0.observations.as_ref()
    }
    /// Actual group counts, when available.
    pub fn get_counts(&self) -> Option<&ProfileCounts> {
        self.0.counts.as_ref()
    }
    /// Actual group means, when available.
    pub fn get_means(&self) -> Option<&ProfileMeans> {
        self.0.means.as_ref()
    }
    /// Actual group extrema, when available.
    pub fn get_extrema(&self) -> Option<&ProfileExtrema> {
        self.0.extrema.as_ref()
    }
    /// Actual group quantiles, when available.
    pub fn get_quantiles(&self) -> Option<&ProfileQuantiles> {
        self.0.quantiles.as_ref()
    }
    /// Actual curve and attached auxiliary domains.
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
            means: None,
            notches: None,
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
            None,
        )
    }

    fn sample_quantiles(
        &self,
        owner: &ElementRef,
        groups: &GroupKeys,
        members: &[Option<SourceMembers>],
    ) -> Result<Option<ProfileQuantiles>> {
        if self.profiles.iter().all(|p| p.quantiles.is_empty()) {
            return Ok(None);
        }
        let rows = crate::data::source::collect_source(
            self.profiles
                .iter()
                .enumerate()
                .flat_map(|(row, p)| std::iter::repeat_n(row, p.quantiles.len()).map(Ok)),
        )?;
        let entries = self.profiles.iter().flat_map(|p| &p.quantiles);
        let probabilities = numeric_column("probability", entries.clone().map(|&(p, _)| p))?;
        let values = numeric_column("value", entries.map(|&(_, v)| v))?;
        let unit = self.measure.as_ref().map(|u| u.position.target());
        ProfileQuantiles::from_result(
            owner,
            select_group_keys(groups, &rows)?,
            probabilities,
            measured(values, unit)?,
            crate::data::source::collect_source(
                rows.into_iter().map(|row| Ok(members[row].clone())),
            )?,
        )
        .map(Some)
    }

    pub(crate) fn scientific_result(
        &self,
        chart: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<DensityProfiles> {
        if let Some(supplied) = &self.supplied {
            return self.supplied_scientific_result(chart, supplied, owner);
        }

        let sample = &self.sample;
        let input = sample_value(chart, owner)?;
        let slots = group_slots(sample)?;
        let group_keys = keys_for_slots(chart, &slots)?;
        let members = group_members(sample, &input)?;
        let is_ridgeline = chart.kind() == crate::plots::PlotKind::Ridgeline;
        let quantiles = self.sample_quantiles(owner, &group_keys, &members)?;
        let summaries = (!is_ridgeline)
            .then(|| self.summaries(owner, group_keys.clone(), members.clone()))
            .transpose()?;
        let counts = ProfileCounts::from_result(
            owner,
            group_keys.clone(),
            IntegerValues::new(
                "count",
                sample
                    .groups
                    .iter()
                    .map(|group| ExactInteger::from(group.observations.len())),
            )?,
            members.clone(),
        )?;
        let units = self.measure.as_deref();
        let point = units.map(|m| m.position.target());
        let height = units.map(|m| m.height.target());
        let means_col = numeric_column(
            "mean",
            self.profiles
                .iter()
                .map(|p| p.mean.expect("sample mean prepared for each profile")),
        )?;
        let means = ProfileMeans::from_result(
            owner,
            group_keys.clone(),
            measured(means_col, point)?,
            members.clone(),
        )?;
        let limits = self
            .profiles
            .iter()
            .map(|p| p.extrema.expect("sample extrema prepared for each profile"));
        let low_col = numeric_column("low", limits.clone().map(|(lo, _)| lo))?;
        let high_col = numeric_column("high", limits.map(|(_, hi)| hi))?;
        let extrema = ProfileExtrema::from_result(
            owner,
            group_keys,
            measured(low_col, point)?,
            measured(high_col, point)?,
            members.clone(),
        )?;
        let nodes = crate::data::source::collect_source(
            slots
                .into_iter()
                .zip(&self.profiles)
                .flat_map(|(slot, p)| std::iter::repeat_n(slot, p.grid.len()).map(Ok)),
        )?;
        let groups = keys_for_slots(chart, &nodes)?;
        let coordinate = numeric_column(
            input.values.name(),
            self.profiles.iter().flat_map(|p| p.grid.iter().copied()),
        )?;
        let density = numeric_column(
            "density",
            self.profiles
                .iter()
                .flat_map(|p| p.densities.iter().copied()),
        )?;
        let normalized_width = numeric_column(
            "normalized_width",
            self.profiles
                .iter()
                .flat_map(|p| p.display_widths.iter().copied()),
        )?;
        let bandwidth = numeric_column(
            "bandwidth",
            self.densities
                .iter()
                .zip(&self.profiles)
                .flat_map(|(d, p)| std::iter::repeat_n(d.bandwidth, p.grid.len())),
        )?;
        let display_maximum = numeric_column(
            "display_maximum",
            self.profiles
                .iter()
                .flat_map(|p| std::iter::repeat_n(p.display_maximum, p.grid.len())),
        )?;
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
                .zip(&self.profiles)
                .flat_map(|(group, p)| std::iter::repeat_n(group, p.grid.len()).map(Ok)),
        )?;
        let mut domains = ResultDomains::default();
        domains.push(owner, None, components, node_members)?;
        if let Some(summary) = &summaries {
            domains.extend(summary.result_domains())?;
        }
        domains.extend(observations.result_domains())?;
        domains.extend(&counts.0.domains)?;
        domains.extend(&means.0.domains)?;
        domains.extend(&extrema.0.domains)?;
        if let Some(q) = &quantiles {
            domains.extend(&q.0.domains)?;
        }
        Ok(DensityProfiles(crate::data::source::source_arc(
            ProfileData {
                groups,
                coordinate,
                density,
                normalized_width,
                bandwidth,
                has_bandwidth: true,
                display_maximum,
                summaries,
                observations: Some(observations),
                counts: Some(counts),
                means: Some(means),
                extrema: Some(extrema),
                quantiles,
                domains,
            },
        )?))
    }
}

fn select_group_keys(groups: &GroupKeys, rows: &[usize]) -> Result<GroupKeys> {
    let mut cols = Vec::new();
    crate::data::source::reserve_source(&mut cols, groups.columns().len())?;
    for col in groups.columns() {
        crate::operation::check()?;
        cols.push(col.select_positions(rows)?);
    }
    GroupKeys::new(groups.dimensions().to_vec(), cols)
}

fn matching_aux_rows(
    aux_groups: &GroupKeys,
    panel_keys: &HashSet<&GroupKey>,
) -> Result<Vec<usize>> {
    let mut rows = Vec::new();
    for (row, key) in aux_groups.keys().iter().enumerate() {
        crate::operation::check()?;
        if panel_keys.contains(key) {
            crate::data::source::reserve_source(&mut rows, 1)?;
            rows.push(row);
        }
    }
    Ok(rows)
}

fn input_members(
    input: &crate::data::DataValue,
    slot: DomainSlot,
    rows: &[usize],
) -> Result<Vec<Option<SourceMembers>>> {
    let domain = input.info().bound_domain(slot)?.reference();
    crate::data::source::collect_source(rows.iter().map(|&row| input.members_in(domain, row)))
}

fn slice_observations(
    owner: &ElementRef,
    obs: &GroupedObservations,
    panel_keys: &HashSet<&GroupKey>,
    input: &crate::data::DataValue,
    slot: DomainSlot,
) -> Result<GroupedObservations> {
    let rows = matching_aux_rows(obs.groups(), panel_keys)?;
    let groups = select_group_keys(obs.groups(), &rows)?;
    let values = obs.values().select(&rows)?;
    let source_rows = obs.source_rows().map(|ids| ids.select(&rows)).transpose()?;
    let members = input_members(input, slot, &rows)?;
    GroupedObservations::from_result(owner, groups, values, source_rows, members)
}

impl super::PreparedViolin {
    #[expect(
        clippy::too_many_lines,
        reason = "slices curves and all six independent auxiliary domains for one panel"
    )]
    fn supplied_scientific_result(
        &self,
        chart: &PlotDescription,
        supplied: &DensityProfiles,
        owner: &ElementRef,
    ) -> Result<DensityProfiles> {
        let mut selected_rows = Vec::new();
        for p in &self.profiles {
            crate::operation::check()?;
            crate::data::source::reserve_source(&mut selected_rows, p.slots.nodes.len())?;
            selected_rows.extend_from_slice(&p.slots.nodes);
        }
        let full_len = supplied.0.groups.len();
        let is_identity = selected_rows.len() == full_len
            && selected_rows.iter().enumerate().all(|(i, &r)| i == r);
        let (groups, coordinate, density, bandwidth) = if is_identity {
            (
                supplied.0.groups.clone(),
                supplied.0.coordinate.clone(),
                supplied.0.density.clone(),
                supplied.0.bandwidth.clone(),
            )
        } else {
            (
                select_group_keys(&supplied.0.groups, &selected_rows)?,
                supplied.0.coordinate.select(&selected_rows)?,
                supplied.0.density.select(&selected_rows)?,
                supplied.0.bandwidth.select(&selected_rows)?,
            )
        };
        let units = self.measure.as_deref();
        let (coordinate, density) = if let Some(u) = units {
            let coord = measured(
                numeric_column(
                    coordinate.name(),
                    self.profiles.iter().flat_map(|p| p.grid.iter().copied()),
                )?,
                Some(u.position.target()),
            )?;
            let dens = measured(
                numeric_column(
                    density.name(),
                    self.profiles
                        .iter()
                        .flat_map(|p| p.densities.iter().copied()),
                )?,
                Some(u.height.target()),
            )?;
            (coord, dens)
        } else {
            (coordinate, density)
        };
        let norm_w: Vec<f64> = self
            .profiles
            .iter()
            .flat_map(|p| p.display_widths.iter().copied())
            .collect();
        let disp_max: Vec<f64> = self
            .profiles
            .iter()
            .flat_map(|p| std::iter::repeat_n(p.display_maximum, p.grid.len()))
            .collect();
        let normalized_width = numeric_column("normalized_width", norm_w.into_iter())?;
        let display_maximum = numeric_column("display_maximum", disp_max.into_iter())?;
        let normalized_width = if units.is_some() {
            normalized_width.unit("1")?
        } else {
            normalized_width
        };
        let display_maximum = measured(display_maximum, units.map(|u| u.height.target()))?;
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
        let mut domains = ResultDomains::default();
        let inputs = chart.primary_layer_data(&owner.declaration());
        let input = crate::data::select_value(&inputs, crate::data::DataRole::Curves.into())?;
        let node_members = input_members(&input, DomainSlot::ProfileCurves, &selected_rows)?;
        domains.push(owner, None, components, node_members)?;

        let panel_keys: HashSet<&GroupKey> = groups.keys().iter().collect();

        let summaries = supplied
            .0
            .summaries
            .as_ref()
            .map(|s| -> Result<BoxSummary> {
                let rows = matching_aux_rows(s.groups(), &panel_keys)?;
                let sg = select_group_keys(s.groups(), &rows)?;
                let fences = s
                    .get_fences()
                    .map(|f| -> Result<Bounds> {
                        Ok(Bounds::new(
                            f.lower().select(&rows)?,
                            f.upper().select(&rows)?,
                        ))
                    })
                    .transpose()?;
                let means = s.get_means().map(|m| m.select(&rows)).transpose()?;
                let notches = s
                    .get_notches()
                    .map(|nt| -> Result<Bounds> {
                        Ok(Bounds::new(
                            nt.lower().select(&rows)?,
                            nt.upper().select(&rows)?,
                        ))
                    })
                    .transpose()?;
                let outliers = s
                    .get_outliers()
                    .map(|o| {
                        slice_observations(
                            owner,
                            o,
                            &panel_keys,
                            &input,
                            DomainSlot::ProfileOutliers,
                        )
                    })
                    .transpose()?;
                BoxSummary::from_result(
                    owner,
                    sg,
                    BoxColumns {
                        q1: s.q1().select(&rows)?,
                        median: s.median().select(&rows)?,
                        q3: s.q3().select(&rows)?,
                        low: s.low().select(&rows)?,
                        high: s.high().select(&rows)?,
                        means,
                        notches,
                        fences,
                    },
                    input_members(&input, DomainSlot::ProfileSummaries, &rows)?,
                    outliers,
                    None,
                )
            })
            .transpose()?;
        if let Some(s) = &summaries {
            domains.extend(s.result_domains())?;
        }
        let observations = supplied
            .0
            .observations
            .as_ref()
            .map(|o| {
                slice_observations(
                    owner,
                    o,
                    &panel_keys,
                    &input,
                    DomainSlot::ProfileObservations,
                )
            })
            .transpose()?;
        if let Some(o) = &observations {
            domains.extend(o.result_domains())?;
        }
        let counts = supplied
            .0
            .counts
            .as_ref()
            .map(|c| -> Result<ProfileCounts> {
                let rows = matching_aux_rows(c.groups(), &panel_keys)?;
                ProfileCounts::from_result(
                    owner,
                    select_group_keys(c.groups(), &rows)?,
                    c.counts().select(&rows)?,
                    input_members(&input, DomainSlot::ProfileCounts, &rows)?,
                )
            })
            .transpose()?;
        if let Some(c) = &counts {
            domains.extend(&c.0.domains)?;
        }
        let means = supplied
            .0
            .means
            .as_ref()
            .map(|m| -> Result<ProfileMeans> {
                let rows = matching_aux_rows(m.groups(), &panel_keys)?;
                ProfileMeans::from_result(
                    owner,
                    select_group_keys(m.groups(), &rows)?,
                    m.means().select(&rows)?,
                    input_members(&input, DomainSlot::ProfileMeans, &rows)?,
                )
            })
            .transpose()?;
        if let Some(m) = &means {
            domains.extend(&m.0.domains)?;
        }
        let extrema = supplied
            .0
            .extrema
            .as_ref()
            .map(|e| -> Result<ProfileExtrema> {
                let rows = matching_aux_rows(e.groups(), &panel_keys)?;
                ProfileExtrema::from_result(
                    owner,
                    select_group_keys(e.groups(), &rows)?,
                    e.low().select(&rows)?,
                    e.high().select(&rows)?,
                    input_members(&input, DomainSlot::ProfileExtrema, &rows)?,
                )
            })
            .transpose()?;
        if let Some(e) = &extrema {
            domains.extend(&e.0.domains)?;
        }
        let quantiles = supplied
            .0
            .quantiles
            .as_ref()
            .map(|q| -> Result<ProfileQuantiles> {
                let rows = matching_aux_rows(q.groups(), &panel_keys)?;
                ProfileQuantiles::from_result(
                    owner,
                    select_group_keys(q.groups(), &rows)?,
                    q.probabilities().select(&rows)?,
                    q.values().select(&rows)?,
                    input_members(&input, DomainSlot::ProfileQuantiles, &rows)?,
                )
            })
            .transpose()?;
        if let Some(q) = &quantiles {
            domains.extend(&q.0.domains)?;
        }
        Ok(DensityProfiles(crate::data::source::source_arc(
            ProfileData {
                groups,
                coordinate,
                density,
                normalized_width,
                bandwidth,
                has_bandwidth: supplied.0.has_bandwidth,
                display_maximum,
                summaries,
                observations,
                counts,
                means,
                extrema,
                quantiles,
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
    if let Some(profiles) = chart.supplied_profiles_input() {
        super::curves::prepare_curves(chart, profiles, data, None)?
            .0
            .scientific_result(chart, owner)
    } else {
        super::prepare(chart, data, None)?
            .0
            .scientific_result(chart, owner)
    }
}

crate::orchestrator::science::stat_result_api!(Violin, DensityProfiles, |source, data, layer| {
    prepare_result(source, data, layer)
});

crate::orchestrator::science::stat_result_api!(
    Ridgeline,
    DensityProfiles,
    |source, data, layer| { prepare_result(source, data, layer) }
);
