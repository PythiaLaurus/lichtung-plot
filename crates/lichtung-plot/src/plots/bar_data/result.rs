//! The actual category/series reductions, independent of bar placement.

use super::{BarMode, PreparedBars};
use crate::{
    builder::PlotDescription,
    data::{DataPayload, DataRole, ExactInteger, IntegerValues, PlotData, SourceMembers},
    elements::ElementRef,
    stats::{
        results::{nullable_column, numeric_column, result_keys, StatDomainInput},
        StatResult, SummaryField,
    },
    Result,
};

fn source_roles(originals: &[crate::data::DataValue]) -> Vec<&crate::data::DataValue> {
    originals
        .iter()
        .filter(|value| {
            matches!(
                value.info().role(),
                Some(
                    DataRole::Category
                        | DataRole::Series
                        | DataRole::Samples
                        | DataRole::Estimate
                        | DataRole::Value
                        | DataRole::Lower
                        | DataRole::Upper
                        | DataRole::Weights
                        | DataRole::SamplingUnits
                )
            )
        })
        .collect()
}

#[derive(Debug)]
pub(crate) struct BarMembers {
    pub(super) rows: Option<std::sync::Arc<crate::data::SourceRows>>,
    pub(super) members: std::sync::Arc<SourceMembers>,
}

impl PreparedBars {
    pub(crate) fn pick_members(
        &self,
        context: &crate::spec::PlotMeasureContext<'_, '_>,
    ) -> Result<Vec<BarMembers>> {
        let registered = context.registered;
        let chart = registered.source;
        if context.operation.pick_collector.is_none()
            || !chart.primary_present_spec()
            || !chart
                .bar_input()
                .is_some_and(crate::plots::BarInput::is_samples)
        {
            return Ok(Vec::new());
        }
        let owner =
            crate::orchestrator::science::primary(registered, &registered.scope.panel_path())?;
        let originals = chart.primary_layer_data(&owner.declaration());
        let roles = source_roles(&originals);
        let data = context.data()?;
        crate::data::source::collect_source(self.bars.iter().map(|bar| {
            let capture = bar
                .scientific
                .as_ref()
                .expect("sample pick captures the reduction");
            let slots = crate::data::source::collect_source(
                capture.slots.iter().map(|&i| Ok(data.row_index(i))),
            )?;
            let rows = chart
                .source_row_map()
                .map(|ids| crate::data::source::source_arc(ids.select(&slots)?))
                .transpose()?;
            let members =
                crate::data::source::source_arc(SourceMembers::from_slots(&roles, slots)?)?;
            Ok(BarMembers { rows, members })
        }))
    }
}

impl PreparedBars {
    #[expect(
        clippy::too_many_lines,
        reason = "one actual bar result retains the selected fields and original cell relations"
    )]
    pub(crate) fn scientific_result(
        &self,
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        owner: &ElementRef,
        categories: &[String],
        series: &[String],
    ) -> Result<StatResult> {
        let originals = chart.primary_layer_data(&owner.declaration());
        let (positions, side) = chart.input_ref().positions().expect("bar positions");
        let mut columns = Vec::new();
        crate::data::source::reserve_source(&mut columns, 7)?;
        let position_column = if matches!(
            positions.values(),
            crate::data::AxisValues::Category(_) | crate::data::AxisValues::Keys(_)
        ) {
            let keys = crate::significance::category_keys(chart, side == 0, categories)?;
            crate::data::group_key::key_column(
                positions.values().name(),
                self.bars.iter().map(|bar| keys[bar.category_index].clone()),
            )?
        } else {
            let slots = crate::data::source::collect_source(self.bars.iter().map(|bar| {
                let cell = bar.scientific.as_ref().expect("observed bar reduction");
                Ok(data.row_index(cell.slots[0]))
            }))?;
            crate::stats::select_axis(positions.values(), &slots)?
        };
        columns.push((SummaryField::X.into(), position_column));
        if !series.is_empty() {
            let keys = crate::significance::series_keys(chart, series)?;
            let name = chart
                .legend_group_values()
                .map_or("series", crate::CategoryValues::original_name);
            columns.push((
                SummaryField::Group.into(),
                crate::data::group_key::key_column(
                    name,
                    self.bars
                        .iter()
                        .map(|bar| keys[bar.series_index.expect("actual series")].clone()),
                )?,
            ));
        }
        let source_roles = source_roles(&originals);
        columns.push((
            SummaryField::Estimate.into(),
            DataPayload::Numeric(numeric_column(
                "estimate",
                self.bars.iter().map(|bar| {
                    bar.scientific
                        .as_ref()
                        .expect("actual captured reduction")
                        .value
                }),
            )?),
        ));
        let has_bounds = chart.bar_bound_cols().is_some()
            || chart
                .bar_input()
                .and_then(crate::plots::BarInput::error_bar)
                .is_some_and(|error| !matches!(error.kind(), crate::spec::ErrorBarKind::Hidden));
        if has_bounds {
            columns.push((
                SummaryField::Lower.into(),
                DataPayload::Numeric(nullable_column(
                    "lower",
                    self.bars
                        .iter()
                        .map(|bar| bar.interval.map(|(lower, _)| lower)),
                )?),
            ));
            columns.push((
                SummaryField::Upper.into(),
                DataPayload::Numeric(nullable_column(
                    "upper",
                    self.bars
                        .iter()
                        .map(|bar| bar.interval.map(|(_, upper)| upper)),
                )?),
            ));
        }
        if super::mode(chart) == BarMode::Stacked
            || chart
                .bar_input()
                .is_some_and(crate::plots::BarInput::is_samples)
        {
            let counts = IntegerValues::new(
                "n",
                self.bars.iter().map(|bar| {
                    ExactInteger::from(
                        bar.scientific
                            .as_ref()
                            .expect("actual captured reduction")
                            .slots
                            .len(),
                    )
                }),
            )?;
            columns.push((SummaryField::N.into(), DataPayload::Integer(counts)));
        }
        if let Some(weights) = chart.bar_input().and_then(crate::plots::BarInput::weights) {
            let cells = self.bars.iter().map(|bar| {
                let capture = bar.scientific.as_ref().expect("actual captured reduction");
                let rows = crate::data::source::collect_source(
                    capture.slots.iter().map(|&i| Ok(data.row_index(i))),
                )?;
                weights.select(&rows)
            });
            let sums = match weights {
                crate::stats::FitWeights::Frequency(_) => DataPayload::Integer(IntegerValues::new(
                    "weight_sum",
                    crate::data::source::collect_source(cells.map(|cell| cell?.frequency_sum()))?,
                )?),
                crate::stats::FitWeights::Numeric(_) => DataPayload::Numeric(numeric_column(
                    "weight_sum",
                    crate::data::source::collect_source(cells.map(|cell| cell?.numeric_sum()))?
                        .into_iter(),
                )?),
            };
            columns.push((SummaryField::WeightSum.into(), sums));
        }
        let members = crate::data::source::collect_source(self.bars.iter().map(|bar| {
            let capture = bar.scientific.as_ref().expect("actual captured reduction");
            Ok(Some(SourceMembers::from_slots(
                &source_roles,
                capture.slots.iter().map(|&row| data.row_index(row)),
            )?))
        }))?;
        let mut key_fields = vec![SummaryField::X.into()];
        if !series.is_empty() {
            key_fields.push(SummaryField::Group.into());
        }
        chart.measure_summary(super::measurements::value_axis(chart), &mut columns);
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
    source: &PlotDescription,
    data: PlotData<'_, '_>,
    layer: &ElementRef,
) -> Result<StatResult> {
    let parent = if data.is_full_plot() {
        None
    } else {
        Some(crate::data::observed_source_collectives(
            source,
            "bar facet channels",
        )?)
    };
    let facet = parent.as_ref().map(|parent| crate::data::FacetAxisSources {
        hues: Some(&parent.hue_levels),
        groups: Some(&parent.group_levels),
        conditions: None,
    });
    let (marks, categories, series, _) =
        super::prepare_core(source, data, super::mode(source), facet)?;
    marks.scientific_result(source, data, layer, &categories, &series)
}

crate::orchestrator::science::stat_result_api!(Bar, StatResult, |source, data, layer| {
    prepare_result(source, data, layer)
});
crate::orchestrator::science::stat_result_api!(HorizontalBar, StatResult, |source, data, layer| {
    prepare_result(source, data, layer)
});
crate::orchestrator::science::stat_result_api!(StackedBar, StatResult, |source, data, layer| {
    prepare_result(source, data, layer)
});
crate::orchestrator::science::stat_result_api!(
    StackedHorizontalBar,
    StatResult,
    |source, data, layer| prepare_result(source, data, layer)
);
