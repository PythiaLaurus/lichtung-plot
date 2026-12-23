//! Original supplied estimates in the actual admitted estimate domain.

use crate::{
    builder::PlotDescription,
    data::{DataPayload, DataRole, KeyValues, PlotData, RawKeyValues, SourceMembers, SourceRows},
    elements::ElementRef,
    plots::PlotKind,
    stats::{results::StatDomainInput, StatResult, SummaryField},
    Result,
};

fn result_for_slots(
    chart: &PlotDescription,
    owner: &ElementRef,
    slots: &[usize],
) -> Result<StatResult> {
    let originals = chart.primary_layer_data(&owner.declaration());
    let categories = chart
        .automatic_axis_category_values(chart.kind(), false)
        .expect("actual estimate position");
    let keys = categories.select(slots)?.key_values();
    let domain_keys = match &keys {
        KeyValues::Strings(values) => RawKeyValues::new(
            values.original_name(),
            values
                .iter()
                .map(|key| crate::data::RawKey::from(key.expect("admitted category"))),
        )?,
        KeyValues::Raw(values) => values.clone(),
    };
    let category = match keys {
        KeyValues::Strings(values) => DataPayload::Category(values),
        KeyValues::Raw(values) => DataPayload::RawKeys(values),
    };
    let mut columns = vec![(SummaryField::X.into(), category)];
    for (role, field) in [
        (DataRole::Estimate, SummaryField::Estimate),
        (DataRole::Lower, SummaryField::Lower),
        (DataRole::Upper, SummaryField::Upper),
    ] {
        if let Some(value) = originals
            .iter()
            .find(|value| value.info().role() == Some(role))
        {
            crate::data::source::reserve_source(&mut columns, 1)?;
            columns.push((
                field.into(),
                DataPayload::Numeric(value.numeric()?.select(slots)?),
            ));
        }
    }
    if let Some(statuses) = chart.estimate_status_values() {
        let retained =
            crate::data::source::collect_source(slots.iter().map(|&slot| Ok(statuses[slot])))?;
        crate::data::source::reserve_source(&mut columns, 1)?;
        columns.push((
            DataRole::EstimateStatus.into(),
            DataPayload::EstimateStatuses(retained.into()),
        ));
    }
    let inputs = crate::data::source::collect_source(
        originals
            .iter()
            .filter(|value| {
                matches!(
                    value.info().role(),
                    Some(
                        DataRole::Category
                            | DataRole::Term
                            | DataRole::Estimate
                            | DataRole::Lower
                            | DataRole::Upper
                            | DataRole::EstimateStatus
                    )
                )
            })
            .map(Ok),
    )?;
    let members = crate::data::source::collect_source(
        slots
            .iter()
            .map(|&slot| Ok(Some(SourceMembers::from_slots(&inputs, [slot])?))),
    )?;
    let rows = chart
        .source_row_map()
        .map(|rows| {
            SourceRows::new(
                slots
                    .iter()
                    .map(|&slot| rows.get(slot).expect("actual source row")),
            )
        })
        .transpose()?;
    StatResult::from_domains(
        owner,
        [StatDomainInput {
            columns,
            members,
            group: None,
            keys: Some(domain_keys),
            rows,
        }],
    )
}

impl super::PreparedEstimate {
    pub(crate) fn scientific_result(
        &self,
        chart: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<StatResult> {
        let slots =
            crate::data::source::collect_source(self.alphas.iter().map(|alpha| Ok(alpha.slot)))?;
        result_for_slots(chart, owner, &slots)
    }
}

fn prepare_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    owner: &ElementRef,
) -> Result<StatResult> {
    let slots = if chart.kind() == PlotKind::PointInterval {
        let rows = crate::plots::point_interval::prepare(chart, data)?;
        crate::data::source::collect_source(rows.iter().map(|row| Ok(row.alpha.slot)))?
    } else {
        let require_intervals = chart.kind() == PlotKind::Forest;
        let family = super::family(chart.kind());
        let _ = super::model_values(chart, data, family, require_intervals)?;
        crate::data::source::collect_source((0..data.height()).map(|row| Ok(data.row_index(row))))?
    };
    // Reading the science directly must not silently accept a malformed selector.
    chart.arm_plan()?;
    result_for_slots(chart, owner, &slots)
}

crate::orchestrator::science::stat_result_api!(PointInterval, StatResult, |source, data, layer| {
    prepare_result(source, data, layer)
});
crate::orchestrator::science::stat_result_api!(Forest, StatResult, |source, data, layer| {
    prepare_result(source, data, layer)
});
crate::orchestrator::science::stat_result_api!(Coefficient, StatResult, |source, data, layer| {
    prepare_result(source, data, layer)
});
