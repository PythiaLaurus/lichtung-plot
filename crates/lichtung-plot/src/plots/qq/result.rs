//! Actual normal probability pairs and their original sample relations.

use std::sync::Arc;

use crate::{
    data::{
        DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, DataRole, MemberAddress,
        SourceMembers,
    },
    elements::ElementRef,
    stats::results::{numeric_column, ResultDomains},
    NumericValues, Result,
};

/// A probability plot's ordered scientific pairs and reference parameters.
#[derive(Debug, Clone)]
pub struct ProbabilityPlotResult(Arc<ProbabilityData>);

#[derive(Debug)]
struct ProbabilityData {
    plotting_positions: NumericValues,
    theoretical: NumericValues,
    observed: NumericValues,
    reference_line: Option<(f64, f64)>,
    reference_mode: crate::plots::QqLine,
    domains: ResultDomains,
}

impl ProbabilityPlotResult {
    /// Actual plotting positions (probabilities in increasing order).
    pub fn plotting_positions(&self) -> &NumericValues {
        &self.0.plotting_positions
    }
    /// Standard-normal theoretical quantiles at the actual positions.
    pub fn theoretical(&self) -> &NumericValues {
        &self.0.theoretical
    }
    /// Actual observed values in their paired quantile order.
    pub fn observed(&self) -> &NumericValues {
        &self.0.observed
    }
    /// Actual reference line as (slope, intercept), if selected.
    pub fn reference_line(&self) -> Option<(f64, f64)> {
        self.0.reference_line
    }
    /// Reference-line policy used in this preparation.
    pub fn reference_mode(&self) -> crate::plots::QqLine {
        self.0.reference_mode
    }
    /// The actual quantile pair domain.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }
    /// Original observation paired with this plotting position.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }
    /// Original observation in this actual result domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }
}

impl super::PreparedQq {
    pub(crate) fn scientific_result(
        &self,
        source: &crate::builder::PlotDescription,
        owner: &ElementRef,
    ) -> Result<ProbabilityPlotResult> {
        let originals = source.primary_layer_data(&owner.declaration());
        let samples = crate::data::select_value(&originals, DataRole::Value.into())?;
        let plotting_positions = numeric_column(
            "plotting_position",
            self.positions
                .as_ref()
                .expect("actual captured plotting positions")
                .iter()
                .copied(),
        )?;
        let theoretical = numeric_column("theoretical", self.theoretical.iter().copied())?;
        let slots = crate::data::source::collect_source(
            self.alphas.iter().map(|observation| Ok(observation.slot)),
        )?;
        let mut observed = samples.numeric()?.select(&slots)?;
        if let Some(unit) = source.estimate_unit(1) {
            observed = observed.measured_result(self.observed.iter().copied(), unit)?;
        }
        let members = crate::data::source::collect_source(self.alphas.iter().map(|observation| {
            Ok(Some(SourceMembers::from_slots(
                &[&samples],
                [observation.slot],
            )?))
        }))?;
        let components = crate::data::source::collect_source(
            [
                ("plotting_positions", &plotting_positions),
                ("theoretical", &theoretical),
                ("observed", &observed),
            ]
            .into_iter()
            .map(|(name, value)| {
                DataComponentInfo::scientific_with_members(
                    name,
                    &DataPayload::Numeric(value.clone()),
                    &members,
                )
            }),
        )?;
        let mut domains = ResultDomains::default();
        domains.push(owner, None, components, members)?;
        Ok(ProbabilityPlotResult(crate::data::source::source_arc(
            ProbabilityData {
                plotting_positions,
                theoretical,
                observed,
                reference_line: self.line.map(|line| (line.slope, line.intercept)),
                reference_mode: source.qq_line_spec(),
                domains,
            },
        )?))
    }
}

crate::orchestrator::science::stat_result_api!(Qq, ProbabilityPlotResult, |source, data, layer| {
    super::PreparedQq::new(source, data)?.scientific_result(source, layer)
});
