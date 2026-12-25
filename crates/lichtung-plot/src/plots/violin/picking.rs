//! Both profile renderers use the selected node slots. Auxiliary tables have
//! independent row orders and IDs, even when a column name is shared.
use super::PreparedViolinProfile;
use crate::{
    builder::PlotDescription,
    data::{
        source::source_arc, DataDomainInfo, DataRole, DataValue, DomainSlot, GroupKey,
        SourceMembers, SourceRows,
    },
    elements::{primary_emit::PrimaryMarkTag, ElementRole, MemberKey},
    input::samples::SampleSources,
    plots::categorical_distribution::picked_role,
    spec::PlotMeasureContext,
    Error, Result,
};
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub(super) struct ProfileSlots {
    pub nodes: Vec<usize>,
    pub summary: Option<usize>,
    pub mean: Option<usize>,
    pub extrema: Option<usize>,
    pub quantiles: Vec<usize>,
}

pub(crate) struct ProfileSources<'a> {
    chart: &'a PlotDescription,
    samples: Option<SampleSources>,
    curves: Option<DataValue>,
    observation_domain: Option<Arc<DataDomainInfo>>,
}

impl<'a> ProfileSources<'a> {
    pub(crate) fn new(
        chart: &'a PlotDescription,
        context: &PlotMeasureContext<'_, '_>,
    ) -> Result<Self> {
        let supplied = chart.supplied_profiles_input();
        let (samples, curves) = if supplied.is_some() {
            (None, picked_role(context, DataRole::Curves)?)
        } else {
            (SampleSources::for_picking(context)?, None)
        };
        let observation_domain = curves
            .as_ref()
            .filter(|_| supplied.is_some_and(|p| p.get_observations().is_some()))
            .map(|v| {
                source_arc(
                    v.info()
                        .bound_domain(DomainSlot::ProfileObservations)?
                        .clone(),
                )
            })
            .transpose()?;
        Ok(Self {
            chart,
            samples,
            curves,
            observation_domain,
        })
    }

    pub(crate) fn body(
        &self,
        p: &PreparedViolinProfile,
        role: ElementRole,
    ) -> Result<(PrimaryMarkTag, GroupKey)> {
        let mut tag = PrimaryMarkTag::role(role);
        let key = if let Some(profiles) = self.chart.supplied_profiles_input() {
            let nodes = &p.slots.nodes;
            let first = *nodes
                .first()
                .ok_or_else(|| Error::Render("missing supplied profile node".into()))?;
            let key = profiles.groups().keys()[first].clone();
            if let Some(curves) = &self.curves {
                let domain = curves.info().bound_domain(DomainSlot::ProfileCurves)?;
                tag.source_members = Some(source_arc(SourceMembers::from_domains(
                    &[domain],
                    nodes.iter().copied(),
                )?)?);
                tag.member_rows = self
                    .chart
                    .source_row_map()
                    .map(|ids| source_arc(ids.select(nodes)?))
                    .transpose()?;
            }
            key
        } else {
            let obs = p
                .observations
                .as_deref()
                .ok_or_else(|| Error::Render("missing profile observations".into()))?;
            tag.source_members = self
                .samples
                .as_ref()
                .map(|samples| samples.shared(obs.iter().map(|o| o.alpha.slot)))
                .transpose()?;
            if self.samples.is_some() && self.chart.source_row_map().is_some() {
                tag.member_rows = Some(source_arc(SourceRows::new(
                    obs.iter().map(|o| o.alpha.source_row),
                )?)?);
            }
            obs.first()
                .and_then(|o| self.chart.distribution_aggregate_key(o.alpha.slot))
                .ok_or_else(|| Error::Render("missing profile group".into()))?
        };
        // A sampled violin series shares a selector across categories. Its
        // aggregate member always identifies the complete observed pair.
        let group =
            if role == ElementRole::ViolinBody && self.chart.supplied_profiles_input().is_none() {
                GroupKey::single(p.series_key.as_ref().unwrap_or(&p.category_key).clone())
            } else {
                key.clone()
            };
        tag.member_key = Some(MemberKey::aggregate(key.clone())?);
        Ok((tag.with_group(Some(group)), key))
    }

    pub(super) fn observation_rows(&self) -> Option<&SourceRows> {
        match self.chart.supplied_profiles_input() {
            Some(curves) => curves.get_observations()?.source_rows(),
            None => self.chart.source_row_map(),
        }
    }

    pub(super) fn observation(&self, role: ElementRole, group: Option<GroupKey>) -> PrimaryMarkTag {
        let mut tag = PrimaryMarkTag::role(role).with_group(group);
        tag.point_domain.clone_from(&self.observation_domain);
        tag
    }

    pub(super) fn cue(
        &self,
        body: &PrimaryMarkTag,
        role: ElementRole,
        domain: DomainSlot,
        row: Option<usize>,
    ) -> Result<PrimaryMarkTag> {
        let mut tag = PrimaryMarkTag::role(role).with_group(body.group_key.clone());
        tag.member_key.clone_from(&body.member_key);
        if let Some(input) = &self.curves {
            let row =
                row.ok_or_else(|| Error::Render(format!("missing {domain:?} slot").into()))?;
            let source = input.info().bound_domain(domain)?;
            tag.source_members = input
                .members_in(source.reference(), row)?
                .map(source_arc)
                .transpose()?;
        } else {
            tag.source_members.clone_from(&body.source_members);
        }
        Ok(tag)
    }
}
