//! Owning observations with actual group and original source relations.

use std::sync::Arc;

use super::{
    DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, GroupKeys, MemberAddress,
    SourceMembers, SourceRows,
};
use crate::{elements::ElementRef, stats::results::ResultDomains, NumericValues, Result};

/// An actual independent domain of grouped observations.
#[derive(Debug, Clone)]
pub struct GroupedObservations(Arc<ObservationData>);

#[derive(Debug)]
struct ObservationData {
    groups: GroupKeys,
    values: NumericValues,
    source_rows: Option<SourceRows>,
    domains: ResultDomains,
}

impl GroupedObservations {
    /// Construct an independent domain of caller-supplied grouped observations.
    pub fn new(
        groups: GroupKeys,
        values: NumericValues,
        source_rows: Option<SourceRows>,
    ) -> Result<Self> {
        if groups.len() != values.len() {
            return Err(crate::Error::Data(
                format!(
                    "observations: group keys length ({}) differs from values length ({})",
                    groups.len(),
                    values.len()
                )
                .into(),
            ));
        }
        if let Some(rows) = &source_rows {
            if rows.len() != values.len() {
                return Err(crate::Error::Data(
                    format!(
                        "observations: source_rows length ({}) differs from values length ({})",
                        rows.len(),
                        values.len()
                    )
                    .into(),
                ));
            }
        }
        for row in 0..values.len() {
            match values.get(row).flatten() {
                Some(v) if v.is_finite() => {}
                Some(v) => {
                    return Err(crate::Error::Data(
                        format!("observations: non-finite value {v} at row {row}").into(),
                    ));
                }
                None => {
                    return Err(crate::Error::Data(
                        format!("observations: missing value at row {row}").into(),
                    ));
                }
            }
        }
        Ok(Self(super::source::source_arc(ObservationData {
            groups,
            values,
            source_rows,
            domains: ResultDomains::default(),
        })?))
    }

    /// Actual original group keys per observation.
    pub fn groups(&self) -> &GroupKeys {
        &self.0.groups
    }
    /// Actual original observation values.
    pub fn values(&self) -> &NumericValues {
        &self.0.values
    }
    /// Exact supplied record IDs, if present.
    pub fn source_rows(&self) -> Option<&SourceRows> {
        self.0.source_rows.as_ref()
    }
    /// Actual observation domain.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }
    /// Read one actual observation's original relation.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }
    /// Read a member within a specified actual observation domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }
    pub(crate) fn result_domains(&self) -> &ResultDomains {
        &self.0.domains
    }
    pub(crate) fn from_result(
        owner: &ElementRef,
        groups: GroupKeys,
        values: NumericValues,
        source_rows: Option<SourceRows>,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<Self> {
        let mut components = groups.components()?;
        super::source::reserve_source(&mut components, 1)?;
        components.push(DataComponentInfo::captured(
            "values",
            &DataPayload::Numeric(values.clone()),
        )?);
        let mut domains = ResultDomains::default();
        domains.push_info(
            DataDomainInfo::bound(
                DataDomainRef::scientific(owner, None),
                values.len(),
                source_rows.as_ref(),
                components,
            ),
            members,
        )?;
        Ok(Self(super::source::source_arc(ObservationData {
            groups,
            values,
            source_rows,
            domains,
        })?))
    }
}
