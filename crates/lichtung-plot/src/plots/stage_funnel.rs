//! Standalone stage funnel plots with width and area geometric encodings,
//! per-series stacking, adjacent connectors, and on-demand value/percentage labels.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_lines
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use num_bigint::BigUint;
use num_traits::Zero;

use crate::alpha::{
    marks::{fill_style, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::builder::PlotDescription;
use crate::data::RawKey;
use crate::decorations::legend::source::{FillRole, GuideSourceKey};
use crate::input::PlotInput;
use crate::layout::{PhysicalTextAlignment, PixelRect, ResolvedTextPlan};
use crate::numeric::binary::units;
use crate::numeric::set::NumericPresentation;
use crate::orchestrator::registration::CategoricalBinding;
use crate::render::backend::{
    with_clip, Backend, FillStyle, LineStyle, PlacedText, PlannedTextPlacement, Point2D, TextAnchor,
};
use crate::spec::{
    CategoryOrder, PlotMeasureContext, PlotRenderResult, StageFunnelDenominator,
    StageFunnelEncoding, ValueSort,
};
use crate::units::Unit;
use crate::{Color, Error, Result};

mod geometry;
mod result;

pub use result::StageFunnelResult;

/// Horizontal inset factor within `x in [-0.5, 0.5]` so stage outlines stay crisp inside the panel.
/// Uniform across all stages, preserving exact width and area ratios.
const HORIZONTAL_FILL_FACTOR: f64 = 0.9;

#[derive(Debug, Clone)]
pub(crate) struct FunnelRecord {
    pub(crate) alpha: ObservationAlpha,
    pub(crate) stage_index: usize,
    pub(crate) series_index: usize,
    pub(crate) stage_key: RawKey,
    pub(crate) series_key: Option<RawKey>,
    pub(crate) display_value: f64,
    pub(crate) ratio_to_initial: Option<f64>,
    pub(crate) ratio_to_previous: Option<f64>,
    pub(crate) ratio_to_total: Option<f64>,
    pub(crate) geometry: geometry::RecordGeometry,
}

#[derive(Debug)]
pub(crate) struct PreparedStageFunnel {
    pub(crate) encoding: StageFunnelEncoding,
    pub(crate) x_range: (f64, f64),
    pub(crate) stage_count: usize,
    pub(crate) series: Vec<String>,
    pub(crate) series_keys: Vec<RawKey>,
    observed_series: Vec<bool>,
    pub(crate) records: Vec<FunnelRecord>,
    stage_geom: Vec<geometry::StageGeometry>,
    pub(crate) display_unit: Option<Unit>,
    pub(crate) show_connectors: bool,
    pub(crate) show_values: bool,
    pub(crate) percent_denominators: Vec<StageFunnelDenominator>,
    label_texts: Vec<Option<crate::Text>>,
    value_presentation: Option<Arc<NumericPresentation>>,
    percent_presentation: Option<Arc<NumericPresentation>>,
}

pub(crate) struct StageFunnelLabelsPrepare<'v> {
    pub(crate) numeric: crate::numeric::source::NumericBinding<'v>,
    pub(crate) value_format: Option<&'v Arc<crate::numeric::format::NumericFormat>>,
    pub(crate) percent_format: Option<&'v Arc<crate::numeric::format::NumericFormat>>,
}

impl PreparedStageFunnel {
    pub(crate) fn observed_hue_levels<'a>(
        &'a self,
        local: impl Iterator<Item = &'a str>,
    ) -> Vec<&'a str> {
        if self.series.is_empty() {
            return Vec::new();
        }
        let observed: HashSet<&str> = self
            .series
            .iter()
            .zip(&self.observed_series)
            .filter_map(|(token, &present)| present.then_some(token.as_str()))
            .collect();
        let mut out = Vec::new();
        for token in local {
            if observed.contains(token) {
                out.push(token);
            }
        }
        if out.is_empty() {
            for (token, &present) in self.series.iter().zip(&self.observed_series) {
                if present {
                    out.push(token.as_str());
                }
            }
        }
        out
    }

    pub(crate) fn guide_entries(
        &self,
        chart: &PlotDescription,
        binding: &CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Vec<GuideSourceKey>> {
        if self.series.is_empty() {
            return Ok(Vec::new());
        }
        let field = chart
            .legend_hue_values()
            .map(crate::CategoryValues::raw_field)
            .ok_or_else(|| Error::Render("categorical guide entry has no prepared field".into()))?;
        let levels = self.observed_hue_levels(binding.local_values());
        let colors = binding.resolve(levels.iter().copied(), theme, operation)?;
        let body = theme.marks.get_fills().get_bodies().get_waterfall_bar();
        let mapped_outline = body
            .get_outline()
            .is_some_and(|outline| outline.mapped_width().is_some());
        let observed_count = self.observed_series.iter().filter(|&&p| p).count();
        let mut entries = Vec::new();
        crate::data::source::reserve_source(&mut entries, observed_count)?;
        for ((token, key), &present) in self
            .series
            .iter()
            .zip(&self.series_keys)
            .zip(&self.observed_series)
        {
            if !present {
                continue;
            }
            let rgb = colors.color_key(key)?;
            let fill = body.backend_style(rgb);
            let identity = crate::decorations::legend::GuideEntryIdentity::category(
                field.clone(),
                crate::data::category::RawCategory::from_key(
                    crate::data::category::shared_text(token)?,
                    key.clone(),
                ),
            );
            entries.push(GuideSourceKey::hue_only(identity)?.with_fill_style(
                fill,
                mapped_outline,
                FillRole::BarBody,
            ));
        }
        Ok(entries)
    }

    pub(crate) fn alpha_guide(
        &self,
        _chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let fill = theme.marks.get_fills().get_bodies().get_waterfall_bar();
        for rec in &self.records {
            guide.fill(
                AlphaGlyphRole::Fill,
                AlphaUnitKind::Observation,
                AlphaUnit::observation(rec.alpha),
                rec.alpha.value,
                fill.backend_style((0, 0, 0)),
                fill.get_outline()
                    .is_some_and(|outline| outline.mapped_width().is_some()),
            )?;
        }
        Ok(())
    }

    pub(crate) fn label_font_sources(&self) -> impl Iterator<Item = &crate::Text> {
        self.label_texts.iter().filter_map(Option::as_ref)
    }

    pub(crate) fn label_explanations(&self) -> impl Iterator<Item = &crate::Text> {
        self.value_presentation
            .iter()
            .chain(&self.percent_presentation)
            .filter_map(|numeric| numeric.set.explanation.as_ref())
    }

    pub(crate) fn primary_mark_count(&self) -> usize {
        self.records.len()
    }

    /// Format value and percentage labels once before font discovery so canonical font
    /// coverage, measurement, and final drawing use identical strings.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "one preparation pass consumes its short-lived numeric and format inputs"
    )]
    pub(crate) fn prepare_labels(&mut self, input: StageFunnelLabelsPrepare<'_>) -> Result<()> {
        if !self.show_values && self.percent_denominators.is_empty() {
            self.label_texts = vec![None; self.records.len()];
            self.value_presentation = None;
            self.percent_presentation = None;
            return Ok(());
        }

        // Format displayed values using the independent STAGE_VALUE format target.
        let value_labels: Option<Vec<String>> = if self.show_values {
            let values = crate::numeric::source::collect_values(
                self.records.len(),
                self.records.iter().map(|rec| {
                    Ok(crate::numeric::context::ContextValue {
                        operand: crate::numeric::operand::Operand::number(rec.display_value, false),
                        identity: crate::numeric::context::Identity::StageFunnel {
                            stage: rec.stage_key.clone(),
                            series: rec.series_key.clone(),
                        },
                    })
                }),
            )?;
            let info = input.numeric.context(
                crate::formatting::NumericRole::StageFunnelValues,
                crate::formatting::NumericPurpose::ActualSet,
                values,
                None,
            )?;
            let pres = NumericPresentation::annotations(input.value_format, input.numeric, info)?;
            let unit_suffix = if let Some(unit) = self.display_unit.as_ref() {
                if pres.set.unit.is_some()
                    || input
                        .value_format
                        .is_some_and(|fmt| fmt.get_suffix().is_some())
                {
                    None
                } else {
                    Some(unit.format(crate::units::UnitFormat::Scientific)?)
                }
            } else {
                None
            };
            let labels = crate::data::source::collect_source(pres.set.labels.iter().map(|raw| {
                if let Some(suffix) = unit_suffix.as_deref() {
                    crate::data::source::copy_source_string(&format!("{raw} {suffix}"))
                } else {
                    crate::data::source::copy_source_string(raw)
                }
            }))?;
            self.value_presentation = Some(pres);
            Some(labels)
        } else {
            self.value_presentation = None;
            None
        };

        // Format all present requested ratios using the independent STAGE_PERCENT format target.
        let mut percent_slots: Vec<(usize, StageFunnelDenominator, f64)> = Vec::new();
        if !self.percent_denominators.is_empty() {
            for (rec_idx, rec) in self.records.iter().enumerate() {
                for &denom in &self.percent_denominators {
                    let ratio = match denom {
                        StageFunnelDenominator::Initial => rec.ratio_to_initial,
                        StageFunnelDenominator::Previous => rec.ratio_to_previous,
                        StageFunnelDenominator::Total => rec.ratio_to_total,
                    };
                    if let Some(r) = ratio {
                        crate::data::source::push_source(&mut percent_slots, (rec_idx, denom, r))?;
                    }
                }
            }
        }

        let mut formatted_percents: Vec<Vec<(StageFunnelDenominator, String)>> =
            vec![Vec::new(); self.records.len()];
        if !percent_slots.is_empty() {
            let default_pct_fmt = if input.percent_format.is_none() {
                Some(Arc::new(
                    crate::NumericFormat::new(
                        crate::formatting::NumericNotation::Decimal,
                        crate::formatting::NumericPrecision::AdaptiveFractional { min: 0, max: 1 },
                    )?
                    .rate(crate::formatting::NumericRate::Percent)?
                    .trailing_zeros(crate::formatting::TrailingZeros::Trim)?,
                ))
            } else {
                None
            };
            let effective_fmt = input.percent_format.or(default_pct_fmt.as_ref());
            let values = crate::numeric::source::collect_values(
                percent_slots.len(),
                percent_slots.iter().map(|&(rec_idx, _, ratio)| {
                    let rec = &self.records[rec_idx];
                    Ok(crate::numeric::context::ContextValue {
                        operand: crate::numeric::operand::Operand::number(ratio, false),
                        identity: crate::numeric::context::Identity::StageFunnel {
                            stage: rec.stage_key.clone(),
                            series: rec.series_key.clone(),
                        },
                    })
                }),
            )?;
            let info = input.numeric.context(
                crate::formatting::NumericRole::StageFunnelPercents,
                crate::formatting::NumericPurpose::ActualSet,
                values,
                None,
            )?;
            let pres = NumericPresentation::annotations(effective_fmt, input.numeric, info)?;
            for (&(rec_idx, denom, _), label) in percent_slots.iter().zip(&pres.set.labels) {
                formatted_percents[rec_idx]
                    .push((denom, crate::data::source::copy_source_string(label)?));
            }
            self.percent_presentation = Some(pres);
        } else {
            self.percent_presentation = None;
        }

        let multi_pct = self.percent_denominators.len() > 1;
        let mut texts = Vec::new();
        crate::data::source::reserve_source(&mut texts, self.records.len())?;
        for idx in 0..self.records.len() {
            let val_part = value_labels.as_ref().map(|v| v[idx].as_str());
            let pct_parts = &formatted_percents[idx];
            let composed = match (val_part, pct_parts.is_empty()) {
                (None, true) => None,
                (Some(v), true) => Some(crate::data::source::copy_source_string(v)?),
                (None, false) => {
                    let joined = pct_parts
                        .iter()
                        .map(|(denom, text)| {
                            if multi_pct {
                                format!("{text} {}", denom.short_label())
                            } else {
                                text.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    Some(crate::data::source::copy_source_string(&joined)?)
                }
                (Some(v), false) => {
                    let joined = pct_parts
                        .iter()
                        .map(|(denom, text)| {
                            if multi_pct {
                                format!("{text} {}", denom.short_label())
                            } else {
                                text.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    Some(crate::data::source::copy_source_string(&format!(
                        "{v} ({joined})"
                    ))?)
                }
            };
            texts.push(composed.map(crate::Text::from));
        }
        self.label_texts = texts;
        Ok(())
    }
}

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

fn retained<'v>(
    registered: Option<&'v crate::orchestrator::registration::PlotRegistration<'_>>,
) -> Result<&'v PreparedStageFunnel> {
    if registered.is_none() {
        return Err(Error::Render(
            "StageFunnel requires root-prepared stages".into(),
        ));
    }
    match crate::layout::interior::preference::panel(registered, "StageFunnel")?.as_ref() {
        crate::orchestrator::registration::FamilyRef::StageFunnel(marks) => Ok(marks),
        _ => Err(Error::Render(
            "StageFunnel requires root-prepared stages".into(),
        )),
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

    // Enforce additive ratio-scale physical units and positive-linear conversion.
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
    if let (Some(src), Some(dst)) = (source_unit, effective_unit) {
        if !src.same_representation(dst) {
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
        }
    }

    let alpha = chart.prepare_alpha(AlphaTarget::Fill, AlphaUnitKind::Observation, &[])?;
    let series_col = series.as_ref();

    let mut stage_labels: Vec<String> = Vec::new();
    let mut stage_keys: Vec<RawKey> = Vec::new();
    let mut stage_index_by_key: HashMap<RawKey, usize> = HashMap::new();

    let mut series_labels: Vec<String> = Vec::new();
    let mut series_keys: Vec<RawKey> = Vec::new();
    let mut series_index_by_key: HashMap<RawKey, usize> = HashMap::new();
    let mut observed_series: Vec<bool> = Vec::new();

    if let Some(series_vals) = series_col {
        if facet.is_some() {
            for r in 0..series_vals.len() {
                crate::operation::check()?;
                let (Some(s_str), Some(s_key)) =
                    (series_vals.get(r).flatten(), series_vals.key_at(r))
                else {
                    continue;
                };
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    series_index_by_key.entry(s_key.clone())
                {
                    let pos = series_keys.len();
                    crate::data::source::reserve_source(&mut series_labels, 1)?;
                    crate::data::source::reserve_source(&mut series_keys, 1)?;
                    crate::data::source::reserve_source(&mut observed_series, 1)?;
                    series_labels.push(crate::data::source::copy_source_string(s_str)?);
                    series_keys.push(s_key);
                    entry.insert(pos);
                    observed_series.push(false);
                }
            }
        }
    }

    struct RawEntry {
        alpha: ObservationAlpha,
        stage_index: usize,
        series_index: usize,
        stage_key: RawKey,
        series_key: Option<RawKey>,
        display_value: f64,
        magnitude: BigUint,
        source_row: usize,
    }

    let mut raw_entries: Vec<RawEntry> = Vec::new();
    crate::data::source::reserve_source(&mut raw_entries, row_count)?;
    let mut seen_pairs: HashMap<(usize, usize), usize> = HashMap::new();
    let mut last_stage_per_series: HashMap<usize, (usize, usize)> = HashMap::new();

    for index in 0..row_count {
        crate::operation::check()?;
        let raw_row = data.row_index(index);
        let source_row = data.source_row(index);

        let stage_str = stage.get(raw_row).flatten().ok_or_else(|| {
            Error::Data(
                format!(
                    "stage_funnel: missing stage key at source row {source_row}; stage funnel does not invent missing stages"
                )
                .into(),
            )
        })?;
        let stage_key = stage.key_at(raw_row).ok_or_else(|| {
            Error::Data(
                format!("stage_funnel: missing stage key at source row {source_row}").into(),
            )
        })?;
        let stage_index = if let Some(&pos) = stage_index_by_key.get(&stage_key) {
            pos
        } else {
            let pos = stage_keys.len();
            crate::data::source::reserve_source(&mut stage_labels, 1)?;
            crate::data::source::reserve_source(&mut stage_keys, 1)?;
            stage_labels.push(crate::data::source::copy_source_string(stage_str)?);
            stage_keys.push(stage_key.clone());
            stage_index_by_key.insert(stage_key.clone(), pos);
            pos
        };

        let (series_index, series_key) = if let Some(series_vals) = series_col {
            let s_str = series_vals.get(raw_row).flatten().ok_or_else(|| {
                Error::Data(
                    format!(
                        "stage_funnel: missing series key at stage {stage_key:?} (source row {source_row}); stage funnel does not invent missing series"
                    )
                    .into(),
                )
            })?;
            let s_key = series_vals.key_at(raw_row).ok_or_else(|| {
                Error::Data(
                    format!(
                        "stage_funnel: missing series key at stage {stage_key:?} (source row {source_row})"
                    )
                    .into(),
                )
            })?;
            let pos = if let Some(&pos) = series_index_by_key.get(&s_key) {
                pos
            } else {
                let pos = series_keys.len();
                let owned = crate::data::source::copy_source_string(s_str)?;
                crate::data::source::reserve_source(&mut series_labels, 1)?;
                crate::data::source::reserve_source(&mut series_keys, 1)?;
                crate::data::source::reserve_source(&mut observed_series, 1)?;
                series_index_by_key.insert(s_key.clone(), pos);
                series_labels.push(owned);
                series_keys.push(s_key.clone());
                observed_series.push(false);
                pos
            };
            observed_series[pos] = true;
            (pos, Some(s_key))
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
            if let Some(&(prev_stage_idx, prev_row)) = last_stage_per_series.get(&series_index) {
                if stage_index < prev_stage_idx {
                    let prev_key = &stage_keys[prev_stage_idx];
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
        let display_val = if raw_val == 0.0 { 0.0 } else { raw_val };
        let magnitude = exact_nonnegative_units(display_val, &ctx)?;

        raw_entries.push(RawEntry {
            alpha: ObservationAlpha::resolve(data, &alpha, index)?,
            stage_index,
            series_index,
            stage_key,
            series_key,
            display_value: display_val,
            magnitude,
            source_row,
        });
    }

    // Apply explicit or value-sorted stage ordering if configured.
    let stage_count = stage_keys.len();
    let stage_order_remap: Vec<usize> = match chart.category_order_spec() {
        CategoryOrder::Observed => (0..stage_count).collect(),
        CategoryOrder::Explicit(requested) => {
            let mut seen_display = HashSet::new();
            for label in &stage_labels {
                if !seen_display.insert(label.as_str()) {
                    return Err(Error::Data(
                        format!(
                            "stage_funnel: ambiguous explicit category_order because multiple distinct raw stage keys share display text {label:?}"
                        )
                        .into(),
                    ));
                }
            }
            let ordered = crate::data::explicit_category_order(
                &stage_labels,
                requested,
                "stage_funnel category order",
                !data.is_full_plot(),
            )?;
            let mut remap = vec![0_usize; stage_count];
            let mut new_labels = Vec::new();
            let mut new_keys = Vec::new();
            crate::data::source::reserve_source(&mut new_labels, stage_count)?;
            crate::data::source::reserve_source(&mut new_keys, stage_count)?;
            for (new_idx, label) in ordered.iter().enumerate() {
                let old_idx = stage_labels
                    .iter()
                    .position(|candidate| candidate == label)
                    .ok_or_else(|| {
                        Error::Render(
                            format!("stage_funnel stage {label:?} lost during explicit ordering")
                                .into(),
                        )
                    })?;
                remap[old_idx] = new_idx;
                new_labels.push(stage_labels[old_idx].clone());
                new_keys.push(stage_keys[old_idx].clone());
            }
            stage_labels = new_labels;
            stage_keys = new_keys;
            remap
        }
        CategoryOrder::Value(sort) => {
            let mut totals = vec![BigUint::zero(); stage_count];
            for entry in &raw_entries {
                totals[entry.stage_index] += &entry.magnitude;
            }
            let mut order: Vec<usize> = (0..stage_count).collect();
            crate::data::source::sort_source_by(&mut order, |&a, &b| {
                let cmp = match sort {
                    ValueSort::Ascending => totals[a].cmp(&totals[b]),
                    ValueSort::Descending => totals[b].cmp(&totals[a]),
                };
                cmp.then_with(|| a.cmp(&b))
            })?;
            let mut remap = vec![0_usize; stage_count];
            let mut new_labels = Vec::new();
            let mut new_keys = Vec::new();
            crate::data::source::reserve_source(&mut new_labels, stage_count)?;
            crate::data::source::reserve_source(&mut new_keys, stage_count)?;
            for (new_idx, &old_idx) in order.iter().enumerate() {
                remap[old_idx] = new_idx;
                new_labels.push(stage_labels[old_idx].clone());
                new_keys.push(stage_keys[old_idx].clone());
            }
            stage_labels = new_labels;
            stage_keys = new_keys;
            remap
        }
    };

    for entry in &mut raw_entries {
        entry.stage_index = stage_order_remap[entry.stage_index];
    }

    // Sort records into canonical `(stage_index, series_index)` order.
    crate::data::source::sort_source_by(&mut raw_entries, |left, right| {
        (left.stage_index, left.series_index, left.source_row).cmp(&(
            right.stage_index,
            right.series_index,
            right.source_row,
        ))
    })?;

    // Compute per-series totals, initial values, and previous values in exact BigUint.
    let series_count = series_keys.len().max(1);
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
    let encoding = chart.stage_funnel_encoding();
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
        let initial_denom = series_initials[entry.series_index]
            .as_ref()
            .filter(|v| !v.is_zero());
        let ratio_to_initial = match initial_denom {
            Some(denom) => Some(geometry::exact_ratio(&entry.magnitude, denom)?),
            None => None,
        };
        let ratio_to_previous = match series_prev[entry.series_index].as_ref() {
            Some(prev) if !prev.is_zero() => Some(geometry::exact_ratio(&entry.magnitude, prev)?),
            _ => None,
        };
        series_prev[entry.series_index] = Some(entry.magnitude.clone());

        let total_denom = &series_totals[entry.series_index];
        let ratio_to_total = if total_denom.is_zero() {
            None
        } else {
            Some(geometry::exact_ratio(&entry.magnitude, total_denom)?)
        };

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

    let prepared = PreparedStageFunnel {
        encoding,
        x_range: (-0.5, 0.5),
        stage_count,
        series: series_labels,
        series_keys,
        observed_series,
        records,
        stage_geom,
        display_unit: effective_unit.cloned(),
        show_connectors: chart.stage_funnel_connectors(),
        show_values: chart.stage_funnel_show_values(),
        percent_denominators: chart.stage_funnel_percent_labels().to_vec(),
        label_texts: Vec::new(),
        value_presentation: None,
        percent_presentation: None,
    };

    Ok((prepared, stage_labels, stage_keys))
}

fn body_breadth(theme: &crate::text::TextRequestContext<'_, '_>) -> f64 {
    theme
        .marks
        .get_extents()
        .get_waterfall_body_category_breadth()
        .as_f64()
        .clamp(0.1, 1.0)
}

fn mark_intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64)> {
    let prepared = retained(registered)?;
    let labels = &registered
        .expect("prepared StageFunnel occurrence")
        .axes
        .categories(1)
        .expect("prepared StageFunnel categories")
        .raw;
    if labels.is_empty() || labels.len() != prepared.stage_count {
        return Err(Error::Render(
            "StageFunnel categories and scientific stages differ".into(),
        ));
    }
    let body = theme
        .marks
        .get_fills()
        .get_bodies()
        .get_waterfall_bar()
        .backend_style((0, 0, 0));
    let breadth = body_breadth(theme);
    let free = (1.0 - breadth).max(0.0);
    let low = free * 0.5;
    let mut pitch = 1.0_f64 / 1024.0;
    let mut numeric = 0.0_f64;
    for rec in &prepared.records {
        let ink = crate::render::geometry::rectangular_fill_ink_bounds(&fill_style(
            rec.alpha.value,
            body.clone(),
        ))?;
        pitch = pitch.max(crate::layout::interior::ink_pitch(1.0 / 1024.0, breadth)?);
        if let Some(ink) = ink {
            if low > 0.0 {
                pitch = pitch.max(crate::layout::interior::ink_pitch(
                    (-ink.bottom).max(0.0),
                    low,
                )?);
                pitch = pitch.max(crate::layout::interior::ink_pitch(ink.top.max(0.0), low)?);
            }
            numeric = numeric.max(ink.right - ink.left);
        }
    }
    if prepared.show_connectors && prepared.stage_count > 1 {
        let connector = crate::render::geometry::line_ink_width(
            &theme
                .marks
                .get_strokes()
                .get_connectors()
                .get_waterfall_connector()
                .backend_style(),
        )?;
        if free > 0.0 {
            pitch = pitch.max(crate::layout::interior::ink_pitch(connector, free)?);
        }
        numeric = numeric.max(connector);
    }
    let categories = f64::from(
        u32::try_from(labels.len())
            .map_err(|_| Error::Render("StageFunnel stage count exceeds spatial range".into()))?,
    );
    let height = pitch * categories;
    if !height.is_finite() {
        return Err(Error::Render(
            "StageFunnel mark hard span overflowed".into(),
        ));
    }
    Ok((numeric.max(32.0), height.max(24.0)))
}

pub(crate) fn intrinsic_body_minimum(
    _chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    _selected_ranges: Option<[(f64, f64); 2]>,
) -> Result<(f64, f64)> {
    let marks = mark_intrinsic_body_minimum(registered, theme)?;
    let axes = crate::orchestrator::root::coordinate_intrinsic(
        intrinsic,
        &crate::orchestrator::root::intrinsic_inputs(registered, theme, operation)?,
    )?
    .minimum(crate::orchestrator::registration::axis_tick_labels_visible(
        registered, 1,
    ));
    Ok((marks.0.max(axes.0), marks.1.max(axes.1)))
}

pub(crate) fn natural_body_height(
    _chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
    _selected_ranges: Option<[(f64, f64); 2]>,
) -> Result<f64> {
    let axes = registered
        .and_then(|registered| registered.axes.coordinate())
        .ok_or_else(|| Error::Render("natural StageFunnel axes missing".into()))?;
    let labels = &axes
        .categories(1)
        .expect("prepared StageFunnel categories")
        .raw;
    let hard = mark_intrinsic_body_minimum(registered, theme)?.1.max(
        crate::orchestrator::root::coordinate_intrinsic(
            intrinsic,
            &crate::orchestrator::root::intrinsic_inputs(registered, theme, operation)?,
        )?
        .minimum(crate::orchestrator::registration::axis_tick_labels_visible(
            registered, 1,
        ))
        .1,
    );
    Ok(hard
        .max(2.5 * theme.typography.axes.tick_label.font_size * labels.len() as f64)
        .max(3.0 * width / 4.0))
}

fn stage_fill_color(
    rec: &FunnelRecord,
    prepared: &PreparedStageFunnel,
    series_colors: Option<&crate::theme::CategoryColors>,
    accents: &crate::theme::AccentColors,
) -> Result<(u8, u8, u8)> {
    if let Some(colors) = series_colors {
        if let Some(key) = prepared.series_keys.get(rec.series_index) {
            return colors.color_key(key);
        }
        if let Some(label) = prepared.series.get(rec.series_index) {
            return colors.color(label);
        }
    }
    if !prepared.series.is_empty() {
        accents.color(rec.series_index)
    } else {
        accents.color(rec.stage_index)
    }
}

/// Compute pixel vertical bands `(low_y, high_y)` for each stage in Area mode,
/// strictly preserving `height_px(i) = h_frac(i) * H_ink` so polygon area ratios
/// match scientific quantity ratios to full floating-point precision.
fn compute_area_bands(
    prepared: &PreparedStageFunnel,
    panel: PixelRect,
    top_to_bottom: bool,
    tick_heights: &[f64],
    scope: &crate::layout::fit::FitScope,
) -> std::result::Result<Vec<(f64, f64)>, crate::layout::fit::PlanError> {
    let m = prepared.stage_count;
    let panel_h = panel.height();
    let total_height_frac: f64 = prepared.stage_geom.iter().map(|g| g.height).sum();

    if total_height_frac <= 0.0 {
        // All-zero input: place m zero-height bands evenly across panel so tick labels do not collide.
        let mut bands = Vec::with_capacity(m);
        for i in 0..m {
            let t = (i as f64 + 0.5) / (m as f64);
            let y = if top_to_bottom {
                panel.y1 - t * panel_h
            } else {
                panel.y0 + t * panel_h
            };
            bands.push((y, y));
        }
        return Ok(bands);
    }

    let base_gap = if prepared.show_connectors && m > 1 {
        8.0_f64.min((panel_h * 0.20) / (m - 1) as f64)
    } else {
        0.0
    };
    let mut gaps = vec![base_gap; m.saturating_sub(1)];

    // Iteratively ensure adjacent visible Y tick centers do not collide (e.g., consecutive
    // zero-value stages like [5, 0, 0, 7]) while keeping ink heights strictly proportional.
    for _ in 0..4 {
        let gap_sum: f64 = gaps.iter().sum();
        let h_ink = panel_h - gap_sum;
        if h_ink <= 0.0 {
            return Err(scope
                .failure(
                    crate::layout::fit::FitKind::SpecializedGeometry,
                    "stage_funnel: area mode requires more vertical height to separate stage labels",
                )
                .into());
        }
        let mut changed = false;
        for i in 0..m.saturating_sub(1) {
            let req = 0.5 * (tick_heights[i] + tick_heights[i + 1]);
            let hi = (prepared.stage_geom[i].height / total_height_frac) * h_ink;
            let hj = (prepared.stage_geom[i + 1].height / total_height_frac) * h_ink;
            let avail = 0.5 * (hi + hj) + gaps[i];
            if req > avail + 1e-6 {
                gaps[i] += req - avail;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let gap_sum: f64 = gaps.iter().sum();
    let h_ink = panel_h - gap_sum;
    if h_ink <= 1e-3 {
        return Err(scope
            .failure(
                crate::layout::fit::FitKind::SpecializedGeometry,
                "stage_funnel: area mode leaves insufficient vertical height for funnel stages; increase chart height",
            )
            .into());
    }

    let mut bands = Vec::with_capacity(m);
    let mut cursor = if top_to_bottom { panel.y1 } else { panel.y0 };
    for i in 0..m {
        let h_i = (prepared.stage_geom[i].height / total_height_frac) * h_ink;
        let (low, high) = if top_to_bottom {
            let next = cursor - h_i;
            cursor = next;
            (next, next + h_i)
        } else {
            let next = cursor + h_i;
            cursor = next;
            (next - h_i, next)
        };
        bands.push((low, high));
        if i + 1 < m {
            if top_to_bottom {
                cursor -= gaps[i];
            } else {
                cursor += gaps[i];
            }
        }
    }
    Ok(bands)
}

fn place_centered_label(
    plan: &ResolvedTextPlan,
    center_x: f64,
    center_y: f64,
    region: PixelRect,
) -> Result<PlacedText> {
    let x = crate::layout::kernel::nearest_spatial_quanta(center_x)? as f64 / 1024.0;
    let y = crate::layout::kernel::nearest_spatial_quanta(center_y)? as f64 / 1024.0;
    let placement = crate::layout::text::placement::resolve(
        PlannedTextPlacement::middle(Point2D::new(x, y), TextAnchor::Middle, 0.0),
        plan,
        Some(region),
    )?;
    Ok(PlacedText {
        plan: plan.clone(),
        placement,
    })
}

fn points_separated(a: Point2D, b: Point2D) -> bool {
    (a.x - b.x).abs() > 1e-3 || (a.y - b.y).abs() > 1e-3
}

pub(crate) fn measure(
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> std::result::Result<PlotRenderResult, crate::layout::fit::PlanError> {
    let prepared = retained(Some(context.registered))?;
    let theme = request;
    let labels = &context
        .registered
        .axes
        .categories(1)
        .expect("prepared StageFunnel categories")
        .raw;
    let panel = context.assignment.local.body;
    let x_range = context.axis_range(crate::layout::AxisSide::Bottom)?;
    let y_range = context.axis_range(crate::layout::AxisSide::Left)?;
    let y_reversed = context.registered.local_ticks(1).0.reversed;
    let top_to_bottom = !y_reversed;
    let has_explicit_y_window = context.registered.raw_windows()[1].is_some();

    let axes = context
        .registered
        .axes
        .coordinate()
        .ok_or_else(|| Error::Render("StageFunnel native axes missing".into()))?;
    let source = context.registered.source;
    let pair = [axes.axis(source, 0), axes.axis(source, 1)];
    let display = &axes
        .categories(1)
        .ok_or_else(|| Error::Render("StageFunnel category display missing".into()))?
        .ticks;

    let mark_minimum = mark_intrinsic_body_minimum(Some(context.registered), theme)?;
    let width = context.assignment.local.axis_label_width.max(1.0 / 1024.0);
    let tick_appearance = theme.tick_text_appearance(crate::layout::AxisSide::Left);
    let mut tick_heights = vec![0.0_f64; display.len()];
    let mut pitch = mark_minimum.1 / labels.len() as f64;
    if crate::orchestrator::registration::axis_tick_labels_visible(Some(context.registered), 1)
        && !tick_appearance.hidden()
        && !tick_appearance.layout.is_some_and(|req| {
            req.instructions()
                .visibility
                .as_ref()
                .is_some_and(crate::text::TextVisibility::reduces)
        })
    {
        for index in pair[1]
            .authored()
            .expect("coordinate authored intent")
            .category_labels
            .indices(display.len())
        {
            let plan = crate::layout::fit::measured(crate::layout::fit::text(
                theme,
                &display[index].label,
                theme.tick_text_appearance(crate::layout::AxisSide::Left),
                width,
                PhysicalTextAlignment::End,
                "y-axis tick label",
                &context
                    .fit_scope()
                    .child(crate::layout::AddressRole::AxisLeft, 0)?,
            ))?;
            tick_heights[index] = plan.height() + 2.0 * crate::layout::LABEL_CLEARANCE;
        }
        let span = crate::layout::category_label_span(
            &pair[1]
                .authored()
                .expect("coordinate authored intent")
                .category_labels,
            display.len(),
            |index| Ok(tick_heights[index]),
        )?;
        pitch = pitch.max(span / display.len() as f64);
    }

    let projection = crate::layout::interior::tracks::projection(
        context.registered,
        x_range,
        if has_explicit_y_window {
            y_range
        } else {
            (0.0, labels.len() as f64)
        },
        panel,
    )?;

    // Stage pixel bands `(low_y, high_y)` for each stage 0..m.
    let (bands, body_bands): (Vec<(f64, f64)>, Vec<(f64, f64)>) = match prepared.encoding {
        StageFunnelEncoding::Width => {
            let breadth = body_breadth(theme);
            let free = (1.0 - breadth).max(0.0);
            let inset = free * 0.5;
            if has_explicit_y_window {
                // Project stage i's logical interval `[m - 1 - i, m - i]` through y_range so
                // `y_limits` clips/zooms stages cleanly while keeping stage 0 on top by default.
                let m = labels.len();
                let mut track_bands = Vec::with_capacity(m);
                let mut inner_bands = Vec::with_capacity(m);
                for i in 0..m {
                    let y_lo_data = (m - 1 - i) as f64;
                    let y_hi_data = (m - i) as f64;
                    let py0 = projection.project(0.0, y_lo_data).1;
                    let py1 = projection.project(0.0, y_hi_data).1;
                    let (lo, hi) = (py0.min(py1), py0.max(py1));
                    let h = hi - lo;
                    track_bands.push((lo, hi));
                    inner_bands.push((lo + inset * h, hi - inset * h));
                }
                (track_bands, inner_bands)
            } else {
                let min = crate::layout::kernel::ceil_spatial_quanta(pitch)?;
                let preferred = min.max(crate::layout::kernel::ceil_spatial_quanta(
                    2.0 * theme.typography.axes.tick_label.font_size,
                )?);
                let specs = crate::data::source::collect_source(labels.iter().map(|_| {
                    Ok(crate::layout::kernel::TrackSpec {
                        min,
                        preferred,
                        max: None,
                        flexible: true,
                        sizing: crate::layout::kernel::TrackSizing::Legacy,
                        weight: 0.0,
                    })
                }))?;
                // `reverse = top_to_bottom` puts stage 0 at panel.y1 (top) by default,
                // and flips to panel.y0 (bottom) when `y_axis_reversed(true)`.
                let assigned = crate::layout::interior::tracks::assign(
                    &specs,
                    (panel.y0, panel.y1),
                    0.0,
                    top_to_bottom,
                    context.fit_scope(),
                )?;
                let inner = assigned
                    .iter()
                    .map(|&(lo, hi)| {
                        let h = hi - lo;
                        (lo + inset * h, hi - inset * h)
                    })
                    .collect();
                (assigned, inner)
            }
        }
        StageFunnelEncoding::Area => {
            if has_explicit_y_window {
                // Project area-solved cumulative frustum intervals in `[0, m]` through `projection`
                // so `y_limits` clips cleanly while maintaining exact affine area proportionality.
                let m = labels.len();
                let m_f = m as f64;
                let total_h: f64 = prepared.stage_geom.iter().map(|g| g.height).sum();
                let mut area_bands = Vec::with_capacity(m);
                let mut t_acc = 0.0_f64;
                for i in 0..m {
                    let frac = if total_h > 0.0 {
                        prepared.stage_geom[i].height / total_h
                    } else {
                        0.0
                    };
                    let y_top_data = (1.0 - t_acc) * m_f;
                    t_acc += frac;
                    let y_bot_data = (1.0 - t_acc) * m_f;
                    let py0 = projection.project(0.0, y_bot_data).1;
                    let py1 = projection.project(0.0, y_top_data).1;
                    area_bands.push((py0.min(py1), py0.max(py1)));
                }
                (area_bands.clone(), area_bands)
            } else {
                let area_bands = compute_area_bands(
                    prepared,
                    panel,
                    top_to_bottom,
                    &tick_heights,
                    context.fit_scope(),
                )?;
                (area_bands.clone(), area_bands)
            }
        }
    };

    let mut result = crate::layout::interior::InteriorRoute::measure_pair(
        context,
        theme,
        projection,
        Some((&bands, width)),
    )?;
    let layout = &result.layout;

    let series_colors = if prepared.series.is_empty() {
        None
    } else {
        let binding = context
            .registered
            .categorical
            .as_ref()
            .ok_or_else(|| Error::Render("StageFunnel series color binding missing".into()))?;
        let levels = prepared.observed_hue_levels(binding.local_values());
        Some(binding.resolve(levels.into_iter(), theme, context.operation)?)
    };
    let accent_count = if prepared.series.is_empty() {
        prepared.stage_count.max(1)
    } else {
        prepared.series.len().max(1)
    };
    let accents = crate::theme::AccentColors::resolve(theme.marks.get_accents(), accent_count)?;
    let contrast = theme.text_contrast()?;
    let series_count = prepared.series.len().max(1);

    let mut polygons = Vec::new();
    let mut stage_meta = Vec::new();
    let mut source_rows = Vec::new();
    let mut connectors = Vec::new();
    let mut connector_meta = Vec::new();
    let mut data_labels = Vec::new();
    let mut label_meta = Vec::new();

    crate::data::source::reserve_source(&mut polygons, prepared.records.len())?;
    crate::data::source::reserve_source(&mut stage_meta, prepared.records.len())?;
    crate::data::source::reserve_source(&mut source_rows, prepared.records.len())?;

    // Track previous stage corners per series for adjacent connectors:
    // (record_index, bottom_left_pt, bottom_right_pt)
    let mut last_by_series: Vec<Option<(usize, Point2D, Point2D)>> = vec![None; series_count];

    for (rec_idx, rec) in prepared.records.iter().enumerate() {
        let (band_lo, band_hi) = body_bands[rec.stage_index];
        // Leading edge is top when top_to_bottom, bottom when reversed.
        let (lead_y, trail_y) = if top_to_bottom {
            (band_hi, band_lo)
        } else {
            (band_lo, band_hi)
        };

        let tl_x = layout
            .projection
            .project(rec.geometry.top_left * HORIZONTAL_FILL_FACTOR, 0.5)
            .0;
        let tr_x = layout
            .projection
            .project(rec.geometry.top_right * HORIZONTAL_FILL_FACTOR, 0.5)
            .0;
        let bl_x = layout
            .projection
            .project(rec.geometry.bottom_left * HORIZONTAL_FILL_FACTOR, 0.5)
            .0;
        let br_x = layout
            .projection
            .project(rec.geometry.bottom_right * HORIZONTAL_FILL_FACTOR, 0.5)
            .0;

        // Canonical polygon ring: leading-left -> leading-right -> trailing-right -> trailing-left.
        let p_lead_l = Point2D::new(tl_x, lead_y);
        let p_lead_r = Point2D::new(tr_x, lead_y);
        let p_trail_r = Point2D::new(br_x, trail_y);
        let p_trail_l = Point2D::new(bl_x, trail_y);
        let ring = [p_lead_l, p_lead_r, p_trail_r, p_trail_l];

        let rgb = stage_fill_color(rec, prepared, series_colors.as_deref(), &accents)?;
        let style = fill_style(
            rec.alpha.value,
            theme
                .marks
                .get_fills()
                .get_bodies()
                .get_waterfall_bar()
                .backend_style(rgb),
        );
        polygons.push((ring, style.clone()));
        let meta = StageMeta {
            row_slot: rec.alpha.slot,
            source_row: rec.alpha.source_row,
            stage_key: rec.stage_key.clone(),
            series_key: rec.series_key.clone(),
        };
        stage_meta.push(meta.clone());
        source_rows.push(rec.alpha.source_row);

        if prepared.show_connectors {
            if let Some((prev_rec_idx, prev_trail_l, prev_trail_r)) =
                last_by_series[rec.series_index]
            {
                let conn_style = theme
                    .marks
                    .get_strokes()
                    .get_connectors()
                    .get_waterfall_connector()
                    .backend_style();
                let prev = &prepared.records[prev_rec_idx];
                let cmeta = StageMeta {
                    row_slot: prev.alpha.slot,
                    source_row: prev.alpha.source_row,
                    stage_key: prev.stage_key.clone(),
                    series_key: prev.series_key.clone(),
                };
                if points_separated(prev_trail_l, p_lead_l) {
                    connectors.push(([prev_trail_l, p_lead_l], conn_style.clone()));
                    connector_meta.push(cmeta.clone());
                }
                if points_separated(prev_trail_r, p_lead_r) {
                    connectors.push(([prev_trail_r, p_lead_r], conn_style));
                    connector_meta.push(cmeta);
                }
            }
        }
        last_by_series[rec.series_index] = Some((rec_idx, p_trail_l, p_trail_r));

        if let Some(text) = prepared.label_texts.get(rec_idx).and_then(Option::as_ref) {
            let center_x = 0.25 * (tl_x + tr_x + bl_x + br_x);
            let center_y = 0.5 * (band_lo + band_hi);
            if center_x >= panel.x0
                && center_x <= panel.x1
                && center_y >= panel.y0
                && center_y <= panel.y1
            {
                let mid_w = 0.5 * ((tr_x - tl_x).abs() + (br_x - bl_x).abs());
                let body_h = (band_hi - band_lo).abs();
                // Select contrast against the stage fill when the label sits over positive body area,
                // and against bare panel background for zero-width/zero-height marks.
                let over_fill = mid_w >= 8.0 && body_h >= 8.0;
                let fill_alpha = rec.alpha.value.map_or_else(
                    || {
                        theme
                            .marks
                            .get_fills()
                            .get_bodies()
                            .get_waterfall_bar()
                            .get_fill_alpha()
                    },
                    |resolved| resolved.alpha,
                );
                let bg = if over_fill {
                    Color::rgba(rgb.0, rgb.1, rgb.2, fill_alpha.clamp(0.0, 1.0))?
                } else {
                    Color::TRANSPARENT
                };
                let text_theme = contrast.select(bg);
                let max_w = panel.width().max(1.0);
                let plan = crate::layout::fit::measured(crate::layout::fit::text(
                    theme,
                    text,
                    text_theme,
                    max_w,
                    PhysicalTextAlignment::Center,
                    "stage_funnel data label",
                    &context
                        .fit_scope()
                        .child(crate::layout::AddressRole::StageFunnelLabel, rec_idx)?,
                ))?;
                let placed = place_centered_label(&plan, center_x, center_y, panel)?;
                data_labels.push(placed);
                label_meta.push(meta);
            }
        }
    }

    let payload = StageFunnelPayload {
        clip: layout.projection.panel_box(),
        polygons,
        stage_meta,
        source_rows,
        connectors,
        connector_meta,
        data_labels,
        label_meta,
        domain_expansions: [None; 2],
    };

    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let clip = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    for (points, style) in &payload.polygons {
        geometry.polygon(points, style, Some(clip))?;
    }
    for (points, style) in &payload.connectors {
        geometry.line(points, style, Some(clip))?;
    }
    for label in &payload.data_labels {
        geometry.text(label.placement, &label.plan, Some(clip))?;
    }

    result.numeric_presentation = prepared
        .value_presentation
        .clone()
        .or_else(|| prepared.percent_presentation.clone());
    result.producer_text =
        crate::data::source::collect_source(payload.data_labels.iter().map(|t| Ok(t.clone())))?;
    result.marks = Some(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::StageFunnel(payload),
            geometry,
        },
    )?);
    Ok(result)
}

/// Measure native `StageFunnel` marks on an already-assigned host `Projection` for scientific overlays.
pub(crate) fn measure_overlay_marks(
    _chart: &PlotDescription,
    prepared: &PreparedStageFunnel,
    projection: &crate::layout::Projection,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> std::result::Result<
    Arc<crate::layout::interior::SelectedMarkPlan>,
    crate::layout::fit::PlanError,
> {
    let theme = request;
    let panel = projection.panel_box();
    let y_reversed = projection.y_reversed();
    let top_to_bottom = !y_reversed;
    let accent_count = if prepared.series.is_empty() {
        prepared.stage_count.max(1)
    } else {
        prepared.series.len().max(1)
    };
    let accents = crate::theme::AccentColors::resolve(theme.marks.get_accents(), accent_count)?;
    let breadth = body_breadth(theme);
    let inset = (1.0 - breadth).max(0.0) * 0.5;
    let m = prepared.stage_count;
    let tick_heights = vec![0.0_f64; m];

    let body_bands: Vec<(f64, f64)> = match prepared.encoding {
        StageFunnelEncoding::Width => {
            let mut out = Vec::with_capacity(m);
            for i in 0..m {
                let py0 = projection.project(0.0, (m - 1 - i) as f64).1;
                let py1 = projection.project(0.0, (m - i) as f64).1;
                let (lo, hi) = (py0.min(py1), py0.max(py1));
                let h = hi - lo;
                out.push((lo + inset * h, hi - inset * h));
            }
            out
        }
        StageFunnelEncoding::Area => compute_area_bands(
            prepared,
            panel,
            top_to_bottom,
            &tick_heights,
            &crate::layout::fit::ROOT_SCOPE,
        )?,
    };

    let series_count = prepared.series.len().max(1);
    let mut polygons = Vec::new();
    let mut stage_meta = Vec::new();
    let mut source_rows = Vec::new();
    let mut connectors = Vec::new();
    let mut connector_meta = Vec::new();
    let mut last_by_series: Vec<Option<(usize, Point2D, Point2D)>> = vec![None; series_count];

    for (rec_idx, rec) in prepared.records.iter().enumerate() {
        let (band_lo, band_hi) = body_bands[rec.stage_index];
        let (lead_y, trail_y) = if top_to_bottom {
            (band_hi, band_lo)
        } else {
            (band_lo, band_hi)
        };
        let tl_x = projection
            .project(rec.geometry.top_left * HORIZONTAL_FILL_FACTOR, 0.5)
            .0;
        let tr_x = projection
            .project(rec.geometry.top_right * HORIZONTAL_FILL_FACTOR, 0.5)
            .0;
        let bl_x = projection
            .project(rec.geometry.bottom_left * HORIZONTAL_FILL_FACTOR, 0.5)
            .0;
        let br_x = projection
            .project(rec.geometry.bottom_right * HORIZONTAL_FILL_FACTOR, 0.5)
            .0;
        let p_lead_l = Point2D::new(tl_x, lead_y);
        let p_lead_r = Point2D::new(tr_x, lead_y);
        let p_trail_r = Point2D::new(br_x, trail_y);
        let p_trail_l = Point2D::new(bl_x, trail_y);
        let rgb = stage_fill_color(rec, prepared, None, &accents)?;
        polygons.push((
            [p_lead_l, p_lead_r, p_trail_r, p_trail_l],
            fill_style(
                rec.alpha.value,
                theme
                    .marks
                    .get_fills()
                    .get_bodies()
                    .get_waterfall_bar()
                    .backend_style(rgb),
            ),
        ));
        stage_meta.push(StageMeta {
            row_slot: rec.alpha.slot,
            source_row: rec.alpha.source_row,
            stage_key: rec.stage_key.clone(),
            series_key: rec.series_key.clone(),
        });
        source_rows.push(rec.alpha.source_row);
        if prepared.show_connectors {
            if let Some((prev_rec_idx, prev_trail_l, prev_trail_r)) =
                last_by_series[rec.series_index]
            {
                let conn_style = theme
                    .marks
                    .get_strokes()
                    .get_connectors()
                    .get_waterfall_connector()
                    .backend_style();
                let prev = &prepared.records[prev_rec_idx];
                let cmeta = StageMeta {
                    row_slot: prev.alpha.slot,
                    source_row: prev.alpha.source_row,
                    stage_key: prev.stage_key.clone(),
                    series_key: prev.series_key.clone(),
                };
                if points_separated(prev_trail_l, p_lead_l) {
                    connectors.push(([prev_trail_l, p_lead_l], conn_style.clone()));
                    connector_meta.push(cmeta.clone());
                }
                if points_separated(prev_trail_r, p_lead_r) {
                    connectors.push(([prev_trail_r, p_lead_r], conn_style));
                    connector_meta.push(cmeta);
                }
            }
        }
        last_by_series[rec.series_index] = Some((rec_idx, p_trail_l, p_trail_r));
    }

    let payload = StageFunnelPayload {
        clip: panel,
        polygons,
        stage_meta,
        source_rows,
        connectors,
        connector_meta,
        data_labels: Vec::new(),
        label_meta: Vec::new(),
        domain_expansions: [None; 2],
    };
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let clip = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    for (points, style) in &payload.polygons {
        geometry.polygon(points, style, Some(clip))?;
    }
    for (points, style) in &payload.connectors {
        geometry.line(points, style, Some(clip))?;
    }
    Ok(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::StageFunnel(payload),
            geometry,
        },
    )?)
}

#[derive(Debug, Clone)]
struct StageMeta {
    row_slot: usize,
    source_row: usize,
    stage_key: RawKey,
    series_key: Option<RawKey>,
}

#[derive(Debug)]
pub(crate) struct StageFunnelPayload {
    clip: PixelRect,
    polygons: Vec<([Point2D; 4], FillStyle)>,
    stage_meta: Vec<StageMeta>,
    source_rows: Vec<usize>,
    connectors: Vec<([Point2D; 2], LineStyle)>,
    connector_meta: Vec<StageMeta>,
    data_labels: Vec<PlacedText>,
    label_meta: Vec<StageMeta>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl StageFunnelPayload {
    pub(crate) fn observe_sources(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<()> {
        round.observe_count(self.source_rows.len())?;
        for &row in &self.source_rows {
            round.observe_count(row)?;
        }
        Ok(())
    }

    pub(crate) fn draw(&self, _source: &PlotDescription, backend: &mut dyn Backend) -> Result<()> {
        use crate::data::GroupKey;
        use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
        use crate::elements::{ElementRole, MemberKey};

        with_clip(backend, self.clip, |backend| {
            let build_tag = |role: ElementRole, meta: &StageMeta| -> Result<PrimaryMarkTag> {
                let mut member = MemberKey::stage(meta.stage_key.clone())?;
                if let Some(sk) = meta.series_key.as_ref() {
                    member = member.group(GroupKey::single(sk.clone()));
                }
                let mut tag = PrimaryMarkTag::role(role)
                    .with_row(meta.row_slot, Some(meta.source_row))
                    .with_member(member);
                if let Some(sk) = meta.series_key.as_ref() {
                    tag = tag.with_group(Some(GroupKey::single(sk.clone())));
                }
                Ok(tag)
            };
            for ((points, style), meta) in self.polygons.iter().zip(&self.stage_meta) {
                let tag = build_tag(ElementRole::FunnelStage, meta)?;
                with_mark_tag(backend, &tag, |b| b.draw_polygon(points, style))?;
            }
            for ((points, style), meta) in self.connectors.iter().zip(&self.connector_meta) {
                let tag = build_tag(ElementRole::Connector, meta)?;
                with_mark_tag(backend, &tag, |b| b.draw_line(points, style))?;
            }
            for (text, meta) in self.data_labels.iter().zip(&self.label_meta) {
                let tag = build_tag(ElementRole::DataLabel, meta)?;
                tag.draw_label(backend, text)?;
            }
            Ok(())
        })
    }
}
