//! Validate original stage records, then order and reduce them before projection.
use super::{geometry, FunnelRecord, PreparedStageFunnel};
use crate::{
    alpha::{marks::ObservationAlpha, AlphaTarget, AlphaUnitKind},
    builder::PlotDescription,
    data::{
        source::{collect_source, copy_source_string, push_source},
        PlotData, RawKey,
    },
    input::PlotInput,
    numeric::binary::units,
    spec::{CategoryOrder, ValueSort},
    units::{Converter, Unit},
    CategoryValues, Error, NumericValues, Result,
};
use num_bigint::BigUint;
use num_traits::Zero;
use std::collections::HashMap;

fn format_stage_context(
    stage_key: &RawKey,
    series_key: Option<&RawKey>,
    source_row: usize,
) -> String {
    if let Some(series) = series_key {
        format!("stage {stage_key:?} in series {series:?} (source row {source_row})")
    } else {
        format!("stage {stage_key:?} (source row {source_row})")
    }
}

/// Exact nonnegative `BigUint` binary64 magnitude (`units(v)`).
fn exact_nonnegative_units(value: f64, ctx: &str) -> Result<BigUint> {
    if !value.is_finite() {
        return Err(Error::Data(
            format!("stage_funnel: non-finite value {value} at {ctx}").into(),
        ));
    }
    if value < 0.0 {
        return Err(Error::Data(
            format!(
                "stage_funnel: negative value {value} at {ctx}; stage funnel quantities must be nonnegative"
            )
            .into(),
        ));
    }
    if value == 0.0 {
        return Ok(BigUint::zero());
    }
    let signed = units(value)?;
    Ok(signed.into_parts().1)
}

fn display_conversion(
    chart: &PlotDescription,
    value: &NumericValues,
) -> Result<(Option<Unit>, Option<Converter>)> {
    let source_unit = chart.source_unit(0);
    let effective_unit = chart.payload.axes[0].effective_unit().or(source_unit);
    if let Some(u) = source_unit {
        if !u.is_additive() {
            return Err(Error::Data(
                format!(
                    "stage_funnel: source unit {} is not an additive ratio scale",
                    u.expression()
                )
                .into(),
            ));
        }
    }
    if let Some(u) = effective_unit {
        if !u.is_additive() {
            return Err(Error::Data(
                format!(
                    "stage_funnel: display unit {} is not an additive ratio scale",
                    u.expression()
                )
                .into(),
            ));
        }
    }
    let to_display = match (value.declared_source(source_unit), effective_unit) {
        (Some(src), Some(dst)) if !src.same_representation(dst) => {
            let conv = src.converter_in(dst, chart.axis_equivalency(0))?;
            if !conv.is_affine() || conv.convert(0.0)? != 0.0 || conv.convert(1.0)? <= 0.0 {
                return Err(Error::Data(
                    format!(
                        "stage_funnel: conversion from {} to {} is not a positive zero-preserving ratio scale",
                        src.expression(),
                        dst.expression()
                    )
                    .into(),
                ));
            }
            Some(conv)
        }
        _ => None,
    };

    Ok((effective_unit.cloned(), to_display))
}
struct RawEntry {
    alpha: ObservationAlpha,
    stage_index: usize,
    series_index: usize,
    stage_key: RawKey,
    series_key: Option<RawKey>,
    display_value: f64,
    magnitude: BigUint,
}

#[derive(Default)]
struct Levels {
    labels: Vec<String>,
    keys: Vec<RawKey>,
    index: HashMap<RawKey, usize>,
}
impl Levels {
    fn insert(&mut self, key: &RawKey, label: &str) -> Result<usize> {
        if let Some(pos) = self.index.get(key) {
            return Ok(*pos);
        }
        let pos = self.keys.len();
        push_source(&mut self.labels, copy_source_string(label)?)?;
        push_source(&mut self.keys, key.clone())?;
        self.index.insert(key.clone(), pos);
        Ok(pos)
    }
    fn at(
        &mut self,
        values: &CategoryValues,
        row: usize,
        source_row: usize,
        role: &str,
    ) -> Result<usize> {
        let Some((key, label)) = values.key_at(row).zip(values.get(row).flatten()) else {
            return Err(Error::Data(
                format!("stage_funnel: missing {role} key at source row {source_row}").into(),
            ));
        };
        self.insert(&key, label)
    }
    fn sort(
        &mut self,
        order: &CategoryOrder,
        entries: &mut [RawEntry],
        subset: bool,
    ) -> Result<()> {
        let n = self.keys.len();
        let permutation = match order {
            CategoryOrder::Observed => return Ok(()),
            CategoryOrder::Explicit(requested) => {
                let names: HashMap<_, _> = self
                    .labels
                    .iter()
                    .enumerate()
                    .map(|(i, label)| (label.as_str(), i))
                    .collect();
                if names.len() != n {
                    return Err(Error::Data("stage_funnel: ambiguous explicit category_order for stages with identical labels".into()));
                }
                let ordered = crate::data::explicit_category_order(
                    &self.labels,
                    requested,
                    "stage_funnel category order",
                    subset,
                )?;
                collect_source(ordered.iter().map(|name| {
                    names.get(name.as_str()).copied().ok_or_else(|| {
                        Error::Render(
                            format!("stage_funnel stage {name:?} lost during explicit ordering")
                                .into(),
                        )
                    })
                }))?
            }
            CategoryOrder::Value(sort) => {
                let mut totals = vec![BigUint::zero(); n];
                for entry in entries.iter() {
                    crate::operation::check()?;
                    totals[entry.stage_index] += &entry.magnitude;
                }
                let mut indices: Vec<_> = (0..n).collect();
                crate::data::source::sort_source_by(&mut indices, |&a, &b| {
                    let cmp = match sort {
                        ValueSort::Ascending => totals[a].cmp(&totals[b]),
                        ValueSort::Descending => totals[b].cmp(&totals[a]),
                    };
                    cmp.then_with(|| a.cmp(&b))
                })?;
                indices
            }
        };
        let mut remap = vec![0; n];
        for (new, &old) in permutation.iter().enumerate() {
            remap[old] = new;
        }
        for entry in entries {
            entry.stage_index = remap[entry.stage_index];
        }
        self.keys = collect_source(permutation.iter().map(|&old| Ok(self.keys[old].clone())))?;
        self.labels = collect_source(
            permutation
                .iter()
                .map(|&old| copy_source_string(&self.labels[old])),
        )?;
        self.index.clear();
        Ok(())
    }
}
#[derive(Default)]
struct Panel {
    stages: Levels,
    series: Levels,
    entries: Vec<RawEntry>,
}
impl Panel {
    fn read(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        stage: &CategoryValues,
        value: &NumericValues,
        series: Option<&CategoryValues>,
        to_display: Option<&Converter>,
        faceted: bool,
    ) -> Result<Self> {
        let mut panel = Self::default();
        let alpha = chart.prepare_alpha(AlphaTarget::Fill, AlphaUnitKind::Observation, &[])?;
        // Use the same series colors in every facet, including sparse panels.
        if let Some(values) = series.filter(|_| faceted) {
            for row in 0..values.len() {
                crate::operation::check()?;
                if let Some((key, label)) = values.key_at(row).zip(values.get(row).flatten()) {
                    panel.series.insert(&key, label)?;
                }
            }
        }
        let mut seen_pairs = HashMap::new();
        let mut last_stage_per_series = HashMap::new();
        crate::data::source::reserve_source(&mut panel.entries, data.height())?;
        for index in 0..data.height() {
            crate::operation::check()?;
            let raw_row = data.row_index(index);
            let source_row = data.source_row(index);
            let stage_index = panel.stages.at(stage, raw_row, source_row, "stage")?;
            let stage_key = panel.stages.keys[stage_index].clone();
            let (series_index, series_key) = if let Some(values) = series {
                let pos = panel.series.at(values, raw_row, source_row, "series")?;
                (pos, Some(panel.series.keys[pos].clone()))
            } else {
                (0, None)
            };
            let ctx = format_stage_context(&stage_key, series_key.as_ref(), source_row);
            if let Some(first_row) = seen_pairs.insert((series_index, stage_index), source_row) {
                return Err(Error::Data(
                format!(
                    "stage_funnel: duplicate {ctx} (first seen at source row {first_row}); each (series, stage) pair must be unique"
                )
                .into(),
            ));
            }

            // Under Observed stage order, reject contradictory per-series stage sequences
            // rather than silently guessing which order wins.
            if matches!(chart.category_order_spec(), CategoryOrder::Observed) {
                if let Some(&(prev_stage_idx, prev_row)) = last_stage_per_series.get(&series_index)
                {
                    if stage_index < prev_stage_idx {
                        let prev_key = &panel.stages.keys[prev_stage_idx];
                        return Err(Error::Data(
                        format!(
                            "stage_funnel: ambiguous stage order at {ctx}; stage {stage_key:?} appears after {prev_key:?} (source row {prev_row}) in this series, contradicting earlier stage order; align input order or specify an explicit category_order"
                        )
                        .into(),
                    ));
                    }
                }
                last_stage_per_series.insert(series_index, (stage_index, source_row));
            }

            let raw_val = value.get(raw_row).flatten().ok_or_else(|| {
            Error::Data(
                format!(
                    "stage_funnel: missing value at {ctx}; stage funnel does not invent missing stage quantities"
                )
                .into(),
            )
        })?;
            // Display rounding must not change stage order, geometry or denominators.
            let magnitude = exact_nonnegative_units(raw_val, &ctx)?;
            let display_val = if raw_val == 0.0 {
                0.0
            } else if let Some(converter) = to_display {
                converter
                    .convert(raw_val)
                    .map_err(|e| e.with_prefix(&ctx))?
            } else {
                raw_val
            };

            panel.entries.push(RawEntry {
                alpha: ObservationAlpha::resolve(data, &alpha, index)?,
                stage_index,
                series_index,
                stage_key,
                series_key,
                display_value: display_val,
                magnitude,
            });
        }

        panel.stages.sort(
            chart.category_order_spec(),
            &mut panel.entries,
            !data.is_full_plot(),
        )?;
        crate::data::source::sort_source_by(&mut panel.entries, |a, b| {
            (a.stage_index, a.series_index).cmp(&(b.stage_index, b.series_index))
        })?;
        Ok(panel)
    }
}
fn ratio(magnitude: &BigUint, base: Option<&BigUint>) -> Result<Option<f64>> {
    base.filter(|b| !b.is_zero())
        .map(|b| geometry::exact_ratio(magnitude, b))
        .transpose()
}

fn solve(
    encoding: crate::spec::StageFunnelEncoding,
    raw_entries: Vec<RawEntry>,
    stage_count: usize,
    series_count: usize,
) -> Result<(Vec<geometry::StageGeometry>, Vec<FunnelRecord>)> {
    let mut series_totals: Vec<BigUint> = vec![BigUint::zero(); series_count];
    let mut series_initials: Vec<Option<BigUint>> = vec![None; series_count];
    let mut stage_totals: Vec<BigUint> = vec![BigUint::zero(); stage_count];

    for entry in &raw_entries {
        crate::operation::check()?;
        series_totals[entry.series_index] += &entry.magnitude;
        if series_initials[entry.series_index].is_none() {
            series_initials[entry.series_index] = Some(entry.magnitude.clone());
        }
        stage_totals[entry.stage_index] += &entry.magnitude;
    }

    let record_stage_indices: Vec<usize> = raw_entries.iter().map(|e| e.stage_index).collect();
    let record_magnitudes: Vec<BigUint> = raw_entries.iter().map(|e| e.magnitude.clone()).collect();
    let (stage_geom, record_geoms) = geometry::solve_geometry(
        encoding,
        stage_count,
        &stage_totals,
        &record_stage_indices,
        &record_magnitudes,
    )?;

    let mut series_prev: Vec<Option<BigUint>> = vec![None; series_count];
    let mut records = Vec::new();
    crate::data::source::reserve_source(&mut records, raw_entries.len())?;

    for (entry, geom) in raw_entries.into_iter().zip(record_geoms) {
        crate::operation::check()?;
        let i = entry.series_index;
        let ratio_to_initial = ratio(&entry.magnitude, series_initials[i].as_ref())?;
        let ratio_to_previous = ratio(&entry.magnitude, series_prev[i].as_ref())?;
        let ratio_to_total = ratio(&entry.magnitude, Some(&series_totals[i]))?;
        series_prev[i] = Some(entry.magnitude);
        records.push(FunnelRecord {
            alpha: entry.alpha,
            stage_index: entry.stage_index,
            series_index: entry.series_index,
            stage_key: entry.stage_key,
            series_key: entry.series_key,
            display_value: entry.display_value,
            ratio_to_initial,
            ratio_to_previous,
            ratio_to_total,
            geometry: geom,
        });
    }

    Ok((stage_geom, records))
}

pub(crate) fn prepare_scoped(
    chart: &PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    facet: Option<crate::data::FacetAxisSources<'_>>,
) -> Result<(PreparedStageFunnel, Vec<String>, Vec<RawKey>)> {
    let PlotInput::StageFunnel {
        stage,
        value,
        series,
    } = chart.input_ref()
    else {
        return Err(Error::Data("stage_funnel: input missing".into()));
    };

    crate::input::stage_funnel::validate_stage_funnel_input(stage, value, series.as_ref())?;

    let row_count = data.height();
    if row_count == 0 {
        return Err(Error::Data(
            "stage_funnel: panel has no stage rows to display".into(),
        ));
    }
    data.validate_row_source()?;

    let (display_unit, conversion) = display_conversion(chart, value)?;
    let Panel {
        stages,
        series,
        entries,
    } = Panel::read(
        chart,
        data,
        stage,
        value,
        series.as_ref(),
        conversion.as_ref(),
        facet.is_some(),
    )?;
    let stage_count = stages.keys.len();
    let encoding = chart.stage_funnel_encoding();
    let mut observed_series = vec![false; series.keys.len()];
    for entry in &entries {
        if let Some(seen) = observed_series.get_mut(entry.series_index) {
            *seen = true;
        }
    }
    let (stage_geom, records) = solve(encoding, entries, stage_count, series.keys.len().max(1))?;
    let prepared = PreparedStageFunnel {
        encoding,
        x_range: (-0.5, 0.5),
        stage_count,
        series: series.labels,
        series_keys: series.keys,
        observed_series,
        records,
        stage_geom,
        display_unit,
        show_connectors: chart.stage_funnel_connectors(),
        show_values: chart.stage_funnel_show_values(),
        percent_denominators: chart.stage_funnel_percent_labels().to_vec(),
        label_texts: Vec::new(),
        value_presentation: None,
        percent_presentation: None,
    };

    Ok((prepared, stages.labels, stages.keys))
}
