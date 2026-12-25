//! Original supplied estimates in the actual admitted estimate domain.

use crate::{
    builder::PlotDescription,
    data::{DataPayload, DataRole, KeyValues, PlotData, SourceMembers, SourceRows},
    elements::ElementRef,
    plots::PlotKind,
    stats::{results::StatDomainInput, IntervalField, StatResult, SummaryField},
    NumericValues, Result,
};

#[expect(
    clippy::too_many_lines,
    reason = "constructs summary and optional multi-level interval domains in one aligned pass"
)]
fn result_for_slots(
    chart: &PlotDescription,
    owner: &ElementRef,
    slots: &[usize],
) -> Result<StatResult> {
    let originals = chart.primary_layer_data(&owner.declaration());
    let category = if let Some((positions, _)) = chart.input_ref().positions() {
        crate::stats::select_axis(positions.values(), slots)?
    } else {
        let categories = chart
            .automatic_axis_category_values(chart.kind(), false)
            .expect("actual estimate position");
        match categories.select(slots)?.key_values() {
            KeyValues::Strings(values) => DataPayload::Category(values),
            KeyValues::Raw(values) => DataPayload::RawKeys(values),
        }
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
    let domain_keys = crate::stats::results::result_keys(&columns, &[SummaryField::X.into()])?;
    let summary_domain = StatDomainInput {
        columns,
        members,
        group: None,
        keys: Some(domain_keys),
        rows,
    };
    if let Some(bands) = chart.interval_bands() {
        let levels = bands.level_values()?;
        let iv_obs_inputs = crate::data::source::collect_source(
            originals
                .iter()
                .filter(|value| {
                    matches!(
                        value.info().role(),
                        Some(
                            DataRole::Category
                                | DataRole::FacetRow
                                | DataRole::FacetColumn
                                | DataRole::FacetWrap
                        )
                    )
                })
                .map(Ok),
        )?;
        let intervals_dv = originals
            .iter()
            .find(|value| value.info().role() == Some(DataRole::Intervals))
            .ok_or_else(|| {
                crate::Error::Render(
                    "point_interval result: missing DataRole::Intervals declaration".into(),
                )
            })?;
        let mut iv_slots = Vec::new();
        let mut iv_levels = Vec::new();
        let mut iv_lowers = Vec::new();
        let mut iv_uppers = Vec::new();
        let mut iv_members = Vec::new();
        let statuses = chart.estimate_status_values();
        for &slot in slots {
            if statuses.is_some_and(|s| s[slot] == crate::spec::EstimateStatus::NotEstimable) {
                continue;
            }
            for (li, &level) in levels.iter().enumerate() {
                if let Some((lo, hi)) = bands.bounds_at(li, slot).flatten() {
                    crate::data::source::reserve_source(&mut iv_slots, 1)?;
                    crate::data::source::reserve_source(&mut iv_levels, 1)?;
                    crate::data::source::reserve_source(&mut iv_lowers, 1)?;
                    crate::data::source::reserve_source(&mut iv_uppers, 1)?;
                    crate::data::source::reserve_source(&mut iv_members, 1)?;
                    iv_slots.push(slot);
                    iv_levels.push(level);
                    iv_lowers.push(lo);
                    iv_uppers.push(hi);
                    iv_members.push(Some(SourceMembers::for_interval_level(
                        &iv_obs_inputs,
                        intervals_dv,
                        bands,
                        li,
                        &[slot],
                    )?));
                }
            }
        }
        let iv_category = if let Some((positions, _)) = chart.input_ref().positions() {
            crate::stats::select_axis(positions.values(), &iv_slots)?
        } else {
            let categories = chart
                .automatic_axis_category_values(chart.kind(), false)
                .expect("actual estimate position");
            match categories.select(&iv_slots)?.key_values() {
                KeyValues::Strings(values) => DataPayload::Category(values),
                KeyValues::Raw(values) => DataPayload::RawKeys(values),
            }
        };
        let mut lower_col = NumericValues::new("lower", iv_lowers);
        let mut upper_col = NumericValues::new("upper", iv_uppers);
        let effective_unit = bands
            .get_unit()
            .cloned()
            .or_else(|| chart.source_unit(0).cloned());
        if let Some(unit) = effective_unit {
            lower_col = lower_col.unit(unit.clone())?;
            upper_col = upper_col.unit(unit)?;
        }
        let iv_columns = vec![
            (IntervalField::X.into(), iv_category),
            (
                IntervalField::Level.into(),
                DataPayload::Numeric(NumericValues::new("level", iv_levels)),
            ),
            (IntervalField::Lower.into(), DataPayload::Numeric(lower_col)),
            (IntervalField::Upper.into(), DataPayload::Numeric(upper_col)),
        ];
        let iv_keys = crate::stats::results::result_keys(
            &iv_columns,
            &[IntervalField::X.into(), IntervalField::Level.into()],
        )?;
        return StatResult::from_domains(
            owner,
            [
                summary_domain,
                StatDomainInput {
                    columns: iv_columns,
                    members: iv_members,
                    group: None,
                    keys: Some(iv_keys),
                    rows: None,
                },
            ],
        );
    }
    StatResult::from_domains(owner, [summary_domain])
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
