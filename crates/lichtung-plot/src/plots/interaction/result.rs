//! Scientific readback of the admitted, supplied interaction cells.

use crate::{
    builder::PlotDescription,
    data::{DataPayload, DataRole, PlotData, SourceMembers},
    elements::ElementRef,
    stats::{
        results::{numeric_column, result_keys, StatDomainInput},
        StatResult, SummaryField,
    },
    Result,
};

impl super::PreparedInteraction {
    pub(crate) fn scientific_result(
        &self,
        chart: &PlotDescription,
        owner: &ElementRef,
        conditions: &[String],
    ) -> Result<StatResult> {
        let originals = chart.primary_layer_data(&owner.declaration());
        let condition = crate::data::select_value(&originals, DataRole::Condition.into())?;
        let keys = crate::significance::category_keys(chart, true, conditions)?;
        let cells = || self.traces.iter().flat_map(|trace| &trace.cells);
        let mut columns = vec![
            (
                SummaryField::X.into(),
                crate::data::group_key::key_column(
                    condition.info().name().unwrap_or("condition"),
                    cells().map(|cell| keys[cell.condition].clone()),
                )?,
            ),
            (
                SummaryField::Estimate.into(),
                DataPayload::Numeric(numeric_column(
                    "estimate",
                    cells().map(|cell| cell.estimate),
                )?),
            ),
            (
                SummaryField::Lower.into(),
                DataPayload::Numeric(numeric_column("lower", cells().map(|cell| cell.lower))?),
            ),
            (
                SummaryField::Upper.into(),
                DataPayload::Numeric(numeric_column("upper", cells().map(|cell| cell.upper))?),
            ),
        ];
        for (field, channel) in [
            (SummaryField::Group, chart.legend_group_values()),
            (SummaryField::Hue, chart.legend_hue_values()),
        ] {
            if let Some(values) = channel {
                let keys = crate::data::source::collect_source(self.traces.iter().map(|trace| {
                    let level = match field {
                        SummaryField::Group => trace.identity.group.as_deref(),
                        _ => trace.identity.hue.as_deref(),
                    }
                    .expect("actual trace channel");
                    values.key_for_level(level).ok_or_else(|| {
                        crate::Error::Render("interaction trace has no original key".into())
                    })
                }))?;
                let keys = self
                    .traces
                    .iter()
                    .zip(keys)
                    .flat_map(|(trace, key)| std::iter::repeat_n(key, trace.cells.len()));
                crate::data::source::reserve_source(&mut columns, 1)?;
                columns.push((
                    field.into(),
                    crate::data::group_key::key_column(values.original_name(), keys)?,
                ));
            }
        }
        let inputs = originals
            .iter()
            .filter(|value| {
                matches!(
                    value.info().role(),
                    Some(
                        DataRole::Condition
                            | DataRole::Estimate
                            | DataRole::Lower
                            | DataRole::Upper
                            | DataRole::Group
                            | DataRole::Hue
                    )
                )
            })
            .collect::<Vec<_>>();
        let members = crate::data::source::collect_source(
            cells().map(|cell| Ok(Some(SourceMembers::from_slots(&inputs, [cell.alpha.slot])?))),
        )?;
        let mut key_fields = vec![SummaryField::X.into(), SummaryField::Group.into()];
        if chart.legend_hue_values().is_some() && !chart.same_group_hue_field() {
            key_fields.push(SummaryField::Hue.into());
        }
        chart.measure_summary(1, &mut columns);
        let keys = result_keys(&columns, &key_fields)?;
        StatResult::from_domains(
            owner,
            [StatDomainInput {
                columns,
                members,
                group: None,
                keys: Some(keys),
                rows: None,
            }],
        )
    }
}

fn prepare_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    owner: &ElementRef,
) -> Result<StatResult> {
    let parent = if data.is_full_plot() {
        None
    } else {
        Some(crate::data::observed_source_collectives(
            chart,
            "interaction",
        )?)
    };
    let (marks, conditions) = super::prepare(chart, data, parent.as_ref(), None)?;
    marks.scientific_result(chart, owner, &conditions)
}

crate::orchestrator::science::stat_result_api!(Interaction, StatResult, |source, data, layer| {
    prepare_result(source, data, layer)
});
