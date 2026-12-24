//! Actual cumulative endpoints, running balances, and original contribution domains.

use crate::{
    builder::PlotDescription,
    data::{DataPayload, DataRole, DataValue, PlotData, SourceMembers},
    elements::ElementRef,
    stats::{
        results::{numeric_column, result_keys, StatDomainInput},
        StatResult, WaterfallField,
    },
    NumericValues, Result,
};

impl super::PreparedWaterfall {
    pub(crate) fn scientific_result(
        &self,
        source: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<StatResult> {
        if self.is_stages {
            self.stages_scientific_result(source, owner)
        } else {
            self.deltas_scientific_result(source, owner)
        }
    }

    fn deltas_scientific_result(
        &self,
        source: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<StatResult> {
        let originals = source.primary_layer_data(&owner.declaration());
        let category = crate::data::select_value(&originals, DataRole::Category.into())?;
        let delta = crate::data::select_value(&originals, DataRole::Delta.into())?;
        let source_categories = source
            .automatic_axis_category_values(source.kind(), false)
            .expect("actual Waterfall category");
        let slots =
            crate::data::source::collect_source(self.spans.iter().map(|span| Ok(span.alpha.slot)))?;
        let keys = crate::data::source::collect_source(slots.iter().map(|&slot| {
            source_categories.key_at(slot).ok_or_else(|| {
                crate::Error::Render("waterfall category has no original key".into())
            })
        }))?;
        let direct = crate::data::source::collect_source(slots.iter().map(|&slot| {
            Ok(Some(SourceMembers::from_slots(
                &[&category, &delta],
                [slot],
            )?))
        }))?;
        let prefixes = SourceMembers::prefixes(&delta, &slots)?;
        let starts = crate::data::source::collect_source(
            prefixes[..slots.len()].iter().cloned().map(Some).map(Ok),
        )?;
        let ends =
            crate::data::source::collect_source(prefixes[1..].iter().cloned().map(Some).map(Ok))?;
        let point = source.estimate_unit(0);
        let difference = point.map(crate::units::Unit::difference).transpose()?;
        let measured = |values: NumericValues, unit: Option<&crate::units::Unit>| {
            if let Some(unit) = unit {
                values.with_default_unit(unit)
            } else {
                values
            }
        };
        let columns = vec![
            (
                WaterfallField::Category.into(),
                crate::data::group_key::key_column(
                    source_categories.original_name(),
                    keys.into_iter(),
                )?,
            ),
            (
                WaterfallField::Delta.into(),
                DataPayload::Numeric(measured(
                    numeric_column(
                        delta.info().name().unwrap_or("delta"),
                        self.spans.iter().map(|span| span.value.unwrap_or(0.0)),
                    )?,
                    difference.as_ref(),
                )),
            ),
        ];
        let keys = result_keys(&columns, &[WaterfallField::Category.into()])?;
        StatResult::from_domains(
            owner,
            [
                StatDomainInput {
                    columns,
                    members: direct,
                    group: None,
                    keys: Some(keys.clone()),
                    rows: None,
                },
                StatDomainInput {
                    columns: vec![(
                        WaterfallField::Start.into(),
                        DataPayload::Numeric(measured(
                            numeric_column("start", self.spans.iter().map(|span| span.start))?,
                            point,
                        )),
                    )],
                    members: starts,
                    group: None,
                    keys: Some(keys.clone()),
                    rows: None,
                },
                StatDomainInput {
                    columns: vec![(
                        WaterfallField::End.into(),
                        DataPayload::Numeric(measured(
                            numeric_column("end", self.spans.iter().map(|span| span.end))?,
                            point,
                        )),
                    )],
                    members: ends,
                    group: None,
                    keys: Some(keys),
                    rows: None,
                },
            ],
        )
    }

    fn stages_scientific_result(
        &self,
        source: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<StatResult> {
        let originals = source.primary_layer_data(&owner.declaration());
        let category = crate::data::select_value(&originals, DataRole::Category.into())?;
        let value = crate::data::select_value(&originals, DataRole::Value.into())?;
        let measure = crate::data::select_value(&originals, DataRole::Measure.into())?;
        let series = if self.series.is_empty() {
            None
        } else {
            Some(crate::data::select_value(
                &originals,
                DataRole::Series.into(),
            )?)
        };
        let baseline = crate::data::select_value(&originals, DataRole::Baseline.into()).ok();

        let source_categories = source
            .automatic_axis_category_values(source.kind(), false)
            .expect("actual Waterfall category");
        let point = source.estimate_unit(0);
        let difference = point.map(crate::units::Unit::difference).transpose()?;
        let measured = |values: NumericValues, unit: Option<&crate::units::Unit>| {
            if let Some(unit) = unit {
                values.with_default_unit(unit)
            } else {
                values
            }
        };

        let direct = crate::data::source::collect_source(self.spans.iter().map(|span| {
            let mut cols: Vec<&DataValue> = vec![&category, &measure];
            if let Some(s) = series.as_ref() {
                cols.push(s);
            }
            if span.value.is_some() {
                cols.push(&value);
            }
            if let Some(b) = baseline.as_ref() {
                cols.push(b);
            }
            Ok(Some(SourceMembers::from_slots(&cols, [span.alpha.slot])?))
        }))?;

        // Accumulate each series's absolute-reset segments ONCE via
        // `SourceMembers::prefixes` so every prefix shares one backing
        // `Arc<[SourceMember]>` with `member_limit` (O(n) time & memory).
        let mut segment_prefixes: Vec<Vec<(usize, Vec<SourceMembers>)>> = Vec::new();
        crate::data::source::reserve_source(&mut segment_prefixes, self.series_value_slots.len())?;
        for (slots, seg_starts) in self
            .series_value_slots
            .iter()
            .zip(&self.series_segment_starts)
        {
            let mut by_start = Vec::new();
            crate::data::source::reserve_source(&mut by_start, seg_starts.len())?;
            for (idx, &start) in seg_starts.iter().enumerate() {
                crate::operation::check()?;
                let end = seg_starts.get(idx + 1).copied().unwrap_or(slots.len());
                if start < end {
                    let prefixes = SourceMembers::prefixes(&value, &slots[start..end])?;
                    by_start.push((start, prefixes));
                }
            }
            segment_prefixes.push(by_start);
        }

        let empty = SourceMembers::empty();
        let lookup_prefix = |series_index: usize, (lo, hi): (usize, usize)| -> &SourceMembers {
            if lo == hi {
                return &empty;
            }
            let segments = &segment_prefixes[series_index];
            let seg_idx = segments
                .binary_search_by_key(&lo, |(start, _)| *start)
                .expect("prepared segment start");
            &segments[seg_idx].1[hi - lo]
        };

        let mut start_members = Vec::new();
        let mut end_members = Vec::new();
        let mut balance_members = Vec::new();
        crate::data::source::reserve_source(&mut start_members, self.spans.len())?;
        crate::data::source::reserve_source(&mut end_members, self.spans.len())?;
        crate::data::source::reserve_source(&mut balance_members, self.spans.len())?;

        for span in &self.spans {
            crate::operation::check()?;
            let start_prefix = lookup_prefix(span.series_index, span.start_member_range);
            let end_prefix = lookup_prefix(span.series_index, span.end_member_range);
            if let Some(b) = baseline.as_ref() {
                let base_row = SourceMembers::from_slots(&[b], [span.alpha.slot])?;
                let same_obs_at_end = span.measure != crate::spec::WaterfallMeasure::Total
                    && end_prefix.matches_trailing_observation(&base_row);
                let start_rel =
                    if span.measure == crate::spec::WaterfallMeasure::Relative && same_obs_at_end {
                        // Same-column relative: start_prefix + current-row base == end_prefix.
                        end_prefix.clone()
                    } else if start_prefix.entries().is_empty() {
                        base_row.clone()
                    } else {
                        SourceMembers::concatenate(&[
                            Some(start_prefix.clone()),
                            Some(base_row.clone()),
                        ])?
                        .unwrap_or_else(|| start_prefix.clone())
                    };
                let end_rel = if same_obs_at_end {
                    // Same-source same-observation deduplication at the current row.
                    end_prefix.clone()
                } else if end_prefix.entries().is_empty() {
                    base_row
                } else {
                    SourceMembers::concatenate(&[Some(end_prefix.clone()), Some(base_row)])?
                        .unwrap_or_else(|| end_prefix.clone())
                };
                start_members.push(Some(start_rel));
                end_members.push(Some(end_rel));
            } else {
                start_members.push(Some(start_prefix.clone()));
                end_members.push(Some(end_prefix.clone()));
            }
            balance_members.push(Some(end_prefix.clone()));
        }

        let mut direct_columns = vec![(
            WaterfallField::Category.into(),
            crate::data::group_key::key_column(
                source_categories.original_name(),
                self.spans.iter().map(|span| span.stage_key.clone()),
            )?,
        )];
        let mut key_fields = vec![WaterfallField::Category.into()];
        if let Some(series_col) = source.series_values() {
            direct_columns.push((
                WaterfallField::Series.into(),
                crate::data::group_key::key_column(
                    series_col.original_name(),
                    self.spans
                        .iter()
                        .map(|span| span.series_key.clone().expect("series key present")),
                )?,
            ));
            key_fields.push(WaterfallField::Series.into());
        }
        direct_columns.push((
            WaterfallField::Measure.into(),
            DataPayload::Measures(std::sync::Arc::from(
                self.spans
                    .iter()
                    .map(|span| span.measure)
                    .collect::<Vec<_>>(),
            )),
        ));
        let value_col = NumericValues::nullable(
            value.info().name().unwrap_or("value"),
            self.spans.iter().map(|span| span.value),
        );
        direct_columns.push((
            WaterfallField::Value.into(),
            DataPayload::Numeric(measured(value_col, difference.as_ref())),
        ));
        direct_columns.push((
            WaterfallField::Baseline.into(),
            DataPayload::Numeric(measured(
                numeric_column(
                    baseline
                        .as_ref()
                        .and_then(|b| b.info().name())
                        .unwrap_or("baseline"),
                    self.spans.iter().map(|span| span.base),
                )?,
                point,
            )),
        ));

        let keys = result_keys(&direct_columns, &key_fields)?;
        StatResult::from_domains(
            owner,
            [
                StatDomainInput {
                    columns: direct_columns,
                    members: direct,
                    group: None,
                    keys: Some(keys.clone()),
                    rows: None,
                },
                StatDomainInput {
                    columns: vec![(
                        WaterfallField::Start.into(),
                        DataPayload::Numeric(measured(
                            numeric_column("start", self.spans.iter().map(|span| span.start))?,
                            point,
                        )),
                    )],
                    members: start_members,
                    group: None,
                    keys: Some(keys.clone()),
                    rows: None,
                },
                StatDomainInput {
                    columns: vec![(
                        WaterfallField::End.into(),
                        DataPayload::Numeric(measured(
                            numeric_column("end", self.spans.iter().map(|span| span.end))?,
                            point,
                        )),
                    )],
                    members: end_members,
                    group: None,
                    keys: Some(keys.clone()),
                    rows: None,
                },
                StatDomainInput {
                    columns: vec![(
                        WaterfallField::Balance.into(),
                        DataPayload::Numeric(measured(
                            numeric_column("balance", self.spans.iter().map(|span| span.balance))?,
                            difference.as_ref(),
                        )),
                    )],
                    members: balance_members,
                    group: None,
                    keys: Some(keys),
                    rows: None,
                },
            ],
        )
    }
}

fn prepare_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    owner: &ElementRef,
) -> Result<StatResult> {
    super::prepare(chart, data)?
        .0
        .scientific_result(chart, owner)
}

crate::orchestrator::science::stat_result_api!(Waterfall, StatResult, |source, data, layer| {
    prepare_result(source, data, layer)
});
