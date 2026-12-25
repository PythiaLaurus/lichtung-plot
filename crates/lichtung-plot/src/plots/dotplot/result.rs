//! Scientific result readback types for Dotplot and QuantileDot.

use std::sync::Arc;

use crate::{
    data::{
        DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, ExactInteger, GroupKey,
        IntegerValues, MemberAddress, RawKey, RawKeyValues, SourceMembers,
    },
    elements::ElementRef,
    spec::BinClosure,
    stats::results::{numeric_column, ResultDomains},
    units::Unit,
    NumericValues, Result,
};

/// Actual prepared bins and member relations of one binned dotplot group.
#[derive(Debug, Clone)]
pub struct DotplotResult(Arc<DotplotResultData>);

#[derive(Debug)]
struct DotplotResultData {
    centers: NumericValues,
    lower: Option<NumericValues>,
    upper: Option<NumericValues>,
    counts: IntegerValues,
    bin_width: Option<f64>,
    closure: Option<BinClosure>,
    group: Option<GroupKey>,
    domains: ResultDomains,
}

impl DotplotResult {
    /// Display-unit bin centers of the prepared bins.
    pub fn centers(&self) -> &NumericValues {
        &self.0.centers
    }

    /// Lower bin bounds (present for dotdensity, histodot, and supplied edges; absent for supplied centers).
    pub fn lower(&self) -> Option<&NumericValues> {
        self.0.lower.as_ref()
    }

    /// Upper bin bounds (present for dotdensity, histodot, and supplied edges; absent for supplied centers).
    pub fn upper(&self) -> Option<&NumericValues> {
        self.0.upper.as_ref()
    }

    /// Exact nonnegative integer dot counts per bin.
    pub fn counts(&self) -> &IntegerValues {
        &self.0.counts
    }

    /// Trained width for this group's binning scope in display-axis difference units.
    /// Absent for supplied bins, explicit edges and nonlinear conversions.
    pub fn bin_width(&self) -> Option<f64> {
        self.0.bin_width
    }

    /// Interior boundary closure rule for sample histodot binning; `None` for dotdensity or supplied bins.
    pub fn bin_closure(&self) -> Option<BinClosure> {
        self.0.closure
    }

    /// Owning group key, if grouped/hued.
    pub fn group(&self) -> Option<&GroupKey> {
        self.0.group.as_ref()
    }

    /// Actual scientific result domains.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }

    /// Original members of one bin in the unique domain.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }

    /// Original members of one bin in the selected domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build(
        owner: &ElementRef,
        group: Option<&GroupKey>,
        centers_raw: Vec<f64>,
        bounds_raw: Option<(Vec<f64>, Vec<f64>)>,
        counts_raw: Vec<usize>,
        unit: Option<&Unit>,
        bin_width: Option<f64>,
        closure: Option<BinClosure>,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<Self> {
        let mut centers = numeric_column("center", centers_raw.into_iter())?;
        if let Some(u) = unit {
            centers = centers.unit(u)?;
        }
        let (lower, upper) = if let Some((lo_v, hi_v)) = bounds_raw {
            let mut lo = numeric_column("lower", lo_v.into_iter())?;
            let mut hi = numeric_column("upper", hi_v.into_iter())?;
            if let Some(u) = unit {
                lo = lo.unit(u)?;
                hi = hi.unit(u)?;
            }
            (Some(lo), Some(hi))
        } else {
            (None, None)
        };
        let counts = IntegerValues::new(
            "count",
            counts_raw.into_iter().map(|c| ExactInteger::from(c as u64)),
        )?;

        let mut components = vec![
            DataComponentInfo::scientific_with_members(
                "center",
                &DataPayload::Numeric(centers.clone()),
                &members,
            )?,
            DataComponentInfo::scientific_with_members(
                "count",
                &DataPayload::Integer(counts.clone()),
                &members,
            )?,
        ];
        if let (Some(lo), Some(hi)) = (&lower, &upper) {
            components.push(DataComponentInfo::scientific_with_members(
                "lower",
                &DataPayload::Numeric(lo.clone()),
                &members,
            )?);
            components.push(DataComponentInfo::scientific_with_members(
                "upper",
                &DataPayload::Numeric(hi.clone()),
                &members,
            )?);
        }
        let mut domains = ResultDomains::default();
        domains.push(owner, group, components, members)?;
        Ok(Self(crate::data::source::source_arc(DotplotResultData {
            centers,
            lower,
            upper,
            counts,
            bin_width,
            closure,
            group: group.cloned(),
            domains,
        })?))
    }
}

/// Actual equal-probability representative quantile dots of one scientific group.
#[derive(Debug, Clone)]
pub struct QuantileDotResult(Arc<QuantileDotResultData>);

#[derive(Debug)]
struct QuantileDotResultData {
    probabilities: NumericValues,
    values: NumericValues,
    probability_mass: NumericValues,
    sample_count: Option<usize>,
    group: Option<GroupKey>,
    domains: ResultDomains,
}

impl QuantileDotResult {
    /// Representative equal-probability midpoints `(i + 0.5) / k`.
    pub fn probabilities(&self) -> &NumericValues {
        &self.0.probabilities
    }

    /// Representative quantile values in displayed physical units.
    pub fn values(&self) -> &NumericValues {
        &self.0.values
    }

    /// Equal probability mass `1 / k` represented by each dot (not an observation count).
    pub fn probability_mass(&self) -> &NumericValues {
        &self.0.probability_mass
    }

    /// Original observation count for sample-derived quantiles, or `None` for supplied quantiles.
    pub fn sample_count(&self) -> Option<usize> {
        self.0.sample_count
    }

    /// Owning group key, if grouped/hued.
    pub fn group(&self) -> Option<&GroupKey> {
        self.0.group.as_ref()
    }

    /// Actual scientific result domains.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }

    /// Source relation for one quantile dot in the unique domain.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }

    /// Source relation for one quantile dot in the selected domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build(
        owner: &ElementRef,
        group: Option<&GroupKey>,
        probs_raw: Vec<f64>,
        values_raw: Vec<f64>,
        mass_raw: Vec<f64>,
        unit: Option<&Unit>,
        sample_count: Option<usize>,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<Self> {
        let keys = RawKeyValues::new("probability", probs_raw.iter().copied().map(RawKey::Float))?;
        let probabilities = numeric_column("probability", probs_raw.into_iter())?;
        let mut values = numeric_column("value", values_raw.into_iter())?;
        if let Some(u) = unit {
            values = values.unit(u)?;
        }
        let probability_mass = numeric_column("probability_mass", mass_raw.into_iter())?;

        let components = vec![
            DataComponentInfo::scientific_with_members(
                "probability",
                &DataPayload::Numeric(probabilities.clone()),
                &members,
            )?,
            DataComponentInfo::scientific_with_members(
                "value",
                &DataPayload::Numeric(values.clone()),
                &members,
            )?,
            DataComponentInfo::scientific_with_members(
                "probability_mass",
                &DataPayload::Numeric(probability_mass.clone()),
                &members,
            )?,
        ];
        let reference = DataDomainRef::scientific(owner, group);
        let info =
            DataDomainInfo::bound(reference, members.len(), None, components).with_keys(&keys);
        let mut domains = ResultDomains::default();
        domains.push_info(info, members)?;

        Ok(Self(crate::data::source::source_arc(
            QuantileDotResultData {
                probabilities,
                values,
                probability_mass,
                sample_count,
                group: group.cloned(),
                domains,
            },
        )?))
    }
}
