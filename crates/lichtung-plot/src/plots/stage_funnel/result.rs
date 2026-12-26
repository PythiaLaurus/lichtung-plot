//! Same-operation scientific result readback for `StageFunnel`.

use std::sync::Arc;

use crate::{
    builder::PlotDescription,
    data::{
        DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, DataRole, DataValue,
        MemberAddress, RawKey, RawKeyValues, SourceMembers,
    },
    elements::ElementRef,
    spec::StageFunnelEncoding,
    stats::results::{numeric_column, ResultDomains},
    units::Unit,
    NumericValues, Result,
};

/// Actual prepared stage values, per-series ratios, normalized geometry, and source
/// membership produced by a single `StageFunnel` preparation.
#[derive(Debug, Clone)]
pub struct StageFunnelResult(Arc<StageFunnelResultData>);

#[derive(Debug)]
struct StageFunnelResultData {
    encoding: StageFunnelEncoding,
    stages: RawKeyValues,
    series: Option<RawKeyValues>,
    values: NumericValues,
    ratio_to_initial: NumericValues,
    ratio_to_previous: NumericValues,
    ratio_to_total: NumericValues,
    top_widths: NumericValues,
    bottom_widths: NumericValues,
    heights: NumericValues,
    area_shares: NumericValues,
    domains: ResultDomains,
}

impl StageFunnelResult {
    /// Active visual encoding (`Width` or `Area`) used to solve geometry.
    #[must_use]
    pub fn encoding(&self) -> StageFunnelEncoding {
        self.0.encoding
    }

    /// Ordered stage keys in canonical `(stage, series)` output order.
    #[must_use]
    pub fn stages(&self) -> &RawKeyValues {
        &self.0.stages
    }

    /// Original series keys aligned with [`Self::stages`], if series grouping is bound.
    #[must_use]
    pub fn series(&self) -> Option<&RawKeyValues> {
        self.0.series.as_ref()
    }

    /// Stage quantities in the effective display unit.
    #[must_use]
    pub fn values(&self) -> &NumericValues {
        &self.0.values
    }

    /// Per-series ratio `value / initial`; absent when the series's initial stage is zero.
    #[must_use]
    pub fn ratio_to_initial(&self) -> &NumericValues {
        &self.0.ratio_to_initial
    }

    /// Per-series ratio `value / previous`; absent at the first stage of a series or when
    /// the preceding stage in the same series is zero.
    #[must_use]
    pub fn ratio_to_previous(&self) -> &NumericValues {
        &self.0.ratio_to_previous
    }

    /// Per-series share `value / total` where `total` is the sum of all stage values in the
    /// same series; absent when that series sum is zero.
    #[must_use]
    pub fn ratio_to_total(&self) -> &NumericValues {
        &self.0.ratio_to_total
    }

    /// Normalized top horizontal width of each stage mark in `[0, 1]`.
    #[must_use]
    pub fn top_widths(&self) -> &NumericValues {
        &self.0.top_widths
    }

    /// Normalized bottom horizontal width of each stage mark in `[0, 1]`.
    #[must_use]
    pub fn bottom_widths(&self) -> &NumericValues {
        &self.0.bottom_widths
    }

    /// Normalized vertical height fraction of each stage mark in `[0, 1]`.
    #[must_use]
    pub fn heights(&self) -> &NumericValues {
        &self.0.heights
    }

    /// Normalized polygon area share of each stage mark out of the total funnel area in `[0, 1]`.
    #[must_use]
    pub fn area_shares(&self) -> &NumericValues {
        &self.0.area_shares
    }

    /// Actual scientific result domains.
    #[must_use]
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }

    /// Original source members for one stage record in the unique domain.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }

    /// Original source members for one stage record in the selected domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }
}

fn measured(values: NumericValues, unit: Option<&Unit>) -> NumericValues {
    match unit {
        Some(unit) => values.with_default_unit(unit),
        None => values,
    }
}

impl super::PreparedStageFunnel {
    pub(crate) fn scientific_result(
        &self,
        source: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<StageFunnelResult> {
        let originals = source.primary_layer_data(&owner.declaration());
        let stage_col = crate::data::select_value(&originals, DataRole::Stage.into())?;
        let value_col = crate::data::select_value(&originals, DataRole::Value.into())?;
        let series_col = if self.series.is_empty() {
            None
        } else {
            Some(crate::data::select_value(
                &originals,
                DataRole::Series.into(),
            )?)
        };

        let members = crate::data::source::collect_source(self.records.iter().map(|rec| {
            let mut cols: Vec<&DataValue> = vec![&stage_col, &value_col];
            if let Some(series) = series_col.as_ref() {
                cols.push(series);
            }
            Ok(Some(SourceMembers::from_slots(&cols, [rec.alpha.slot])?))
        }))?;

        let stages = RawKeyValues::new(
            stage_col.info().name().unwrap_or("stage"),
            self.records.iter().map(|rec| rec.stage_key.clone()),
        )?;
        let series = if let Some(series_val) = series_col.as_ref() {
            Some(RawKeyValues::new(
                series_val.info().name().unwrap_or("series"),
                self.records
                    .iter()
                    .map(|rec| rec.series_key.clone().expect("series key present")),
            )?)
        } else {
            None
        };

        let values = measured(
            numeric_column(
                value_col.info().name().unwrap_or("value"),
                self.records.iter().map(|rec| rec.display_value),
            )?,
            self.display_unit.as_ref(),
        );
        let record_keys = if series.is_some() {
            RawKeyValues::new(
                "stage_series",
                self.records.iter().map(|rec| {
                    RawKey::Tuple(vec![
                        rec.stage_key.clone(),
                        rec.series_key.clone().expect("series key present"),
                    ])
                }),
            )?
        } else {
            stages.clone()
        };

        let ratio_to_initial = NumericValues::nullable(
            "ratio_to_initial",
            self.records.iter().map(|rec| rec.ratio_to_initial),
        );
        let ratio_to_previous = NumericValues::nullable(
            "ratio_to_previous",
            self.records.iter().map(|rec| rec.ratio_to_previous),
        );
        let ratio_to_total = NumericValues::nullable(
            "ratio_to_total",
            self.records.iter().map(|rec| rec.ratio_to_total),
        );
        let top_widths = numeric_column(
            "top_width",
            self.records.iter().map(|rec| rec.geometry.top_width),
        )?;
        let bottom_widths = numeric_column(
            "bottom_width",
            self.records.iter().map(|rec| rec.geometry.bottom_width),
        )?;
        let heights = numeric_column("height", self.records.iter().map(|rec| rec.geometry.height))?;
        let area_shares = numeric_column(
            "area_share",
            self.records.iter().map(|rec| rec.geometry.area_share),
        )?;

        let mut data = StageFunnelResultData {
            encoding: self.encoding,
            stages,
            series,
            values,
            ratio_to_initial,
            ratio_to_previous,
            ratio_to_total,
            top_widths,
            bottom_widths,
            heights,
            area_shares,
            domains: ResultDomains::default(),
        };
        data.bind_domain(owner, &record_keys, members)?;
        Ok(StageFunnelResult(crate::data::source::source_arc(data)?))
    }
}

impl StageFunnelResultData {
    fn bind_domain(
        &mut self,
        owner: &ElementRef,
        record_keys: &RawKeyValues,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<()> {
        let mut components = vec![DataComponentInfo::scientific_with_members(
            "stage",
            &DataPayload::RawKeys(self.stages.clone()),
            &members,
        )?];
        if let Some(series_keys) = self.series.as_ref() {
            components.push(DataComponentInfo::scientific_with_members(
                "series",
                &DataPayload::RawKeys(series_keys.clone()),
                &members,
            )?);
        }
        for (name, column) in [
            ("value", &self.values),
            ("ratio_to_initial", &self.ratio_to_initial),
            ("ratio_to_previous", &self.ratio_to_previous),
            ("ratio_to_total", &self.ratio_to_total),
            ("top_width", &self.top_widths),
            ("bottom_width", &self.bottom_widths),
            ("height", &self.heights),
            ("area_share", &self.area_shares),
        ] {
            components.push(DataComponentInfo::scientific_with_members(
                name,
                &DataPayload::Numeric(column.clone()),
                &members,
            )?);
        }

        let reference = DataDomainRef::scientific(owner, None);
        let info = DataDomainInfo::bound(reference, members.len(), None, components)
            .with_keys(record_keys);
        self.domains.push_info(info, members)?;
        Ok(())
    }
}

crate::orchestrator::science::stat_result_api!(
    StageFunnel,
    StageFunnelResult,
    |source, data, layer| {
        let (prepared, _, _) = super::prepare_scoped(source, data, None)?;
        prepared.scientific_result(source, layer)
    }
);
